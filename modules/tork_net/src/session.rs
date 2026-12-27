//! Transport session: authenticated encryption of datagrams after
//! the Noise IK handshake ([`crate::noise`]).
//!
//! Each direction has its own ChaCha20-Poly1305 key (RFC 8439) and a
//! 64-bit packet counter used as the AEAD nonce in Noise encoding
//! (32 zero bits ‖ little-endian counter). Counters only move
//! forward, so a nonce is never reused under a key; the hard cap
//! below refuses to encrypt long before the counter could wrap
//! (compare WireGuard's REKEY_AFTER_MESSAGES / reject-after limits,
//! Donenfeld 2020 §6). Receivers verify the Poly1305 tag first and
//! only then consult the sliding replay window
//! ([`crate::replay`]), exactly as WireGuard §5.4 prescribes.
//!
//! Wire format of one sealed datagram:
//! `counter: u64 LE ‖ ciphertext ‖ tag: 16` — 24 bytes of overhead.
//! The counter (and any caller-supplied header prefix) is bound as
//! AEAD associated data, so headers cannot be rewritten in flight.

use crate::error::{NetError, Result};
use crate::noise::{aead_decrypt, aead_encrypt};
use crate::replay::ReplayWindow;

/// Bytes added to every sealed datagram (counter + Poly1305 tag).
pub const SESSION_OVERHEAD: usize = 8 + 16;

/// Refuse to seal more than this many datagrams under one session
/// key. 2^32 messages at 60 packets/s is >2 years of continuous play;
/// the cap exists so nonce reuse is impossible by construction, and
/// [`Session::needs_rekey`] fires far earlier for forward secrecy.
pub const MAX_MESSAGES_PER_KEY: u64 = 1 << 32;

/// Directional keys produced by a completed Noise handshake.
pub struct SessionKeys {
    pub send_key: [u8; 32],
    pub recv_key: [u8; 32],
    /// Authenticated static public key of the peer.
    pub peer_static: [u8; 32],
    /// Noise handshake hash (channel binding value).
    pub handshake_hash: [u8; 32],
}

impl std::fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SessionKeys(peer={:02x?}…)", &self.peer_static[..4])
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SessionStats {
    pub sealed: u64,
    pub opened: u64,
    /// AEAD tag failures (tampering, wrong key, corruption).
    pub auth_failures: u64,
    /// Authentic but replayed / too-old counters.
    pub replays_dropped: u64,
    pub bytes_sealed: u64,
    pub bytes_opened: u64,
}

/// One established encrypted session with one peer.
pub struct Session {
    send_key: [u8; 32],
    recv_key: [u8; 32],
    peer_static: [u8; 32],
    handshake_hash: [u8; 32],
    send_counter: u64,
    replay: ReplayWindow,
    established_ms: u64,
    stats: SessionStats,
}

impl Session {
    pub fn new(keys: SessionKeys, now_ms: u64) -> Session {
        Session {
            send_key: keys.send_key,
            recv_key: keys.recv_key,
            peer_static: keys.peer_static,
            handshake_hash: keys.handshake_hash,
            send_counter: 0,
            replay: ReplayWindow::new(),
            established_ms: now_ms,
            stats: SessionStats::default(),
        }
    }

    pub fn peer_static(&self) -> [u8; 32] {
        self.peer_static
    }

    pub fn handshake_hash(&self) -> [u8; 32] {
        self.handshake_hash
    }

    pub fn stats(&self) -> SessionStats {
        self.stats
    }

    pub fn send_counter(&self) -> u64 {
        self.send_counter
    }

    /// Forward-secrecy hygiene (WireGuard rekeys roughly every
    /// 2 minutes of traffic / 120 s): true when the session is older
    /// than `max_age_ms` or has sealed `max_messages` datagrams.
    /// Rekeying means a fresh Noise handshake (new ephemeral keys);
    /// this crate never reuses a session past its limits silently.
    pub fn needs_rekey(&self, now_ms: u64, max_age_ms: u64, max_messages: u64) -> bool {
        now_ms.saturating_sub(self.established_ms) >= max_age_ms
            || self.send_counter >= max_messages
    }

    /// Seal one datagram. `header` is sent in clear by the caller
    /// (e.g. relay routing / packet-kind byte) and authenticated as
    /// AEAD associated data together with the counter; the returned
    /// bytes are `counter ‖ ciphertext ‖ tag` to append after it.
    pub fn seal(&mut self, header: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        if self.send_counter >= MAX_MESSAGES_PER_KEY {
            return Err(NetError::Crypto(
                "session key message limit reached; re-handshake required",
            ));
        }
        let counter = self.send_counter;
        let mut aad = Vec::with_capacity(header.len() + 8);
        aad.extend_from_slice(header);
        aad.extend_from_slice(&counter.to_le_bytes());
        let ciphertext = aead_encrypt(&self.send_key, counter, &aad, plaintext);
        self.send_counter += 1;
        self.stats.sealed += 1;
        self.stats.bytes_sealed += plaintext.len() as u64;
        let mut out = Vec::with_capacity(SESSION_OVERHEAD + plaintext.len());
        out.extend_from_slice(&counter.to_le_bytes());
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Open one sealed datagram produced by [`Session::seal`].
    /// Fails on tampering, wrong header, replay, or a counter older
    /// than the replay window. Failed opens never mutate replay
    /// state, so an attacker cannot burn window slots.
    pub fn open(&mut self, header: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
        if sealed.len() < SESSION_OVERHEAD {
            self.stats.auth_failures += 1;
            return Err(NetError::Malformed("sealed datagram too short"));
        }
        let counter = u64::from_le_bytes(sealed[..8].try_into().unwrap());
        let mut aad = Vec::with_capacity(header.len() + 8);
        aad.extend_from_slice(header);
        aad.extend_from_slice(&counter.to_le_bytes());
        let plaintext = match aead_decrypt(&self.recv_key, counter, &aad, &sealed[8..]) {
            Ok(pt) => pt,
            Err(e) => {
                self.stats.auth_failures += 1;
                return Err(e);
            }
        };
        // Tag verified — only now may the counter touch the window.
        if !self.replay.check_and_mark(counter) {
            self.stats.replays_dropped += 1;
            return Err(NetError::Crypto("replayed or too-old packet counter"));
        }
        self.stats.opened += 1;
        self.stats.bytes_opened += plaintext.len() as u64;
        Ok(plaintext)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Best-effort key erasure (WireGuard zeroes session state on
        // teardown). Volatile writes so the compiler keeps them.
        for byte in self.send_key.iter_mut().chain(self.recv_key.iter_mut()) {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Identity;
    use crate::noise::Handshake;

    fn pair() -> (Session, Session) {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"test");
        let mut r = Handshake::responder(&server, b"test");
        let m1 = i.write_message(&[]).unwrap();
        r.read_message(&m1).unwrap();
        let m2 = r.write_message(&[]).unwrap();
        i.read_message(&m2).unwrap();
        (
            Session::new(i.into_session_keys().unwrap(), 0),
            Session::new(r.into_session_keys().unwrap(), 0),
        )
    }

    #[test]
    fn seal_open_roundtrip_both_directions() {
        let (mut a, mut b) = pair();
        let sealed = a.seal(b"hdr", b"position 1 2 3").unwrap();
        assert_eq!(sealed.len(), SESSION_OVERHEAD + 14);
        assert_eq!(b.open(b"hdr", &sealed).unwrap(), b"position 1 2 3");
        let back = b.seal(b"hdr", b"ack").unwrap();
        assert_eq!(a.open(b"hdr", &back).unwrap(), b"ack");
    }

    #[test]
    fn tamper_wrong_header_and_wrong_key_rejected() {
        let (mut a, mut b) = pair();
        let (_, mut stranger) = pair();
        let sealed = a.seal(b"hdr", b"secret").unwrap();
        let mut tampered = sealed.clone();
        tampered[10] ^= 1;
        assert!(b.open(b"hdr", &tampered).is_err());
        assert!(b.open(b"other", &sealed).is_err()); // header is AAD
        assert!(stranger.open(b"hdr", &sealed).is_err());
        // Failures did not burn the replay slot: genuine packet works.
        assert_eq!(b.open(b"hdr", &sealed).unwrap(), b"secret");
        assert_eq!(b.stats().auth_failures, 2);
    }

    #[test]
    fn replay_rejected_out_of_order_accepted() {
        let (mut a, mut b) = pair();
        let p0 = a.seal(b"", b"zero").unwrap();
        let p1 = a.seal(b"", b"one").unwrap();
        let p2 = a.seal(b"", b"two").unwrap();
        assert_eq!(b.open(b"", &p2).unwrap(), b"two");
        assert_eq!(b.open(b"", &p0).unwrap(), b"zero");
        assert!(b.open(b"", &p0).is_err()); // replay
        assert_eq!(b.open(b"", &p1).unwrap(), b"one");
        assert_eq!(b.stats().replays_dropped, 1);
    }

    #[test]
    fn counters_never_repeat_and_ciphertext_hides_plaintext() {
        let (mut a, _b) = pair();
        let s1 = a.seal(b"", b"same plaintext").unwrap();
        let s2 = a.seal(b"", b"same plaintext").unwrap();
        assert_ne!(s1, s2);
        assert!(!s1.windows(4).any(|w| w == b"same"));
    }

    #[test]
    fn rekey_policy() {
        let (mut a, _b) = pair();
        assert!(!a.needs_rekey(1_000, 120_000, 1_000_000));
        assert!(a.needs_rekey(120_000, 120_000, 1_000_000));
        a.seal(b"", b"x").unwrap();
        assert!(a.needs_rekey(0, u64::MAX, 1));
    }
}
