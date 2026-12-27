//! Noise IK authenticated key exchange: `Noise_IK_25519_ChaChaPoly_SHA256`.
//!
//! Implemented from the primary sources, in TorkEngine's own modular
//! style, on top of proven crates (no hand-rolled primitives):
//!
//! - Trevor Perrin, *The Noise Protocol Framework*, revision 34
//!   (2018-07-11), <https://noiseprotocol.org/noise.html> — handshake
//!   pattern IK (§7.4: `<- s` / `-> e, es, s, ss` / `<- e, ee, se`),
//!   SymmetricState (§5.2: MixHash / MixKey / EncryptAndHash / Split),
//!   HKDF chaining (§4.3), nonce encoding (§5.1: 32 zero bits ‖
//!   64-bit little-endian counter).
//! - Jason A. Donenfeld, *WireGuard: Next Generation Kernel Network
//!   Tunnel*, NDSS 2017 (2020 revision) — the same IK pattern in
//!   production, identity hiding for the initiator's static key,
//!   silence toward unauthenticated packets, and an encrypted
//!   timestamp in message 1 to defeat handshake replay (§5.1, §5.3).
//! - RFC 7748 (X25519) — including the §6.1 all-zero shared-secret
//!   check: a small-order peer public key must abort the handshake,
//!   never produce a predictable key.
//! - RFC 8439 (ChaCha20-Poly1305 AEAD, §2.8).
//! - RFC 5869 (HKDF) via the Noise §4.3 instantiation.
//!
//! IK fits a game client→server (or peer→relay) connection: the
//! initiator already knows the responder's static public key (pinned
//! in the game build / server browser), so message 1 already
//! authenticates both sides and hides the initiator's identity from
//! passive observers; one round trip yields forward-secret session
//! keys. Primitives: `x25519-dalek` (BSD-3-Clause),
//! `chacha20poly1305` + `hkdf` + `sha2` (MIT OR Apache-2.0).

use crate::error::{NetError, Result};
use crate::identity::Identity;
use crate::session::SessionKeys;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use rand_core::OsRng;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use x25519_dalek::{PublicKey, StaticSecret};

/// Noise protocol name hashed into every handshake (Noise §8).
/// Changing any primitive or the pattern means a new name — there is
/// deliberately no in-band negotiation to downgrade.
pub const PROTOCOL_NAME: &str = "Noise_IK_25519_ChaChaPoly_SHA256";

const TAG_LEN: usize = 16;
/// Message 1 minimum: e(32) ‖ enc(s)(32+16) ‖ enc(payload)(≥16).
pub const MSG1_MIN_LEN: usize = 32 + 48 + TAG_LEN;
/// Message 2 minimum: e(32) ‖ enc(payload)(≥16).
pub const MSG2_MIN_LEN: usize = 32 + TAG_LEN;

/// Noise §5.1 nonce: 32 zero bits followed by the 64-bit
/// little-endian counter (RFC 8439's 96-bit nonce).
pub(crate) fn noise_nonce(counter: u64) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[4..].copy_from_slice(&counter.to_le_bytes());
    *Nonce::from_slice(&bytes)
}

pub(crate) fn aead_encrypt(
    key: &[u8; 32],
    counter: u64,
    aad: &[u8],
    plaintext: &[u8],
) -> Vec<u8> {
    ChaCha20Poly1305::new(Key::from_slice(key))
        .encrypt(
            &noise_nonce(counter),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("ChaCha20Poly1305 encryption cannot fail for in-memory buffers")
}

pub(crate) fn aead_decrypt(
    key: &[u8; 32],
    counter: u64,
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>> {
    ChaCha20Poly1305::new(Key::from_slice(key))
        .decrypt(
            &noise_nonce(counter),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| NetError::Crypto("AEAD authentication failed"))
}

/// Noise §4.3 HKDF(salt, ikm) → two 32-byte outputs. This is exactly
/// RFC 5869 HKDF-HMAC-SHA256 with empty info: T(1)=HMAC(prk, 0x01),
/// T(2)=HMAC(prk, T(1)‖0x02).
fn hkdf2(salt: &[u8; 32], ikm: &[u8]) -> ([u8; 32], [u8; 32]) {
    let hk = Hkdf::<Sha256>::new(Some(salt), ikm);
    let mut out = [0u8; 64];
    hk.expand(&[], &mut out)
        .expect("64 bytes is within HKDF-SHA256 output limits");
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    a.copy_from_slice(&out[..32]);
    b.copy_from_slice(&out[32..]);
    out.fill(0);
    (a, b)
}

/// X25519 DH with the RFC 7748 §6.1 contributory check.
fn dh(secret: &StaticSecret, peer_public: &[u8; 32]) -> Result<[u8; 32]> {
    let shared = secret.diffie_hellman(&PublicKey::from(*peer_public));
    if !shared.was_contributory() {
        return Err(NetError::Crypto(
            "non-contributory X25519 result (small-order peer key)",
        ));
    }
    Ok(*shared.as_bytes())
}

/// Noise §5.2 SymmetricState.
#[derive(Clone)]
struct SymmetricState {
    h: [u8; 32],
    ck: [u8; 32],
    k: Option<[u8; 32]>,
    n: u64,
}

impl SymmetricState {
    fn new(prologue: &[u8]) -> Self {
        // §5.2 InitializeSymmetric: h = protocol name zero-padded to
        // HASHLEN (or hashed if longer); ck = h; then MixHash(prologue).
        let name = PROTOCOL_NAME.as_bytes();
        let mut h = [0u8; 32];
        if name.len() <= 32 {
            h[..name.len()].copy_from_slice(name);
        } else {
            h = Sha256::digest(name).into();
        }
        let mut state = SymmetricState {
            h,
            ck: h,
            k: None,
            n: 0,
        };
        state.mix_hash(prologue);
        state
    }

    fn mix_hash(&mut self, data: &[u8]) {
        let mut hasher = Sha256::new();
        hasher.update(self.h);
        hasher.update(data);
        self.h = hasher.finalize().into();
    }

    fn mix_key(&mut self, ikm: &[u8; 32]) {
        let (ck, temp_k) = hkdf2(&self.ck, ikm);
        self.ck = ck;
        self.k = Some(temp_k);
        self.n = 0;
    }

    fn encrypt_and_hash(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let ciphertext = match &self.k {
            Some(k) => {
                let ct = aead_encrypt(k, self.n, &self.h, plaintext);
                self.n += 1;
                ct
            }
            None => plaintext.to_vec(),
        };
        self.mix_hash(&ciphertext);
        ciphertext
    }

    fn decrypt_and_hash(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let plaintext = match &self.k {
            Some(k) => {
                let pt = aead_decrypt(k, self.n, &self.h, ciphertext)?;
                self.n += 1;
                pt
            }
            None => ciphertext.to_vec(),
        };
        self.mix_hash(ciphertext);
        Ok(plaintext)
    }

    /// §5.2 Split(): (initiator→responder key, responder→initiator key).
    fn split(mut self) -> ([u8; 32], [u8; 32], [u8; 32]) {
        let (k1, k2) = hkdf2(&self.ck, &[]);
        let handshake_hash = self.h;
        self.ck.fill(0);
        if let Some(k) = &mut self.k {
            k.fill(0);
        }
        (k1, k2, handshake_hash)
    }
}

#[derive(Clone)]
enum Role {
    Initiator {
        ephemeral: StaticSecret,
        responder_static: [u8; 32],
    },
    Responder {
        ephemeral: Option<StaticSecret>,
        initiator_static: Option<[u8; 32]>,
        initiator_ephemeral: Option<[u8; 32]>,
    },
}

/// One Noise IK handshake in progress. Drive it with
/// [`Handshake::write_message`] / [`Handshake::read_message`]
/// alternating; after the second message both sides hold
/// [`SessionKeys`] via [`Handshake::into_session_keys`].
///
/// The `prologue` binds the handshake to application context (game
/// build id, room code, relay allocation id…): mismatched prologues
/// fail authentication, which prevents cross-context replay.
#[derive(Clone)]
pub struct Handshake {
    state: SymmetricState,
    identity_public: [u8; 32],
    // The static secret is borrowed at each DH via a clone of its
    // bytes wrapped back into StaticSecret, so Handshake does not
    // own the long-term Identity. Zeroized on drop by dalek.
    identity_secret: StaticSecret,
    role: Role,
    step: u8, // 0 = msg1 next, 1 = msg2 next, 2 = done
    peer_static: Option<[u8; 32]>,
}

impl Handshake {
    /// Initiator: must already know the responder's static public key
    /// (the "K" in IK).
    pub fn initiator(
        identity: &Identity,
        responder_static: [u8; 32],
        prologue: &[u8],
    ) -> Handshake {
        let mut state = SymmetricState::new(prologue);
        state.mix_hash(&responder_static); // pre-message: <- s
        Handshake {
            state,
            identity_public: identity.public_bytes(),
            identity_secret: StaticSecret::from(identity.to_bytes()),
            role: Role::Initiator {
                ephemeral: StaticSecret::random_from_rng(OsRng),
                responder_static,
            },
            step: 0,
            peer_static: Some(responder_static),
        }
    }

    /// Responder: learns (and cryptographically authenticates) the
    /// initiator's static key from message 1.
    pub fn responder(identity: &Identity, prologue: &[u8]) -> Handshake {
        let mut state = SymmetricState::new(prologue);
        state.mix_hash(&identity.public_bytes()); // pre-message: <- s
        Handshake {
            state,
            identity_public: identity.public_bytes(),
            identity_secret: StaticSecret::from(identity.to_bytes()),
            role: Role::Responder {
                ephemeral: None,
                initiator_static: None,
                initiator_ephemeral: None,
            },
            step: 0,
            peer_static: None,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.step >= 2
    }

    /// The authenticated peer static key, once known. For the
    /// initiator this is the pinned key from construction; for the
    /// responder it appears after reading message 1. Authorize this
    /// (allowlist / account binding) before trusting the session.
    pub fn peer_static(&self) -> Option<[u8; 32]> {
        self.peer_static
    }

    /// Write the next handshake message carrying `payload`
    /// (initiator: message 1; responder: message 2).
    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>> {
        match (&mut self.role, self.step) {
            (
                Role::Initiator {
                    ephemeral,
                    responder_static,
                },
                0,
            ) => {
                // -> e, es, s, ss
                let e_public = *PublicKey::from(&*ephemeral).as_bytes();
                let mut msg = Vec::with_capacity(MSG1_MIN_LEN + payload.len());
                msg.extend_from_slice(&e_public);
                self.state.mix_hash(&e_public);
                self.state.mix_key(&dh(ephemeral, responder_static)?); // es
                msg.extend_from_slice(
                    &self.state.encrypt_and_hash(&self.identity_public),
                ); // s (encrypted: identity hiding)
                self.state
                    .mix_key(&dh(&self.identity_secret, responder_static)?); // ss
                msg.extend_from_slice(&self.state.encrypt_and_hash(payload));
                self.step = 1;
                Ok(msg)
            }
            (
                Role::Responder {
                    ephemeral,
                    initiator_static,
                    initiator_ephemeral,
                },
                1,
            ) => {
                // <- e, ee, se
                let (Some(re), Some(rs)) = (initiator_ephemeral, initiator_static)
                else {
                    return Err(NetError::Crypto("handshake message out of order"));
                };
                let (re, rs) = (*re, *rs);
                let e = StaticSecret::random_from_rng(OsRng);
                let e_public = *PublicKey::from(&e).as_bytes();
                let mut msg = Vec::with_capacity(MSG2_MIN_LEN + payload.len());
                msg.extend_from_slice(&e_public);
                self.state.mix_hash(&e_public);
                self.state.mix_key(&dh(&e, &re)?); // ee
                self.state.mix_key(&dh(&e, &rs)?); // se
                msg.extend_from_slice(&self.state.encrypt_and_hash(payload));
                *ephemeral = Some(e);
                self.step = 2;
                Ok(msg)
            }
            _ => Err(NetError::Crypto("handshake message out of order")),
        }
    }

    /// Read the peer's handshake message, returning its payload.
    /// Any tampering, wrong key, or wrong prologue fails here.
    pub fn read_message(&mut self, msg: &[u8]) -> Result<Vec<u8>> {
        match (&mut self.role, self.step) {
            (
                Role::Responder {
                    initiator_static,
                    initiator_ephemeral,
                    ..
                },
                0,
            ) => {
                if msg.len() < MSG1_MIN_LEN {
                    return Err(NetError::Malformed("handshake message 1 too short"));
                }
                let re: [u8; 32] = msg[..32].try_into().unwrap();
                self.state.mix_hash(&re);
                self.state.mix_key(&dh(&self.identity_secret, &re)?); // es
                let s = self.state.decrypt_and_hash(&msg[32..80])?; // s
                let rs: [u8; 32] = s
                    .try_into()
                    .map_err(|_| NetError::Crypto("bad static key length"))?;
                self.state.mix_key(&dh(&self.identity_secret, &rs)?); // ss
                let payload = self.state.decrypt_and_hash(&msg[80..])?;
                *initiator_ephemeral = Some(re);
                *initiator_static = Some(rs);
                self.peer_static = Some(rs);
                self.step = 1;
                Ok(payload)
            }
            (Role::Initiator { ephemeral, .. }, 1) => {
                if msg.len() < MSG2_MIN_LEN {
                    return Err(NetError::Malformed("handshake message 2 too short"));
                }
                let re: [u8; 32] = msg[..32].try_into().unwrap();
                self.state.mix_hash(&re);
                self.state.mix_key(&dh(ephemeral, &re)?); // ee
                self.state.mix_key(&dh(&self.identity_secret, &re)?); // se
                let payload = self.state.decrypt_and_hash(&msg[32..])?;
                self.step = 2;
                Ok(payload)
            }
            _ => Err(NetError::Crypto("handshake message out of order")),
        }
    }

    /// Consume a completed handshake into directional session keys.
    /// `handshake_hash` is the Noise channel-binding value (§5.2):
    /// both sides compute the same hash; applications may bind
    /// higher-level auth tokens to it.
    pub fn into_session_keys(self) -> Result<SessionKeys> {
        if !self.is_complete() {
            return Err(NetError::Crypto("handshake not complete"));
        }
        let is_initiator = matches!(self.role, Role::Initiator { .. });
        let peer_static = self
            .peer_static
            .ok_or(NetError::Crypto("peer static key unknown"))?;
        let (k1, k2, handshake_hash) = self.state.split();
        let (send_key, recv_key) = if is_initiator { (k1, k2) } else { (k2, k1) };
        Ok(SessionKeys {
            send_key,
            recv_key,
            peer_static,
            handshake_hash,
        })
    }
}

/// Anti-replay guard for handshake message 1, following WireGuard
/// (§5.3): the initiator embeds a strictly increasing timestamp in
/// the encrypted payload; the responder remembers the greatest
/// timestamp accepted per initiator static key and silently drops
/// anything not newer. Without this, a captured message 1 could be
/// replayed to make the responder redo DH work (CPU DoS) and churn
/// sessions. Timestamps are caller-supplied monotonic milliseconds;
/// peers with skewed clocks should persist their last-used value.
#[derive(Debug, Default)]
pub struct HandshakeReplayGuard {
    last_seen: HashMap<[u8; 32], u64>,
    max_peers: usize,
}

impl HandshakeReplayGuard {
    pub fn new(max_peers: usize) -> Self {
        HandshakeReplayGuard {
            last_seen: HashMap::new(),
            max_peers: max_peers.max(1),
        }
    }

    /// `true` if `(peer, timestamp)` is fresh and now recorded.
    /// Unknown peers are admitted unless the table is full (bounding
    /// memory against key-spraying); known peers must advance.
    pub fn check_and_record(&mut self, peer: &[u8; 32], timestamp: u64) -> bool {
        match self.last_seen.get(peer) {
            Some(&last) => {
                if timestamp > last {
                    self.last_seen.insert(*peer, timestamp);
                    true
                } else {
                    false
                }
            }
            None => {
                if self.last_seen.len() >= self.max_peers {
                    return false;
                }
                self.last_seen.insert(*peer, timestamp);
                true
            }
        }
    }

    pub fn tracked_peers(&self) -> usize {
        self.last_seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_handshake(prologue: &[u8]) -> (SessionKeys, SessionKeys) {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut i = Handshake::initiator(&client, server.public_bytes(), prologue);
        let mut r = Handshake::responder(&server, prologue);
        let m1 = i.write_message(b"hello").unwrap();
        assert_eq!(r.read_message(&m1).unwrap(), b"hello");
        assert_eq!(r.peer_static(), Some(client.public_bytes()));
        let m2 = r.write_message(b"welcome").unwrap();
        assert_eq!(i.read_message(&m2).unwrap(), b"welcome");
        (i.into_session_keys().unwrap(), r.into_session_keys().unwrap())
    }

    #[test]
    fn ik_handshake_agrees_on_keys_and_hash() {
        let (a, b) = run_handshake(b"torkengine-test");
        assert_eq!(a.send_key, b.recv_key);
        assert_eq!(a.recv_key, b.send_key);
        assert_ne!(a.send_key, a.recv_key);
        assert_eq!(a.handshake_hash, b.handshake_hash);
    }

    #[test]
    fn wrong_pinned_server_key_fails() {
        let client = Identity::generate();
        let server = Identity::generate();
        let impostor = Identity::generate();
        let mut i = Handshake::initiator(&client, impostor.public_bytes(), b"p");
        let mut r = Handshake::responder(&server, b"p");
        let m1 = i.write_message(b"x").unwrap();
        assert!(r.read_message(&m1).is_err());
    }

    #[test]
    fn prologue_mismatch_fails() {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"room-a");
        let mut r = Handshake::responder(&server, b"room-b");
        let m1 = i.write_message(b"x").unwrap();
        assert!(r.read_message(&m1).is_err());
    }

    #[test]
    fn tampered_message_fails() {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"p");
        let mut r = Handshake::responder(&server, b"p");
        let mut m1 = i.write_message(b"x").unwrap();
        let last = m1.len() - 1;
        m1[last] ^= 1;
        assert!(r.read_message(&m1).is_err());
    }

    #[test]
    fn small_order_ephemeral_rejected() {
        // u = 0 is a small-order point: DH output is all-zero and
        // must abort (RFC 7748 §6.1), not derive a known key.
        let server = Identity::generate();
        let mut r = Handshake::responder(&server, b"p");
        let mut m1 = vec![0u8; MSG1_MIN_LEN];
        m1[..32].fill(0);
        assert!(r.read_message(&m1).is_err());
    }

    #[test]
    fn initiator_identity_hidden_on_wire() {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"p");
        let m1 = i.write_message(b"").unwrap();
        let needle = client.public_bytes();
        assert!(!m1.windows(32).any(|w| w == needle));
    }

    #[test]
    fn out_of_order_and_truncated_rejected() {
        let client = Identity::generate();
        let server = Identity::generate();
        let mut r = Handshake::responder(&server, b"p");
        assert!(r.read_message(&[0u8; 10]).is_err());
        assert!(r.write_message(b"early").is_err());
        let mut i = Handshake::initiator(&client, server.public_bytes(), b"p");
        assert!(i.read_message(&[0u8; 64]).is_err());
    }

    #[test]
    fn replay_guard_requires_advancing_timestamp() {
        let mut g = HandshakeReplayGuard::new(2);
        let peer = [1u8; 32];
        assert!(g.check_and_record(&peer, 100));
        assert!(!g.check_and_record(&peer, 100)); // replay
        assert!(!g.check_and_record(&peer, 99)); // older
        assert!(g.check_and_record(&peer, 101));
        assert!(g.check_and_record(&[2u8; 32], 1));
        assert!(!g.check_and_record(&[3u8; 32], 1)); // table full
    }
}
