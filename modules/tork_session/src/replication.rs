//! Delta replication: dirty-flag snapshots a server sends to a
//! client, and the client-side apply.
//!
//! A delta carries the entities that changed since the last one
//! (whole entities — field-level packing is future work), the
//! ids that were removed, and the tick it was built from.
//! Applying a delta whose `base_tick` does not match the
//! client's current tick is refused with
//! [`ReplicationError::StaleBase`]: the client must ask for a
//! full snapshot instead of silently diverging. Full snapshots
//! (`full = true`) replace the entity table outright and apply
//! at any tick.
//!
//! Transport is not this crate's job: the encoded bytes are
//! opaque to tork_net — send full snapshots on its reliable
//! channel, deltas on either channel (reliable if you never want
//! a resync, unreliable if the next delta supersedes anyway and
//! you resync on StaleBase).

use crate::interest::InterestSet;
use crate::save::{Reader, SaveError, Writer, MAX_ENTITIES};
use crate::state::{EntityId, EntityState, SessionState};
use std::collections::BTreeSet;

pub const DELTA_MAGIC: &[u8; 8] = b"TORKDLTA";
pub const DELTA_VERSION: u16 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct DeltaSnapshot {
    /// Tick the sender's state had when the previous delta was
    /// taken (the tick this delta builds on).
    pub base_tick: u64,
    pub tick: u64,
    pub full: bool,
    pub changed: Vec<EntityState>,
    pub removed: Vec<EntityId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplicationError {
    BadMagic,
    UnsupportedVersion(u16),
    Corrupt(SaveError),
    /// Delta builds on a tick the receiver is not at; request a
    /// full snapshot.
    StaleBase { expected: u64, got: u64 },
}

impl std::fmt::Display for ReplicationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadMagic => write!(f, "not a TorkEngine delta snapshot (bad magic)"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported delta version {v}"),
            Self::Corrupt(e) => write!(f, "corrupt delta snapshot: {e}"),
            Self::StaleBase { expected, got } => write!(
                f,
                "delta base tick mismatch (receiver at {expected}, delta built on {got}); full snapshot needed"
            ),
        }
    }
}
impl std::error::Error for ReplicationError {}

/// Take a delta of everything dirty/removed in `state`, then
/// clear the dirty bookkeeping. `base_tick` is the tick of the
/// previous delta taken from this state (tracked by the caller,
/// typically [`crate::Session`]).
pub fn take_delta(state: &mut SessionState, base_tick: u64) -> DeltaSnapshot {
    let changed = state
        .dirty_ids()
        .filter_map(|id| state.get(id).cloned())
        .collect();
    let removed = state.removed_ids().collect();
    state.clear_dirty();
    DeltaSnapshot {
        base_tick,
        tick: state.tick,
        full: false,
        changed,
        removed,
    }
}

/// Full snapshot: every entity, applies at any receiver tick.
/// Does not clear dirty flags (other clients may still need
/// their deltas).
pub fn full_snapshot(state: &SessionState) -> DeltaSnapshot {
    DeltaSnapshot {
        base_tick: state.tick,
        tick: state.tick,
        full: true,
        changed: state.entities.values().cloned().collect(),
        removed: Vec::new(),
    }
}

/// Interest-filtered delta for one client: updates the client's
/// [`InterestSet`] around `center`, sends dirty entities that
/// are visible plus entities that just entered (even if not
/// dirty — the client has never seen them), and reports exits
/// and deletions as removals. Does not clear the state's dirty
/// flags: they are shared across clients, so the caller clears
/// them once per tick after building every client's delta.
pub fn interest_delta(
    state: &SessionState,
    interest: &mut InterestSet,
    center: [f32; 3],
    base_tick: u64,
) -> DeltaSnapshot {
    let change = interest.update(state, center);
    let entered: BTreeSet<EntityId> = change.entered.iter().copied().collect();
    let mut changed = Vec::new();
    for entity in state.entities.values() {
        let dirty = !state.dirty_flags(entity.id).is_empty();
        if interest.is_visible(entity.id) && (dirty || entered.contains(&entity.id)) {
            changed.push(entity.clone());
        }
    }
    // Exits cover both "moved out of radius" and "deleted while
    // visible" (InterestSet::update reports both); deletions of
    // entities this client never saw need no removal entry.
    let removed: BTreeSet<EntityId> = change.exited.iter().copied().collect();
    DeltaSnapshot {
        base_tick,
        tick: state.tick,
        full: false,
        changed,
        removed: removed.into_iter().collect(),
    }
}

pub fn encode_delta(delta: &DeltaSnapshot) -> Vec<u8> {
    let mut w = Writer::new();
    w.bytes(DELTA_MAGIC);
    w.u16(DELTA_VERSION);
    w.u64(delta.base_tick);
    w.u64(delta.tick);
    w.bytes(&[u8::from(delta.full)]);
    w.u32(delta.changed.len() as u32);
    for entity in &delta.changed {
        w.entity(entity);
    }
    w.u32(delta.removed.len() as u32);
    for id in &delta.removed {
        w.u64(*id);
    }
    w.finish_crc()
}

pub fn decode_delta(data: &[u8]) -> Result<DeltaSnapshot, ReplicationError> {
    let mut r = Reader::with_crc(data).map_err(ReplicationError::Corrupt)?;
    let magic = r.take(8).map_err(ReplicationError::Corrupt)?;
    if magic != DELTA_MAGIC {
        return Err(ReplicationError::BadMagic);
    }
    let version = r.u16().map_err(ReplicationError::Corrupt)?;
    if version != DELTA_VERSION {
        return Err(ReplicationError::UnsupportedVersion(version));
    }
    let base_tick = r.u64().map_err(ReplicationError::Corrupt)?;
    let tick = r.u64().map_err(ReplicationError::Corrupt)?;
    let full = r.take(1).map_err(ReplicationError::Corrupt)?[0] != 0;
    let changed_count = r.u32().map_err(ReplicationError::Corrupt)?;
    if changed_count > MAX_ENTITIES {
        return Err(ReplicationError::Corrupt(SaveError::TooLarge(
            "changed count",
        )));
    }
    let mut changed = Vec::with_capacity(changed_count as usize);
    for _ in 0..changed_count {
        changed.push(r.entity().map_err(ReplicationError::Corrupt)?);
    }
    let removed_count = r.u32().map_err(ReplicationError::Corrupt)?;
    if removed_count > MAX_ENTITIES {
        return Err(ReplicationError::Corrupt(SaveError::TooLarge(
            "removed count",
        )));
    }
    let mut removed = Vec::with_capacity(removed_count as usize);
    for _ in 0..removed_count {
        removed.push(r.u64().map_err(ReplicationError::Corrupt)?);
    }
    if !r.is_exhausted() {
        return Err(ReplicationError::Corrupt(SaveError::TooLarge(
            "trailing bytes",
        )));
    }
    Ok(DeltaSnapshot {
        base_tick,
        tick,
        full,
        changed,
        removed,
    })
}

/// Apply a delta to a receiver state. Full snapshots replace the
/// entity table; incremental deltas require the receiver to be
/// exactly at `base_tick`. The receiver's own dirty bookkeeping
/// is cleared: replicated state is not locally authored.
pub fn apply_delta(
    state: &mut SessionState,
    delta: &DeltaSnapshot,
) -> Result<(), ReplicationError> {
    if !delta.full && state.tick != delta.base_tick {
        return Err(ReplicationError::StaleBase {
            expected: state.tick,
            got: delta.base_tick,
        });
    }
    if delta.full {
        state.entities.clear();
    }
    for id in &delta.removed {
        state.entities.remove(id);
    }
    for entity in &delta.changed {
        state.entities.insert(entity.id, entity.clone());
    }
    state.tick = delta.tick;
    state.clear_dirty();
    Ok(())
}
