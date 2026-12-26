//! Runtime Virtual Texturing page cache (CPU logic).
//!
//! The world surface is divided into tiles; only tiles near the
//! camera get slots in a fixed-size GPU atlas. This cache maps
//! tile -> atlas slot with LRU eviction and reports which tiles
//! need (re)rendering into the atlas this frame. The GPU side is a
//! Godot RenderingDevice atlas image + page-table texture; this
//! module owns the residency decisions, which is where RVT bugs
//! live, and it is fully unit-tested.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileId {
    pub x: i32,
    pub z: i32,
    /// Mip level: 0 = finest.
    pub level: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Already resident in this atlas slot.
    Hit(usize),
    /// Newly assigned slot; caller must render the tile into it.
    Miss(usize),
}

pub struct PageCache {
    capacity: usize,
    slots: HashMap<TileId, usize>,
    /// Slot -> tile (reverse map), None = free.
    slot_tile: Vec<Option<TileId>>,
    /// Slot -> last-used tick.
    last_used: Vec<u64>,
    tick: u64,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

impl PageCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            slots: HashMap::new(),
            slot_tile: vec![None; capacity],
            last_used: vec![0; capacity],
            tick: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    pub fn request(&mut self, tile: TileId) -> Request {
        self.tick += 1;
        if let Some(&slot) = self.slots.get(&tile) {
            self.last_used[slot] = self.tick;
            self.hits += 1;
            return Request::Hit(slot);
        }
        self.misses += 1;
        // Free slot first, else evict least recently used.
        let slot = match self.slot_tile.iter().position(|s| s.is_none()) {
            Some(s) => s,
            None => {
                let s = (0..self.capacity)
                    .min_by_key(|&i| self.last_used[i])
                    .unwrap_or(0);
                if let Some(old) = self.slot_tile[s].take() {
                    self.slots.remove(&old);
                    self.evictions += 1;
                }
                s
            }
        };
        self.slot_tile[slot] = Some(tile);
        self.slots.insert(tile, slot);
        self.last_used[slot] = self.tick;
        Request::Miss(slot)
    }

    pub fn is_resident(&self, tile: TileId) -> bool {
        self.slots.contains_key(&tile)
    }

    pub fn resident_count(&self) -> usize {
        self.slots.len()
    }

    /// Tiles intersecting a world rect at one mip level, nearest the
    /// centre first (render priority order).
    pub fn tiles_for_rect(cx: f32, cz: f32, half_extent: f32, tile_size: f32,
                          level: u8) -> Vec<TileId> {
        let size = tile_size * (1u32 << level) as f32;
        let x0 = ((cx - half_extent) / size).floor() as i32;
        let x1 = ((cx + half_extent) / size).floor() as i32;
        let z0 = ((cz - half_extent) / size).floor() as i32;
        let z1 = ((cz + half_extent) / size).floor() as i32;
        let mut tiles = Vec::new();
        for z in z0..=z1 {
            for x in x0..=x1 {
                tiles.push(TileId { x, z, level });
            }
        }
        tiles.sort_by_key(|t| {
            let dx = (t.x as f32 + 0.5) * size - cx;
            let dz = (t.z as f32 + 0.5) * size - cz;
            (dx * dx + dz * dz) as i64
        });
        tiles
    }
}
