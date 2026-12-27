//! [`SecureTransport`]: Noise IK handshake + AEAD session wrapped
//! around any [`Transport`], so the existing reliable/unreliable
//! [`Connection`](crate::Connection) runs unchanged on top of
//! authenticated encryption:
//!
//! ```text
//! Connection (reliable UDP logic)
//!   └─ SecureTransport (Noise IK + ChaCha20-Poly1305 + replay window)
//!        └─ UdpTransport / RelayTransport / LoopbackTransport
//! ```
//!
//! Wire format (one datagram each):
//! - `0x01 ‖ noise_msg1` — initiator → responder
//!   (payload: `timestamp_ms: u64 LE ‖ app_payload`)
//! - `0x02 ‖ noise_msg2` — responder → initiator
//! - `0x03 ‖ counter ‖ ciphertext ‖ tag` — session data; the kind
//!   byte is AEAD associated data.
//!
//! Behaviour follows WireGuard's operational rules (Donenfeld 2020
//! §5.1/§5.3): the responder stays silent toward anything that does
//! not authenticate, message-1 replays are dropped by timestamp,
//! and a retransmitted message 1 gets the cached message 2 resent
//! (UDP loss recovery without redoing DH or churning the session).
//! The initiator retransmits message 1 on a timer: driven by
//! [`SecureTransport::tick`] when the caller owns the transport, and
//! also automatically from `send`/`recv` (internal monotonic clock)
//! so the common case — `Connection` owns the transport and only
//! `poll` is called — still recovers from handshake loss. Plaintext sent before the session is up is
//! queued (bounded) and flushed on establishment, so game code can
//! `send_reliable` immediately after constructing the connection.
//!
//! Overhead is [`SECURE_OVERHEAD`] bytes per datagram: size
//! `Config::mtu` accordingly (e.g. 1200 − 25 = 1175 keeps the same
//! on-wire size as the plaintext default).

use crate::error::{NetError, Result};
use crate::identity::Identity;
use crate::noise::{Handshake, HandshakeReplayGuard};
use crate::session::{Session, SessionStats, SESSION_OVERHEAD};
use crate::transport::Transport;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

const KIND_MSG1: u8 = 0x01;
const KIND_MSG2: u8 = 0x02;
const KIND_DATA: u8 = 0x03;

/// Per-datagram overhead over the plaintext transport
/// (kind byte + counter + Poly1305 tag).
pub const SECURE_OVERHEAD: usize = 1 + SESSION_OVERHEAD;

#[derive(Debug, Clone)]
pub struct SecureConfig {
    /// Application context bound into the handshake hash (game id,
    /// build, room code…). Both sides must agree exactly.
    pub prologue: Vec<u8>,
    /// Initiator message-1 retransmission interval.
    pub handshake_retry_ms: u64,
    /// Give up handshaking after this long (initiator) / ignore
    /// half-open attempts older than this (responder).
    pub handshake_timeout_ms: u64,
    /// Plaintext packets queued while the handshake runs.
    pub max_queued_packets: usize,
    /// Extra payload carried (encrypted) in handshake message 1,
    /// after the anti-replay timestamp. E.g. a join token.
    pub initiator_payload: Vec<u8>,
    /// Payload carried (encrypted) in handshake message 2.
    pub responder_payload: Vec<u8>,
}

impl Default for SecureConfig {
    fn default() -> Self {
        SecureConfig {
            prologue: b"torkengine-net-v1".to_vec(),
            handshake_retry_ms: 500,
            handshake_timeout_ms: 10_000,
            max_queued_packets: 1024,
            initiator_payload: Vec::new(),
            responder_payload: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SecureStats {
    pub handshake_packets_sent: u64,
    pub handshake_retransmits: u64,
    /// Unauthenticated / malformed / unexpected datagrams dropped
    /// silently (the WireGuard "silence is a virtue" counter).
    pub dropped_unauthenticated: u64,
    pub dropped_replayed_handshake: u64,
    pub dropped_not_authorized: u64,
    pub queued_dropped: u64,
}

enum State {
    /// Initiator waiting for message 2; holds the exact message-1
    /// datagram for retransmission and the pending handshake.
    Initiating {
        handshake: Handshake,
        msg1: Vec<u8>,
        started_ms: u64,
        last_sent_ms: u64,
    },
    /// Responder waiting for message 1.
    AwaitingMsg1 { identity: Arc<Identity> },
    Established {
        session: Session,
        /// Responder only: cached message 2 + the message-1 bytes
        /// that produced it, to answer retransmissions idempotently.
        cached_msg2: Option<(Vec<u8>, Vec<u8>)>,
    },
    Failed,
}

/// Authorization hook for responders: given the authenticated
/// initiator static key, decide whether it may open a session
/// (allowlist, account binding, ban list…). Returning `false`
/// drops the handshake silently.
pub type Authorizer = Box<dyn FnMut(&[u8; 32]) -> bool + Send>;

pub struct SecureTransport {
    inner: Box<dyn Transport>,
    cfg: SecureConfig,
    state: State,
    queue: VecDeque<Vec<u8>>,
    inbox: VecDeque<Vec<u8>>,
    replay_guard: HandshakeReplayGuard,
    authorizer: Option<Authorizer>,
    peer_payload: Option<Vec<u8>>,
    now_ms: u64,
    stats: SecureStats,
    /// Internal-clock handshake timers for the send/recv auto-retry
    /// path (initiator only).
    handshake_started: Option<Instant>,
    last_msg1_sent: Option<Instant>,
}

impl SecureTransport {
    /// Start as initiator toward a responder whose static public key
    /// is known/pinned. Message 1 is sent immediately; `now_ms` is
    /// the caller's monotonic clock and also seeds the anti-replay
    /// timestamp (persist a strictly increasing value across runs —
    /// e.g. wall-clock milliseconds — or a restarted client may be
    /// replay-rejected until its clock passes the last session).
    pub fn initiator(
        inner: Box<dyn Transport>,
        identity: &Identity,
        responder_static: [u8; 32],
        cfg: SecureConfig,
        now_ms: u64,
    ) -> Result<SecureTransport> {
        let mut handshake =
            Handshake::initiator(identity, responder_static, &cfg.prologue);
        let mut payload = Vec::with_capacity(8 + cfg.initiator_payload.len());
        payload.extend_from_slice(&now_ms.to_le_bytes());
        payload.extend_from_slice(&cfg.initiator_payload);
        let msg1_body = handshake.write_message(&payload)?;
        let mut msg1 = Vec::with_capacity(1 + msg1_body.len());
        msg1.push(KIND_MSG1);
        msg1.extend_from_slice(&msg1_body);
        let mut transport = SecureTransport {
            inner,
            cfg,
            state: State::Initiating {
                handshake,
                msg1,
                started_ms: now_ms,
                last_sent_ms: now_ms,
            },
            queue: VecDeque::new(),
            inbox: VecDeque::new(),
            replay_guard: HandshakeReplayGuard::new(1),
            authorizer: None,
            peer_payload: None,
            now_ms,
            stats: SecureStats::default(),
            handshake_started: Some(Instant::now()),
            last_msg1_sent: Some(Instant::now()),
        };
        transport.send_msg1()?;
        Ok(transport)
    }

    /// Start as responder. `authorizer` (optional) vets each
    /// authenticated initiator static key before a session opens.
    /// One `SecureTransport` serves one peer; a server creates one
    /// per accepted connection (see relay module for multi-peer
    /// routing) — `max_tracked_initiators` bounds the replay table
    /// shared expectation for this endpoint.
    pub fn responder(
        inner: Box<dyn Transport>,
        identity: Arc<Identity>,
        cfg: SecureConfig,
        authorizer: Option<Authorizer>,
    ) -> SecureTransport {
        SecureTransport {
            inner,
            cfg,
            state: State::AwaitingMsg1 { identity },
            queue: VecDeque::new(),
            inbox: VecDeque::new(),
            replay_guard: HandshakeReplayGuard::new(4096),
            authorizer,
            peer_payload: None,
            now_ms: 0,
            stats: SecureStats::default(),
            handshake_started: None,
            last_msg1_sent: None,
        }
    }

    pub fn is_established(&self) -> bool {
        matches!(self.state, State::Established { .. })
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.state, State::Failed)
    }

    /// Authenticated peer static key once established (for the
    /// initiator: the pinned key it dialled).
    pub fn peer_static(&self) -> Option<[u8; 32]> {
        match &self.state {
            State::Established { session, .. } => Some(session.peer_static()),
            State::Initiating { handshake, .. } => handshake.peer_static(),
            _ => None,
        }
    }

    /// Application payload the peer carried in its handshake
    /// message (join token, welcome data…), once received.
    pub fn peer_handshake_payload(&self) -> Option<&[u8]> {
        self.peer_payload.as_deref()
    }

    pub fn stats(&self) -> SecureStats {
        self.stats
    }

    pub fn session_stats(&self) -> Option<SessionStats> {
        match &self.state {
            State::Established { session, .. } => Some(session.stats()),
            _ => None,
        }
    }

    /// Forward-secrecy check passthrough (see [`Session::needs_rekey`]).
    pub fn needs_rekey(&self, max_age_ms: u64, max_messages: u64) -> bool {
        match &self.state {
            State::Established { session, .. } => {
                session.needs_rekey(self.now_ms, max_age_ms, max_messages)
            }
            _ => false,
        }
    }

    fn send_msg1(&mut self) -> Result<()> {
        if let State::Initiating { msg1, .. } = &self.state {
            let msg1 = msg1.clone();
            self.inner.send(&msg1)?;
            self.stats.handshake_packets_sent += 1;
        }
        Ok(())
    }

    /// Drive timers: message-1 retransmission and handshake
    /// timeout. Call once per frame with the same monotonic clock
    /// given to `Connection::poll`.
    pub fn tick(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
        let (retry, timed_out) = match &self.state {
            State::Initiating {
                started_ms,
                last_sent_ms,
                ..
            } => (
                now_ms.saturating_sub(*last_sent_ms) >= self.cfg.handshake_retry_ms,
                now_ms.saturating_sub(*started_ms) >= self.cfg.handshake_timeout_ms,
            ),
            _ => (false, false),
        };
        if timed_out {
            self.state = State::Failed;
            self.queue.clear();
        } else if retry {
            if let State::Initiating { last_sent_ms, .. } = &mut self.state {
                *last_sent_ms = now_ms;
            }
            self.stats.handshake_retransmits += 1;
            let _ = self.send_msg1();
        }
        self.pump();
    }

    /// Internal-clock retransmission/timeout so handshake recovery
    /// works even when only `Connection::poll` drives this transport.
    fn auto_retry(&mut self) {
        if !matches!(self.state, State::Initiating { .. }) {
            return;
        }
        let now = Instant::now();
        if let Some(started) = self.handshake_started {
            if now.duration_since(started).as_millis() as u64
                >= self.cfg.handshake_timeout_ms
            {
                self.state = State::Failed;
                self.queue.clear();
                return;
            }
        }
        if let Some(last) = self.last_msg1_sent {
            if now.duration_since(last).as_millis() as u64
                >= self.cfg.handshake_retry_ms
            {
                self.last_msg1_sent = Some(now);
                self.stats.handshake_retransmits += 1;
                let _ = self.send_msg1();
            }
        }
    }

    /// Drain the inner transport, processing handshake and data
    /// datagrams into the plaintext inbox.
    fn pump(&mut self) {
        self.auto_retry();
        while let Some(datagram) = self.inner.recv() {
            self.handle_datagram(datagram);
        }
    }

    fn handle_datagram(&mut self, datagram: Vec<u8>) {
        let Some((&kind, body)) = datagram.split_first() else {
            self.stats.dropped_unauthenticated += 1;
            return;
        };
        match kind {
            KIND_MSG1 => self.handle_msg1(body),
            KIND_MSG2 => self.handle_msg2(body),
            KIND_DATA => {
                if let State::Established { session, .. } = &mut self.state {
                    match session.open(&[KIND_DATA], body) {
                        Ok(plaintext) => self.inbox.push_back(plaintext),
                        Err(_) => self.stats.dropped_unauthenticated += 1,
                    }
                } else {
                    self.stats.dropped_unauthenticated += 1;
                }
            }
            _ => self.stats.dropped_unauthenticated += 1,
        }
    }

    fn handle_msg1(&mut self, body: &[u8]) {
        // Retransmission of the message 1 that established this
        // session: resend cached message 2, change nothing.
        if let State::Established {
            cached_msg2: Some((msg1_body, msg2)),
            ..
        } = &self.state
        {
            if msg1_body.as_slice() == body {
                let msg2 = msg2.clone();
                let _ = self.inner.send(&msg2);
                self.stats.handshake_packets_sent += 1;
            } else {
                self.stats.dropped_unauthenticated += 1;
            }
            return;
        }
        let State::AwaitingMsg1 { identity } = &self.state else {
            self.stats.dropped_unauthenticated += 1;
            return;
        };
        let identity = Arc::clone(identity);
        let mut handshake = Handshake::responder(&identity, &self.cfg.prologue);
        let payload = match handshake.read_message(body) {
            Ok(p) => p,
            Err(_) => {
                self.stats.dropped_unauthenticated += 1;
                return; // silence toward unauthenticated packets
            }
        };
        let Some(peer_static) = handshake.peer_static() else {
            self.stats.dropped_unauthenticated += 1;
            return;
        };
        // Anti-replay timestamp (first 8 payload bytes).
        if payload.len() < 8 {
            self.stats.dropped_unauthenticated += 1;
            return;
        }
        let timestamp = u64::from_le_bytes(payload[..8].try_into().unwrap());
        if !self.replay_guard.check_and_record(&peer_static, timestamp) {
            self.stats.dropped_replayed_handshake += 1;
            return;
        }
        if let Some(authorizer) = &mut self.authorizer {
            if !authorizer(&peer_static) {
                self.stats.dropped_not_authorized += 1;
                return;
            }
        }
        let msg2_body = match handshake.write_message(&self.cfg.responder_payload) {
            Ok(m) => m,
            Err(_) => {
                self.stats.dropped_unauthenticated += 1;
                return;
            }
        };
        let keys = match handshake.into_session_keys() {
            Ok(k) => k,
            Err(_) => {
                self.stats.dropped_unauthenticated += 1;
                return;
            }
        };
        let mut msg2 = Vec::with_capacity(1 + msg2_body.len());
        msg2.push(KIND_MSG2);
        msg2.extend_from_slice(&msg2_body);
        let _ = self.inner.send(&msg2);
        self.stats.handshake_packets_sent += 1;
        self.peer_payload = Some(payload[8..].to_vec());
        self.state = State::Established {
            session: Session::new(keys, self.now_ms),
            cached_msg2: Some((body.to_vec(), msg2)),
        };
        self.flush_queue();
    }

    fn handle_msg2(&mut self, body: &[u8]) {
        let State::Initiating { handshake, .. } = &self.state else {
            // Duplicate/late message 2 after establishment: ignore.
            return;
        };
        // Try on a clone: a forged message 2 must not poison the
        // pending handshake state (MixKey runs before the payload
        // tag is checked). Commit only on full success.
        let mut attempt = handshake.clone();
        match attempt.read_message(body) {
            Ok(payload) => match attempt.into_session_keys() {
                Ok(keys) => {
                    self.peer_payload = Some(payload);
                    self.state = State::Established {
                        session: Session::new(keys, self.now_ms),
                        cached_msg2: None,
                    };
                    self.flush_queue();
                }
                Err(_) => self.stats.dropped_unauthenticated += 1,
            },
            Err(_) => self.stats.dropped_unauthenticated += 1,
        }
    }

    fn flush_queue(&mut self) {
        while let Some(packet) = self.queue.pop_front() {
            if self.send_now(&packet).is_err() {
                break;
            }
        }
    }

    fn send_now(&mut self, packet: &[u8]) -> Result<()> {
        match &mut self.state {
            State::Established { session, .. } => {
                let sealed = session.seal(&[KIND_DATA], packet)?;
                let mut datagram = Vec::with_capacity(1 + sealed.len());
                datagram.push(KIND_DATA);
                datagram.extend_from_slice(&sealed);
                self.inner.send(&datagram)
            }
            _ => Err(NetError::Crypto("session not established")),
        }
    }
}

impl Transport for SecureTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        self.auto_retry();
        match self.state {
            State::Established { .. } => self.send_now(packet),
            State::Failed => Err(NetError::Crypto("secure handshake failed")),
            _ => {
                if self.queue.len() >= self.cfg.max_queued_packets {
                    self.stats.queued_dropped += 1;
                    return Err(NetError::Crypto(
                        "handshake queue full; session not established yet",
                    ));
                }
                self.queue.push_back(packet.to_vec());
                Ok(())
            }
        }
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        self.pump();
        self.inbox.pop_front()
    }
}
