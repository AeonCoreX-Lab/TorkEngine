//! Spatial-hash neighbour search (own implementation).
//!
//! Particles are stably sorted by hashed cell key (cell size = kernel
//! radius `h`), so each cell occupies a contiguous run. Neighbour
//! queries scan the 27 adjacent cells in a fixed order and, inside a
//! cell, in original particle-index order. The result is therefore
//! fully deterministic: no hash-map iteration order can leak into the
//! simulation. The map is used for key -> run lookup only.

use crate::vec3::Vec3;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Fast non-cryptographic hasher for already-mixed i64 cell keys
/// (std SipHash dominates neighbour-build time otherwise). Keys are
/// our own packed coordinates, never attacker-controlled input.
#[derive(Default)]
struct FastHasher(u64);
impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_i64(&mut self, n: i64) {
        self.0 = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}
type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

#[derive(Default)]
pub struct SpatialHash {
    cell: f32,
    /// Particle indices sorted by cell key (stable).
    sorted: Vec<u32>,
    /// cell key -> [start, end) run in `sorted`.
    runs: FastMap<i64, (u32, u32)>,
    keyed: Vec<(i64, u32)>,
}

fn cell_coord(v: f32, cell: f32) -> i32 {
    (v / cell).floor() as i32
}

/// Mix cell coordinates into one key. Collisions between far-apart
/// cells only cost extra distance checks (candidates are always
/// distance-filtered), never wrong neighbours.
fn cell_key(cx: i32, cy: i32, cz: i32) -> i64 {
    // Pack 21 bits per axis: injective for cell coords within
    // +/-2^20 cells (far beyond any sane scene at fluid spacing).
    // Beyond that, collisions only cost extra distance checks;
    // `neighbours` also de-duplicates visited keys so a collision
    // can never yield a particle twice.
    const MASK: i64 = 0x1F_FFFF;
    ((cx as i64 & MASK) << 42) | ((cy as i64 & MASK) << 21) | (cz as i64 & MASK)
}

impl SpatialHash {
    pub fn new(cell: f32) -> Self {
        assert!(cell > 0.0 && cell.is_finite());
        Self {
            cell,
            sorted: Vec::new(),
            runs: FastMap::default(),
            keyed: Vec::new(),
        }
    }

    pub fn rebuild(&mut self, positions: &[Vec3]) {
        self.keyed.clear();
        self.keyed.extend(positions.iter().enumerate().map(|(i, p)| {
            (
                cell_key(
                    cell_coord(p.x, self.cell),
                    cell_coord(p.y, self.cell),
                    cell_coord(p.z, self.cell),
                ),
                i as u32,
            )
        }));
        let keyed = &mut self.keyed;
        // Stable sort: equal keys keep ascending particle index.
        keyed.sort_by_key(|&(k, _)| k);
        self.sorted.clear();
        self.sorted.extend(keyed.iter().map(|&(_, i)| i));
        self.runs.clear();
        let mut start = 0usize;
        while start < keyed.len() {
            let key = keyed[start].0;
            let mut end = start + 1;
            while end < keyed.len() && keyed[end].0 == key {
                end += 1;
            }
            self.runs.insert(key, (start as u32, end as u32));
            start = end;
        }
    }

    /// Append indices of particles within `radius` of `positions[i]`
    /// (excluding `i` itself) to `out`, in deterministic order.
    /// `radius` must be <= cell size for the 27-cell scan to be exact.
    pub fn neighbours(&self, positions: &[Vec3], i: usize, radius: f32, out: &mut Vec<u32>) {
        debug_assert!(radius <= self.cell);
        let p = positions[i];
        let (cx, cy, cz) = (
            cell_coord(p.x, self.cell),
            cell_coord(p.y, self.cell),
            cell_coord(p.z, self.cell),
        );
        let r2 = radius * radius;
        let mut visited = [i64::MIN; 27];
        let mut visited_n = 0;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = cell_key(cx + dx, cy + dy, cz + dz);
                    if visited[..visited_n].contains(&key) {
                        continue;
                    }
                    visited[visited_n] = key;
                    visited_n += 1;
                    if let Some(&(s, e)) = self.runs.get(&key) {
                        for &j in &self.sorted[s as usize..e as usize] {
                            if j as usize != i
                                && (p - positions[j as usize]).length_sq() < r2
                            {
                                out.push(j);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Build flat neighbour lists for every particle:
    /// `offsets[i]..offsets[i+1]` indexes into the returned list.
    pub fn build_lists(&self, positions: &[Vec3], radius: f32) -> (Vec<u32>, Vec<u32>) {
        let mut offsets = Vec::new();
        let mut list = Vec::new();
        self.build_lists_into(positions, radius, &mut offsets, &mut list);
        (offsets, list)
    }

    /// Allocation-reusing variant used by the solver's hot loop.
    pub fn build_lists_into(
        &self,
        positions: &[Vec3],
        radius: f32,
        offsets: &mut Vec<u32>,
        list: &mut Vec<u32>,
    ) {
        offsets.clear();
        list.clear();
        offsets.reserve(positions.len() + 1);
        offsets.push(0);
        for i in 0..positions.len() {
            self.neighbours(positions, i, radius, list);
            offsets.push(list.len() as u32);
        }
    }
}
