//! ECS column sync: mirror one component type from `tork_ecs`
//! into a [`BufferedMirror`].
//!
//! Each entity carrying the component owns a stable mirror slot
//! (its GPU instance index). Sync scans the component column via
//! `World::visit_component` (contiguous archetype chunks, no
//! per-entity lookup), encodes each value, and writes it through
//! the mirror's byte-compare path — so unchanged entities dirty
//! nothing regardless of tick bookkeeping. New entities append;
//! despawned entities are swap-removed and the moved entity's
//! slot mapping is fixed up, keeping the buffer dense for
//! indirect draw counts.
//!
//! Cost honesty: sync encodes every live entity every call
//! (O(n) CPU) to find the changed subset; the saving is in
//! upload bytes, not in scan cost. Games with huge mostly-static
//! populations should sync on change ticks and use this as the
//! correctness baseline.

use crate::error::VramError;
use crate::mirror::BufferedMirror;
use std::marker::PhantomData;
use tork_ecs_core::{Component, Entity, World};

/// What one sync did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub added: usize,
    pub removed: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Live mirrored elements after the sync.
    pub elements: usize,
}

pub struct EcsMirror<T, F>
where
    T: Component,
    F: Fn(&T, &mut [u8]),
{
    mirror: BufferedMirror,
    encode: F,
    /// Entity id -> slot, `u32::MAX` = unmirrored. Entity ids are
    /// dense, so this is an array lookup, not a hash — sync scans
    /// every live entity per call. Generation is verified against
    /// `entity_at`, so a recycled id never resolves stale.
    slot_by_id: Vec<u32>,
    entity_at: Vec<Option<Entity>>,
    seen: Vec<u64>,
    epoch: u64,
    scratch: Vec<u8>,
    _marker: PhantomData<fn(&T)>,
}

impl<T, F> EcsMirror<T, F>
where
    T: Component,
    F: Fn(&T, &mut [u8]),
{
    pub fn new(mirror: BufferedMirror, encode: F) -> Self {
        let stride = mirror.stride();
        EcsMirror {
            mirror,
            encode,
            slot_by_id: Vec::new(),
            entity_at: Vec::new(),
            seen: Vec::new(),
            epoch: 0,
            scratch: vec![0u8; stride],
            _marker: PhantomData,
        }
    }

    pub fn mirror(&self) -> &BufferedMirror {
        &self.mirror
    }

    pub fn mirror_mut(&mut self) -> &mut BufferedMirror {
        &mut self.mirror
    }

    pub fn into_mirror(self) -> BufferedMirror {
        self.mirror
    }

    /// GPU instance slot for an entity, if mirrored.
    pub fn slot_of(&self, entity: Entity) -> Option<usize> {
        let slot = *self.slot_by_id.get(entity.id as usize)?;
        if slot == u32::MAX {
            return None;
        }
        let slot = slot as usize;
        (self.entity_at.get(slot).copied().flatten() == Some(entity)).then_some(slot)
    }

    /// Entity at a mirror slot, if any.
    pub fn entity_at(&self, slot: usize) -> Option<Entity> {
        self.entity_at.get(slot).copied().flatten()
    }

    pub fn len(&self) -> usize {
        self.mirror.len()
    }

    pub fn is_empty(&self) -> bool {
        self.mirror.is_empty()
    }

    /// Sync the mirror with every entity carrying `T`.
    pub fn sync(&mut self, world: &mut World) -> Result<SyncReport, VramError> {
        self.epoch += 1;
        let epoch = self.epoch;
        let mut report = SyncReport::default();
        let mut sync_error: Option<VramError> = None;

        // Destructure so the visit closure can mutate mirror state
        // while the world is borrowed.
        let Self {
            mirror,
            encode,
            slot_by_id,
            entity_at,
            seen,
            scratch,
            ..
        } = self;
        world.visit_component::<T>(|entity, value, _changed_tick| {
            if sync_error.is_some() {
                return;
            }
            encode(value, scratch);
            let known = slot_by_id
                .get(entity.id as usize)
                .copied()
                .filter(|&s| s != u32::MAX)
                .map(|s| s as usize)
                .filter(|&s| entity_at.get(s).copied().flatten() == Some(entity));
            match known {
                Some(slot) => {
                    seen[slot] = epoch;
                    match mirror.write_bytes(slot, scratch) {
                        Ok(true) => report.updated += 1,
                        Ok(false) => report.unchanged += 1,
                        Err(e) => sync_error = Some(e),
                    }
                }
                None => match mirror.push_bytes(scratch) {
                    Ok(slot) => {
                        if entity.id as usize >= slot_by_id.len() {
                            slot_by_id.resize(entity.id as usize + 1, u32::MAX);
                        }
                        slot_by_id[entity.id as usize] = slot as u32;
                        if slot == entity_at.len() {
                            entity_at.push(Some(entity));
                            seen.push(epoch);
                        } else {
                            entity_at[slot] = Some(entity);
                            seen[slot] = epoch;
                        }
                        report.added += 1;
                    }
                    Err(e) => sync_error = Some(e),
                },
            }
        });
        if let Some(e) = sync_error {
            return Err(e);
        }

        // Removals: slots not seen this epoch, processed in
        // descending order so swap-remove fixups stay valid.
        let unseen: Vec<usize> = (0..self.entity_at.len())
            .filter(|&i| self.entity_at[i].is_some() && self.seen[i] != epoch)
            .collect();
        for slot in unseen.into_iter().rev() {
            if slot >= self.mirror.len() {
                continue;
            }
            let Some(removed) = self.entity_at[slot] else {
                continue;
            };
            if self.seen[slot] == epoch {
                continue;
            }
            if (removed.id as usize) < self.slot_by_id.len() {
                self.slot_by_id[removed.id as usize] = u32::MAX;
            }
            let last = self.mirror.len() - 1;
            let moved_entity = if slot != last {
                self.entity_at[last]
            } else {
                None
            };
            self.mirror.swap_remove(slot)?;
            self.entity_at.swap_remove(slot);
            self.seen.swap_remove(slot);
            if let Some(moved) = moved_entity {
                self.slot_by_id[moved.id as usize] = slot as u32;
            }
            report.removed += 1;
        }

        report.elements = self.mirror.len();
        Ok(report)
    }
}
