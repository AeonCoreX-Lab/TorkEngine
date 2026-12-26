//! Sector-keyed persistent storage: the world is divided into a
//! grid of sectors; bodies/items live in their sector so streaming
//! only loads what is near, and save files store per-sector blobs.

use crate::corpse::PersistentBody;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SectorKey {
    pub x: i32,
    pub z: i32,
}

pub struct SectorStore {
    pub sector_size: f32,
    sectors: HashMap<SectorKey, Vec<PersistentBody>>,
    next_id: u64,
}

impl SectorStore {
    pub fn new(sector_size: f32) -> Self {
        Self { sector_size: sector_size.max(1.0), sectors: HashMap::new(), next_id: 1 }
    }

    pub fn key_for(&self, pos: [f32; 3]) -> SectorKey {
        SectorKey {
            x: (pos[0] / self.sector_size).floor() as i32,
            z: (pos[2] / self.sector_size).floor() as i32,
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn insert(&mut self, body: PersistentBody) -> SectorKey {
        let key = self.key_for(body.pos);
        self.sectors.entry(key).or_default().push(body);
        key
    }

    pub fn sector(&self, key: SectorKey) -> &[PersistentBody] {
        self.sectors.get(&key).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn sector_mut(&mut self, key: SectorKey) -> Option<&mut Vec<PersistentBody>> {
        self.sectors.get_mut(&key)
    }

    pub fn total_bodies(&self) -> usize {
        self.sectors.values().map(|v| v.len()).sum()
    }

    pub fn sector_count(&self) -> usize {
        self.sectors.len()
    }

    /// All bodies within `radius` of a point (checks the sectors the
    /// circle overlaps, then exact distance).
    pub fn nearby(&self, point: [f32; 3], radius: f32) -> Vec<&PersistentBody> {
        let min = self.key_for([point[0] - radius, 0.0, point[2] - radius]);
        let max = self.key_for([point[0] + radius, 0.0, point[2] + radius]);
        let mut out = Vec::new();
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                for b in self.sector(SectorKey { x, z }) {
                    let dx = b.pos[0] - point[0];
                    let dz = b.pos[2] - point[2];
                    if dx * dx + dz * dz <= radius * radius {
                        out.push(b);
                    }
                }
            }
        }
        out
    }

    /// Remove dust-stage bodies everywhere; returns how many.
    /// Empty sectors are dropped so saves stay small.
    pub fn purge_dust(&mut self, now_hour: f64) -> usize {
        let mut removed = 0usize;
        self.sectors.retain(|_, bodies| {
            let before = bodies.len();
            bodies.retain(|b| b.stage(now_hour) != crate::corpse::DecayStage::Dust);
            removed += before - bodies.len();
            !bodies.is_empty()
        });
        removed
    }

    /// Deterministic sector key list (sorted) for save iteration.
    pub fn keys_sorted(&self) -> Vec<SectorKey> {
        let mut keys: Vec<_> = self.sectors.keys().copied().collect();
        keys.sort();
        keys
    }
}
