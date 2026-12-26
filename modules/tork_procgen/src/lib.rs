//! tork_procgen — procedural generation for TorkEngine.
//!
//! - WaveFunctionCollapse (tiled model): own Rust implementation of
//!   the algorithm (reference mxgmn/WaveFunctionCollapse is MIT;
//!   its sample tilesets are NOT — we ship no samples).
//! - Fractal value noise: own implementation in the spirit of
//!   FastNoiseLite (MIT); seeded, deterministic, fBm octaves.

/// Deterministic RNG (xoshiro-style splitmix seeding).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Self(seed ^ 0x9e37_79b9_7f4a_7c15) }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    pub fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}

// ---------------- WaveFunctionCollapse (tiled) ----------------

/// Tile with edge sockets [north, east, south, west]; two tiles may
/// sit adjacent when touching sockets are equal.
#[derive(Clone, Debug)]
pub struct Tile {
    pub name: &'static str,
    pub sockets: [u8; 4],
    pub weight: f32,
}

pub struct Wfc {
    pub width: usize,
    pub height: usize,
    tiles: Vec<Tile>,
    /// Possible tile indices per cell (bitmask when <= 64 tiles).
    possible: Vec<u64>,
}

impl Wfc {
    pub fn new(width: usize, height: usize, tiles: Vec<Tile>) -> Self {
        assert!(tiles.len() <= 64, "bitmask solver supports up to 64 tiles");
        let full = if tiles.len() == 64 { u64::MAX } else { (1u64 << tiles.len()) - 1 };
        Self { width, height, tiles, possible: vec![full; width * height] }
    }

    fn neighbours(&self, idx: usize) -> [(Option<usize>, usize, usize); 4] {
        let x = idx % self.width;
        let y = idx / self.width;
        // (neighbour, my socket dir, their socket dir)
        [
            (if y > 0 { Some(idx - self.width) } else { None }, 0, 2),
            (if x + 1 < self.width { Some(idx + 1) } else { None }, 1, 3),
            (if y + 1 < self.height { Some(idx + self.width) } else { None }, 2, 0),
            (if x > 0 { Some(idx - 1) } else { None }, 3, 1),
        ]
    }

    /// Arc-consistency propagation from a changed cell.
    fn propagate(&mut self, start: usize) -> bool {
        let mut stack = vec![start];
        while let Some(idx) = stack.pop() {
            for (neighbour, my_dir, their_dir) in self.neighbours(idx) {
                let Some(n) = neighbour else { continue };
                let allowed_sockets: u64 = {
                    let mut mask = 0u64;
                    let mut bits = self.possible[idx];
                    while bits != 0 {
                        let t = bits.trailing_zeros() as usize;
                        mask |= 1u64 << self.tiles[t].sockets[my_dir];
                        bits &= bits - 1;
                    }
                    mask
                };
                let before = self.possible[n];
                let mut after = 0u64;
                let mut bits = before;
                while bits != 0 {
                    let t = bits.trailing_zeros() as usize;
                    if allowed_sockets >> self.tiles[t].sockets[their_dir] & 1 == 1 {
                        after |= 1u64 << t;
                    }
                    bits &= bits - 1;
                }
                if after == 0 { return false; }
                if after != before {
                    self.possible[n] = after;
                    stack.push(n);
                }
            }
        }
        true
    }

    /// Solve; returns tile index per cell, or None on contradiction.
    /// Retries internally with advancing RNG state up to `attempts`.
    pub fn solve(&mut self, seed: u64, attempts: usize) -> Option<Vec<usize>> {
        let full = self.possible[0];
        let mut rng = Rng::new(seed);
        for _ in 0..attempts {
            for cell in self.possible.iter_mut() { *cell = full; }
            if let Some(solution) = self.solve_once(&mut rng) {
                return Some(solution);
            }
        }
        None
    }

    fn solve_once(&mut self, rng: &mut Rng) -> Option<Vec<usize>> {
        loop {
            // Pick lowest-entropy uncollapsed cell (ties: random).
            let mut best: Option<usize> = None;
            let mut best_count = u32::MAX;
            for (i, &mask) in self.possible.iter().enumerate() {
                let count = mask.count_ones();
                if count == 0 { return None; }
                if count > 1 && (count < best_count || (count == best_count && rng.below(2) == 0)) {
                    best = Some(i);
                    best_count = count;
                }
            }
            let Some(cell) = best else {
                return Some(self.possible.iter()
                    .map(|m| m.trailing_zeros() as usize).collect());
            };
            // Weighted choice among remaining tiles.
            let mask = self.possible[cell];
            let total: f32 = (0..self.tiles.len())
                .filter(|t| mask >> t & 1 == 1)
                .map(|t| self.tiles[t].weight).sum();
            let mut roll = rng.f32() * total;
            let mut chosen = mask.trailing_zeros() as usize;
            for t in 0..self.tiles.len() {
                if mask >> t & 1 == 1 {
                    roll -= self.tiles[t].weight;
                    if roll <= 0.0 { chosen = t; break; }
                }
            }
            self.possible[cell] = 1u64 << chosen;
            if !self.propagate(cell) { return None; }
        }
    }

    /// Verify a solution respects all socket rules.
    pub fn verify(&self, solution: &[usize]) -> bool {
        for (idx, &tile) in solution.iter().enumerate() {
            for (neighbour, my_dir, their_dir) in self.neighbours(idx) {
                if let Some(n) = neighbour {
                    if self.tiles[tile].sockets[my_dir]
                        != self.tiles[solution[n]].sockets[their_dir] {
                        return false;
                    }
                }
            }
        }
        true
    }
}

// ---------------- Fractal value noise ----------------

fn hash2(seed: u64, x: i64, y: i64) -> f32 {
    let mut h = seed ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 32;
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn smooth(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

/// Seeded value noise in [-1, 1], FastNoiseLite-style fBm.
pub struct Noise {
    pub seed: u64,
    pub frequency: f32,
    pub octaves: u32,
    pub lacunarity: f32,
    pub gain: f32,
}

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self { seed, frequency: 0.01, octaves: 4, lacunarity: 2.0, gain: 0.5 }
    }
    fn octave(&self, x: f32, y: f32) -> f32 {
        let xi = x.floor() as i64;
        let yi = y.floor() as i64;
        let xf = smooth(x - xi as f32);
        let yf = smooth(y - yi as f32);
        let v00 = hash2(self.seed, xi, yi);
        let v10 = hash2(self.seed, xi + 1, yi);
        let v01 = hash2(self.seed, xi, yi + 1);
        let v11 = hash2(self.seed, xi + 1, yi + 1);
        let top = v00 + (v10 - v00) * xf;
        let bottom = v01 + (v11 - v01) * xf;
        top + (bottom - top) * yf
    }
    pub fn get(&self, x: f32, y: f32) -> f32 {
        let mut amp = 1.0f32;
        let mut freq = self.frequency;
        let mut sum = 0.0f32;
        let mut norm = 0.0f32;
        for _ in 0..self.octaves {
            sum += amp * self.octave(x * freq, y * freq);
            norm += amp;
            amp *= self.gain;
            freq *= self.lacunarity;
        }
        sum / norm
    }
    /// Heightmap grid in [0,1].
    pub fn heightmap(&self, width: usize, height: usize) -> Vec<f32> {
        (0..width * height)
            .map(|i| (self.get((i % width) as f32, (i / width) as f32) + 1.0) / 2.0)
            .collect()
    }
}
