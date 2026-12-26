//! tork_session — net/save integration logic for TorkEngine.
//!
//! The logic layer between gameplay state and the wire/disk:
//!
//! - [`state`]: entity table with per-entity dirty flags and
//!   removal tombstones.
//! - [`save`]: versioned binary save format with CRC-32
//!   integrity, bounds-checked decoding, hard size caps.
//! - [`replication`]: dirty-flag delta snapshots (encode/decode/
//!   apply), full snapshots, stale-base detection so a client
//!   resyncs instead of silently diverging.
//! - [`interest`]: radius interest filtering with enter/exit
//!   hysteresis per client.
//! - [`rollback`]: bounded per-tick snapshot ring whose blobs
//!   are save-format bytes — the hookup types for handing state
//!   to tork_rollback's deterministic session driver.
//! - [`session`]: the per-tick driver tying it together, plus
//!   the [`Transport`] trait to adapt over tork_net.
//!
//! Honest limits: this crate is logic only. Socket transport is
//! tork_net (wiring types are provided, no dependency taken).
//! Deltas send whole entities, not field-level packing; there is
//! no compression, encryption or authentication (CRC detects
//! corruption, it does not authenticate a sender), no prediction
//! or interpolation (tork_rollback owns rollback resimulation),
//! and no schema migration beyond version checking.

pub mod crc;
pub mod interest;
pub mod replication;
pub mod rollback;
pub mod save;
pub mod session;
pub mod state;

pub use interest::{InterestChange, InterestFilter, InterestSet};
pub use replication::{
    apply_delta, decode_delta, encode_delta, full_snapshot, interest_delta, take_delta,
    DeltaSnapshot, ReplicationError,
};
pub use rollback::{state_checksum, ResimRequest, RingError, RollbackHook, SnapshotRing};
pub use save::{decode_save, encode_save, SaveError};
pub use session::{Role, Session, Transport};
pub use state::{DirtyFlags, EntityId, EntityState, SessionState};
