//! tork_stream — world chunk streaming + LOD rings for TorkEngine.
//!
//! Godot has no built-in world streaming; Dagor streams large worlds
//! with distance rings. Own implementation: a chunk grid around the
//! viewer, LOD level by ring distance, budgeted load/unload queues so
//! streaming never spikes a frame, hysteresis so border chunks do not
//! thrash. Renderer-agnostic: the engine loads whatever a chunk holds.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkCoord {
    pub x: i32,
    pub z: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChunkState {
    /// Wanted, waiting in the load queue.
    Queued,
    /// Loaded at this LOD (0 = full detail).
    Loaded(u8),
    /// Wanted out, waiting in the unload queue.
    Unloading,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    Load { coord: ChunkCoord, lod: u8 },
    Unload { coord: ChunkCoord },
    LodChanged { coord: ChunkCoord, from: u8, to: u8 },
}

pub struct StreamConfig {
    /// World units per chunk edge.
    pub chunk_size: f32,
    /// Ring radii in chunks per LOD level, ascending.
    /// e.g. [2, 4, 8] = LOD0 within 2, LOD1 within 4, LOD2 within 8.
    pub lod_radii: Vec<i32>,
    /// Extra chunks beyond the outer radius before unload (hysteresis).
    pub hysteresis: i32,
    /// Max load+unload events emitted per update (frame budget).
    pub budget_per_update: usize,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self { chunk_size: 64.0, lod_radii: vec![2, 4, 8], hysteresis: 1, budget_per_update: 8 }
    }
}

pub struct Streamer {
    config: StreamConfig,
    chunks: HashMap<ChunkCoord, ChunkState>,
    load_queue: Vec<(i32, ChunkCoord, u8)>, // (distance, coord, lod)
    last_center: Option<ChunkCoord>,
    unload_queue: Vec<ChunkCoord>,
}

impl Streamer {
    pub fn new(config: StreamConfig) -> Self {
        assert!(!config.lod_radii.is_empty(), "need at least one LOD ring");
        Self { config, chunks: HashMap::new(), load_queue: Vec::new(), unload_queue: Vec::new(), last_center: None }
    }

    pub fn chunk_at(&self, world_x: f32, world_z: f32) -> ChunkCoord {
        ChunkCoord {
            x: (world_x / self.config.chunk_size).floor() as i32,
            z: (world_z / self.config.chunk_size).floor() as i32,
        }
    }

    fn lod_for_distance(&self, dist: i32) -> Option<u8> {
        self.config.lod_radii.iter().position(|&r| dist <= r).map(|i| i as u8)
    }

    pub fn state(&self, coord: ChunkCoord) -> Option<ChunkState> {
        self.chunks.get(&coord).copied()
    }
    pub fn loaded_count(&self) -> usize {
        self.chunks.values().filter(|s| matches!(s, ChunkState::Loaded(_))).count()
    }
    pub fn tracked_count(&self) -> usize { self.chunks.len() }

    /// Move the viewer; returns budgeted stream events for this frame.
    /// Nearest loads first; unloads drain before new loads beyond budget.
    pub fn update(&mut self, viewer_x: f32, viewer_z: f32) -> Vec<StreamEvent> {
        let center = self.chunk_at(viewer_x, viewer_z);
        // Same chunk as last update: only drain queues, no ring recompute.
        if self.last_center == Some(center) && self.load_queue.is_empty() && self.unload_queue.is_empty() {
            return Vec::new();
        }
        self.last_center = Some(center);
        let outer = *self.config.lod_radii.last().unwrap();
        let keep_radius = outer + self.config.hysteresis;

        // Desired set with LOD.
        let mut desired: HashMap<ChunkCoord, u8> = HashMap::new();
        for dz in -outer..=outer {
            for dx in -outer..=outer {
                let dist = dx.abs().max(dz.abs()); // Chebyshev rings
                if let Some(lod) = self.lod_for_distance(dist) {
                    desired.insert(ChunkCoord { x: center.x + dx, z: center.z + dz }, lod);
                }
            }
        }

        let mut events = Vec::new();

        // Queue unloads for tracked chunks outside keep radius.
        let tracked: Vec<ChunkCoord> = self.chunks.keys().copied().collect();
        for coord in tracked {
            let dist = (coord.x - center.x).abs().max((coord.z - center.z).abs());
            if dist > keep_radius && !desired.contains_key(&coord) {
                if self.chunks.get(&coord) != Some(&ChunkState::Unloading) {
                    self.chunks.insert(coord, ChunkState::Unloading);
                    self.unload_queue.push(coord);
                }
            }
        }
        // Drop queued loads that are no longer desired.
        self.load_queue.retain(|(_, coord, _)| desired.contains_key(coord));
        let queued: HashSet<ChunkCoord> = self.load_queue.iter().map(|(_, c, _)| *c).collect();

        for (&coord, &lod) in &desired {
            match self.chunks.get(&coord) {
                None => {
                    if !queued.contains(&coord) {
                        let dist = (coord.x - center.x).abs().max((coord.z - center.z).abs());
                        self.chunks.insert(coord, ChunkState::Queued);
                        self.load_queue.push((dist, coord, lod));
                    }
                }
                Some(ChunkState::Loaded(current)) if *current != lod => {
                    events.push(StreamEvent::LodChanged { coord, from: *current, to: lod });
                    self.chunks.insert(coord, ChunkState::Loaded(lod));
                }
                Some(ChunkState::Unloading) => {
                    // Wanted again before unload drained: cancel unload.
                    self.unload_queue.retain(|c| *c != coord);
                    self.chunks.insert(coord, ChunkState::Loaded(lod));
                }
                _ => {}
            }
        }

        // Budgeted drain: unloads first (free memory), then nearest loads.
        let mut budget = self.config.budget_per_update;
        while budget > 0 {
            match self.unload_queue.pop() {
                Some(coord) => {
                    self.chunks.remove(&coord);
                    events.push(StreamEvent::Unload { coord });
                    budget -= 1;
                }
                None => break,
            }
        }
        self.load_queue.sort_by_key(|(dist, _, _)| *dist);
        while budget > 0 && !self.load_queue.is_empty() {
            let (_, coord, lod) = self.load_queue.remove(0);
            // LOD may have changed while queued; recompute.
            let lod = desired.get(&coord).copied().unwrap_or(lod);
            self.chunks.insert(coord, ChunkState::Loaded(lod));
            events.push(StreamEvent::Load { coord, lod });
            budget -= 1;
        }
        events
    }

    /// Drain everything immediately (level load / teleport).
    pub fn flush(&mut self, viewer_x: f32, viewer_z: f32) -> Vec<StreamEvent> {
        let saved = self.config.budget_per_update;
        self.config.budget_per_update = usize::MAX;
        let mut all = Vec::new();
        loop {
            let events = self.update(viewer_x, viewer_z);
            if events.is_empty() { break; }
            all.extend(events);
        }
        self.config.budget_per_update = saved;
        all
    }
}
