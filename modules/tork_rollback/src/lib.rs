//! tork_rollback — deterministic rollback netcode core.
//!
//! Own Rust implementation of the published rollback-netcode
//! concepts (input delay, prediction by repeating the last known
//! input, snapshot restore + resimulation on misprediction — the
//! approach popularised by GGPO-style fighting-game netcode). No
//! GGPO code was copied; this is written from the concept.
//!
//! The simulation is supplied by the caller through
//! [`DeterministicSim`]: opaque state blobs (`save`/`load`), one
//! input per player per frame, and a checksum. The session driver
//! owns input delay, prediction, the snapshot ring buffer, and
//! rollback/resimulate. Replays record every confirmed input plus
//! per-frame checksums and detect the first divergent frame on
//! playback.
//!
//! Determinism contract: the caller's sim must be deterministic
//! (same state + inputs => same next state, bit for bit) and its
//! `save`/`load` must round-trip exactly. This module cannot make
//! a non-deterministic sim deterministic; checksum comparison is
//! how divergence is *detected*, not prevented.
//!
//! Position in the engine: sits above/alongside the default Jolt
//! physics — a rollback session drives whatever deterministic sim
//! the game defines (which may step Jolt in a fixed-step,
//! snapshot-able configuration, or a pure gameplay sim). It never
//! replaces the default physics backend. No networking transport
//! is included: inputs arrive through `add_remote_input`, however
//! the caller moves them.

pub mod checksum;
pub mod replay;
pub mod ring;
pub mod session;

pub use checksum::{checksum_bytes, Checksum};
pub use replay::{Divergence, Replay, ReplayRecorder};
pub use ring::{RingError, SnapshotRing};
pub use session::{RollbackStats, Session, SessionConfig};

/// A deterministic simulation the rollback driver can step,
/// snapshot and restore.
pub trait DeterministicSim {
    type Input: Clone + PartialEq;
    /// Serialise the full state into an opaque blob.
    fn save(&self) -> Vec<u8>;
    /// Restore a blob produced by `save`. Must round-trip exactly.
    fn load(&mut self, blob: &[u8]);
    /// Advance one frame with one input per player, in player order.
    fn advance(&mut self, inputs: &[Self::Input]);
    /// State checksum for divergence detection. Default: FNV-1a
    /// over the saved blob.
    fn checksum(&self) -> Checksum {
        checksum_bytes(&self.save())
    }
}
