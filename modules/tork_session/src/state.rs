//! Session state: the entity table every other module in this
//! crate serialises, replicates, filters or snapshots.
//!
//! Entities carry the fields most games replicate (transform,
//! velocity, health, flags) plus an opaque `custom` blob for
//! game-specific data, so the crate stays game-agnostic. Dirty
//! tracking is per entity: mutating through [`SessionState`]
//! marks the entity dirty for the next delta snapshot, and
//! removals leave tombstones until the next delta is taken.

use std::collections::{BTreeMap, BTreeSet};

pub type EntityId = u64;

/// Which field groups changed since the last delta. Recorded for
/// callers that want finer-grained replication decisions; the
/// wire format currently sends whole entities (see README).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirtyFlags(pub u32);

impl DirtyFlags {
    pub const NONE: Self = Self(0);
    pub const POSITION: Self = Self(1 << 0);
    pub const ROTATION: Self = Self(1 << 1);
    pub const VELOCITY: Self = Self(1 << 2);
    pub const HEALTH: Self = Self(1 << 3);
    pub const FLAGS: Self = Self(1 << 4);
    pub const CUSTOM: Self = Self(1 << 5);
    pub const ALL: Self = Self(0x3F);

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for DirtyFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}
impl std::ops::BitOrAssign for DirtyFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntityState {
    pub id: EntityId,
    pub position: [f32; 3],
    /// Quaternion [x, y, z, w].
    pub rotation: [f32; 4],
    pub velocity: [f32; 3],
    pub health: f32,
    pub flags: u32,
    /// Opaque game-specific bytes (inventory, AI state, ...).
    pub custom: Vec<u8>,
}

impl EntityState {
    pub fn new(id: EntityId, position: [f32; 3]) -> Self {
        Self {
            id,
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            velocity: [0.0; 3],
            health: 100.0,
            flags: 0,
            custom: Vec::new(),
        }
    }
}

/// One authoritative (server) or replicated (client) world state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionState {
    pub tick: u64,
    pub entities: BTreeMap<EntityId, EntityState>,
    /// Named opaque blobs: quest flags, world seed, score, ...
    pub globals: BTreeMap<String, Vec<u8>>,
    dirty: BTreeMap<EntityId, DirtyFlags>,
    removed: BTreeSet<EntityId>,
}

impl SessionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: EntityId) -> Option<&EntityState> {
        self.entities.get(&id)
    }

    /// Insert or replace an entity, marking it fully dirty and
    /// cancelling any pending tombstone for the id.
    pub fn upsert(&mut self, entity: EntityState) {
        self.removed.remove(&entity.id);
        self.dirty.insert(entity.id, DirtyFlags::ALL);
        self.entities.insert(entity.id, entity);
    }

    /// Mutate an entity in place, recording which field groups
    /// changed. Returns false when the id is unknown.
    pub fn mutate(
        &mut self,
        id: EntityId,
        flags: DirtyFlags,
        f: impl FnOnce(&mut EntityState),
    ) -> bool {
        match self.entities.get_mut(&id) {
            Some(entity) => {
                f(entity);
                *self.dirty.entry(id).or_insert(DirtyFlags::NONE) |= flags;
                true
            }
            None => false,
        }
    }

    /// Remove an entity, leaving a tombstone for the next delta.
    pub fn remove(&mut self, id: EntityId) -> bool {
        self.dirty.remove(&id);
        if self.entities.remove(&id).is_some() {
            self.removed.insert(id);
            true
        } else {
            false
        }
    }

    pub fn set_global(&mut self, name: impl Into<String>, value: Vec<u8>) {
        self.globals.insert(name.into(), value);
    }

    pub fn dirty_flags(&self, id: EntityId) -> DirtyFlags {
        self.dirty.get(&id).copied().unwrap_or(DirtyFlags::NONE)
    }

    pub fn dirty_ids(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.dirty.keys().copied()
    }

    pub fn removed_ids(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.removed.iter().copied()
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty() || !self.removed.is_empty()
    }

    /// Clear dirty flags and tombstones. Called after a delta
    /// covering them has been taken (see replication module);
    /// calling it without sending loses those updates.
    pub fn clear_dirty(&mut self) {
        self.dirty.clear();
        self.removed.clear();
    }

    /// Mark every entity dirty (e.g. a new client joined and
    /// needs a full snapshot through the delta path).
    pub fn mark_all_dirty(&mut self) {
        for id in self.entities.keys() {
            self.dirty.insert(*id, DirtyFlags::ALL);
        }
    }
}
