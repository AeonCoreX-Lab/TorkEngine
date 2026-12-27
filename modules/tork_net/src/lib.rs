//! tork_net — reliable/unreliable UDP channel for TorkEngine.
//!
//! One [`Connection`] to one peer, two channels:
//!
//! - **Reliable**: fragmented, sequenced, selectively acked, retransmitted
//!   on timeout or duplicate-ack fast retransmit, congestion-window bound,
//!   delivered exactly once and in send order.
//! - **Unreliable**: fragmented, sent once, delivered at most once in any
//!   order (or not at all). For state that is superseded next frame.
//!
//! The design is in the spirit of Valve's GameNetworkingSockets (message
//! oriented, reliable + unreliable lanes over UDP, selective acks), but
//! this is TorkEngine's own clean-room Rust implementation — no GNS code
//! is used or copied. GNS itself is BSD-3-Clause; this crate is MIT
//! (AeonCoreX).
//!
//! On top of the channel sit two production layers:
//!
//! - **Authenticated encryption** (`secure` feature, default):
//!   [`secure_transport::SecureTransport`] wraps any transport with a
//!   Noise IK handshake (`Noise_IK_25519_ChaChaPoly_SHA256`, Perrin
//!   rev. 34; the pattern WireGuard uses) and ChaCha20-Poly1305
//!   session encryption (RFC 8439) with sliding-window replay
//!   protection. All primitives come from proven crates
//!   (`x25519-dalek`, `chacha20poly1305`, `hkdf`, `sha2`) — nothing
//!   cryptographic is hand-rolled. `--no-default-features` keeps the
//!   zero-dependency plaintext core.
//! - **Relay forwarding** ([`relay`]): room/peer routing with
//!   per-peer, per-room, and global bandwidth caps. The relay
//!   forwards opaque ciphertext; peers encrypt end-to-end through
//!   it, so the relay cannot read game traffic.
//!
//! Time is caller-driven (`poll(now_ms)`), so the engine polls once per
//! frame and tests can simulate latency/loss deterministically
//! (see [`sim::LossyTransport`]).
//!
//! ```rust
//! use tork_net::{Config, Connection, Event, LoopbackTransport};
//!
//! let (a, b) = LoopbackTransport::pair();
//! let mut client = Connection::new(Box::new(a), Config::default()).unwrap();
//! let mut server = Connection::new(Box::new(b), Config::default()).unwrap();
//!
//! client.send_reliable(b"join zoo").unwrap();
//! client.send_unreliable(b"pos 1.0 2.0").unwrap();
//! client.poll(0);
//! let events = server.poll(0);
//! assert!(events.contains(&Event::Message {
//!     reliable: true,
//!     data: b"join zoo".to_vec(),
//! }));
//! ```

pub mod congestion;
pub mod connection;
pub mod error;
#[cfg(feature = "secure")]
pub mod identity;
#[cfg(feature = "secure")]
pub mod noise;
#[cfg(feature = "pqc")]
pub mod pqc;
pub mod packet;
pub mod ratelimit;
pub mod reassembly;
pub mod relay;
#[cfg(feature = "secure")]
pub mod replay;
#[cfg(feature = "secure")]
pub mod secure_transport;
pub mod seq;
#[cfg(feature = "secure")]
pub mod session;
pub mod sim;
pub mod transport;

pub use connection::{Config, Connection, Event, Stats};
pub use error::{NetError, Result};
#[cfg(feature = "secure")]
pub use identity::Identity;
pub use relay::{RelayConfig, RelayCore, RelayTransport};
#[cfg(feature = "secure")]
pub use secure_transport::{SecureConfig, SecureTransport, SECURE_OVERHEAD};
pub use sim::{LossConfig, LossyTransport};
pub use transport::{LoopbackTransport, Transport, UdpTransport};
