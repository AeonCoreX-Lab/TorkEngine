//! Rollback snapshot ring hookup types.
//!
//! tork_rollback owns the deterministic rollback session driver
//! (input delay, prediction, resimulation). This module is the
//! bridge from session state to that driver: a bounded ring of
//! per-tick save-format snapshots with CRC checksums, so a game
//! can hand tork_rollback opaque blobs (`DeterministicSim::save`
//! / `load`) that are exactly [`crate::save`] bytes, and can
//! verify two peers agree at a tick by comparing checksums.
//! It deliberately does not reimplement prediction/resimulation.

use crate::save::{decode_save, encode_save, SaveError};
use crate::state::SessionState;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RingError {
    /// Tick is older than the oldest retained snapshot.
    Evicted { tick: u64, oldest: u64 },
    /// Tick was never recorded (future tick or a gap).
    Missing { tick: u64 },
    /// Stored blob failed CRC/format validation on restore.
    Corrupt { tick: u64, error: SaveError },
}

impl std::fmt::Display for RingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Evicted { tick, oldest } => {
                write!(f, "snapshot for tick {tick} evicted (oldest retained {oldest})")
            }
            Self::Missing { tick } => write!(f, "no snapshot recorded for tick {tick}"),
            Self::Corrupt { tick, error } => {
                write!(f, "snapshot for tick {tick} corrupt: {error}")
            }
        }
    }
}
impl std::error::Error for RingError {}

/// What a rollback driver asks the game to do after restoring:
/// resimulate from `from_tick` (the restored snapshot) up to
/// `to_tick` (the present) with confirmed inputs. Mirrors the
/// tork_rollback session flow without depending on that crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResimRequest {
    pub from_tick: u64,
    pub to_tick: u64,
}

impl ResimRequest {
    pub fn frames(&self) -> u64 {
        self.to_tick.saturating_sub(self.from_tick)
    }
}

/// Game-side hooks fired by [`SnapshotRing`] users (the Session
/// driver calls these; the ring itself stays passive).
pub trait RollbackHook {
    fn on_snapshot(&mut self, tick: u64, checksum: u32);
    fn on_restore(&mut self, request: ResimRequest);
}

#[derive(Clone, Debug)]
struct Slot {
    tick: u64,
    blob: Vec<u8>,
    checksum: u32,
}

/// Bounded ring of per-tick snapshots. Recording a tick that is
/// already present overwrites it (resimulation re-records the
/// same ticks with corrected state).
#[derive(Clone, Debug)]
pub struct SnapshotRing {
    capacity: usize,
    slots: VecDeque<Slot>,
}

impl SnapshotRing {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            slots: VecDeque::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn oldest_tick(&self) -> Option<u64> {
        self.slots.front().map(|s| s.tick)
    }

    pub fn newest_tick(&self) -> Option<u64> {
        self.slots.back().map(|s| s.tick)
    }

    pub fn contains(&self, tick: u64) -> bool {
        self.slots.iter().any(|s| s.tick == tick)
    }

    /// Record the state at its current tick. Returns the blob
    /// checksum (CRC-32 of the save bytes) for peer comparison.
    pub fn record(&mut self, state: &SessionState) -> u32 {
        let blob = encode_save(state);
        let checksum = blob_checksum(&blob);
        if let Some(slot) = self.slots.iter_mut().find(|s| s.tick == state.tick) {
            slot.blob = blob;
            slot.checksum = checksum;
            return checksum;
        }
        self.slots.push_back(Slot {
            tick: state.tick,
            blob,
            checksum,
        });
        while self.slots.len() > self.capacity {
            self.slots.pop_front();
        }
        checksum
    }

    pub fn checksum(&self, tick: u64) -> Option<u32> {
        self.slots.iter().find(|s| s.tick == tick).map(|s| s.checksum)
    }

    /// Raw save-format blob for a tick — the exact bytes a
    /// tork_rollback `DeterministicSim::save` should return.
    pub fn blob(&self, tick: u64) -> Result<&[u8], RingError> {
        match self.slots.iter().find(|s| s.tick == tick) {
            Some(slot) => Ok(&slot.blob),
            None => Err(self.missing_or_evicted(tick)),
        }
    }

    /// Restore the state recorded at `tick`, validating CRC and
    /// format. The returned state starts with clean dirty flags.
    pub fn restore(&self, tick: u64) -> Result<SessionState, RingError> {
        let blob = self.blob(tick)?;
        decode_save(blob).map_err(|error| RingError::Corrupt { tick, error })
    }

    /// Drop snapshots older than `tick` (confirmed history no
    /// longer needs rollback cover).
    pub fn prune_before(&mut self, tick: u64) {
        while self.slots.front().is_some_and(|s| s.tick < tick) {
            self.slots.pop_front();
        }
    }

    fn missing_or_evicted(&self, tick: u64) -> RingError {
        match self.oldest_tick() {
            Some(oldest) if tick < oldest => RingError::Evicted { tick, oldest },
            _ => RingError::Missing { tick },
        }
    }
}

/// Checksum of a state without recording it. Two peers at the
/// same tick with the same checksum have (with CRC confidence)
/// the same replicated state.
pub fn state_checksum(state: &SessionState) -> u32 {
    blob_checksum(&encode_save(state))
}

/// The save format's CRC trailer is the checksum of the body, so
/// it doubles as the content checksum. (CRC-ing the whole blob
/// including its trailer would give the constant CRC residue for
/// every state — a checksum that never differs.)
fn blob_checksum(blob: &[u8]) -> u32 {
    let trailer = &blob[blob.len().saturating_sub(4)..];
    u32::from_le_bytes(trailer.try_into().unwrap_or([0; 4]))
}
