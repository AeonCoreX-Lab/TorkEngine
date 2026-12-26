//! Cellular-automata fire propagation over a vegetation grid.
//!
//! Each cell has fuel, moisture and a state (Unburned / Burning /
//! Burned). Burning cells consume fuel, heat neighbours, and ignite
//! them with probability shaped by fuel, moisture and wind
//! direction. Deterministic: a seeded hash per (cell, tick) drives
//! ignition rolls, so replays match exactly.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellState {
    Unburned,
    Burning,
    Burned,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    /// Fuel load in [0,1]; 0 = bare ground, never burns.
    pub fuel: f32,
    /// Moisture in [0,1]; 1 = soaked, effectively fireproof.
    pub moisture: f32,
    /// Current fire intensity in [0,1] while Burning.
    pub intensity: f32,
    pub state: CellState,
    /// Vegetation health in [0,1] (regrowth module drives recovery).
    pub health: f32,
}

impl Default for Cell {
    fn default() -> Self {
        Self { fuel: 0.8, moisture: 0.2, intensity: 0.0, state: CellState::Unburned, health: 1.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FireSettings {
    /// Base ignition probability per neighbour per tick.
    pub spread_rate: f32,
    /// Fuel consumed per tick at intensity 1.
    pub burn_rate: f32,
    /// Wind direction (unit-ish, x/z) and strength in [0,1].
    pub wind: [f32; 2],
    pub wind_strength: f32,
    /// Diagonal neighbours spread at this factor.
    pub diagonal_factor: f32,
}

impl Default for FireSettings {
    fn default() -> Self {
        Self {
            spread_rate: 0.55,
            burn_rate: 0.08,
            wind: [1.0, 0.0],
            wind_strength: 0.5,
            diagonal_factor: 0.6,
        }
    }
}

pub struct FireGrid {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
    pub settings: FireSettings,
    pub tick_count: u64,
    seed: u64,
}

fn hash01(seed: u64, x: usize, z: usize, tick: u64) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ tick.wrapping_mul(0x1656_6679_19E3_779F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

impl FireGrid {
    pub fn new(width: usize, height: usize, settings: FireSettings, seed: u64) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
            settings,
            tick_count: 0,
            seed,
        }
    }

    pub fn idx(&self, x: usize, z: usize) -> usize {
        z * self.width + x
    }
    pub fn cell(&self, x: usize, z: usize) -> &Cell {
        &self.cells[self.idx(x, z)]
    }
    pub fn cell_mut(&mut self, x: usize, z: usize) -> &mut Cell {
        let i = self.idx(x, z);
        &mut self.cells[i]
    }

    /// Ignite a cell if it has fuel. Returns whether it caught.
    pub fn ignite(&mut self, x: usize, z: usize) -> bool {
        if x >= self.width || z >= self.height {
            return false;
        }
        let c = self.cell_mut(x, z);
        if c.state == CellState::Unburned && c.fuel > 0.01 && c.moisture < 0.98 {
            c.state = CellState::Burning;
            c.intensity = 0.3;
            true
        } else {
            false
        }
    }

    pub fn burning_count(&self) -> usize {
        self.cells.iter().filter(|c| c.state == CellState::Burning).count()
    }
    pub fn burned_count(&self) -> usize {
        self.cells.iter().filter(|c| c.state == CellState::Burned).count()
    }

    /// Advance one tick. Returns the number of newly ignited cells.
    pub fn tick(&mut self) -> usize {
        self.tick_count += 1;
        let (w, h) = (self.width as i64, self.height as i64);
        let s = self.settings;
        let wind_len = (s.wind[0] * s.wind[0] + s.wind[1] * s.wind[1]).sqrt().max(1e-6);
        let wind = [s.wind[0] / wind_len, s.wind[1] / wind_len];

        // Phase 1: decide ignitions from the current burning set
        // (double-buffered decisions, no order dependence).
        let mut ignitions: Vec<usize> = Vec::new();
        for z in 0..h {
            for x in 0..w {
                let i = (z * w + x) as usize;
                let c = self.cells[i];
                if c.state != CellState::Unburned || c.fuel <= 0.01 {
                    continue;
                }
                let mut p = 0.0f32;
                for dz in -1i64..=1 {
                    for dx in -1i64..=1 {
                        if dx == 0 && dz == 0 {
                            continue;
                        }
                        let (nx, nz) = (x + dx, z + dz);
                        if nx < 0 || nz < 0 || nx >= w || nz >= h {
                            continue;
                        }
                        let n = self.cells[(nz * w + nx) as usize];
                        if n.state != CellState::Burning {
                            continue;
                        }
                        // Direction from burning neighbour to this cell.
                        let dir = [(-dx) as f32, (-dz) as f32];
                        let dl = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
                        let align = (dir[0] / dl) * wind[0] + (dir[1] / dl) * wind[1];
                        let wind_factor = 1.0 + align * s.wind_strength;
                        let diag = if dx != 0 && dz != 0 { s.diagonal_factor } else { 1.0 };
                        p += s.spread_rate
                            * n.intensity
                            * c.fuel
                            * (1.0 - c.moisture)
                            * wind_factor.max(0.05)
                            * diag;
                    }
                }
                if p > 0.0 && hash01(self.seed, x as usize, z as usize, self.tick_count) < p.min(1.0) {
                    ignitions.push(i);
                }
            }
        }

        // Phase 2: burn down fuel, grow intensity, burn out.
        for c in &mut self.cells {
            if c.state == CellState::Burning {
                c.intensity = (c.intensity + 0.25).min(1.0);
                c.fuel = (c.fuel - s.burn_rate * c.intensity).max(0.0);
                c.health = (c.health - 0.2 * c.intensity).max(0.0);
                c.moisture = (c.moisture - 0.1).max(0.0);
                if c.fuel <= 0.01 {
                    c.state = CellState::Burned;
                    c.intensity = 0.0;
                    c.health = 0.0;
                }
            }
        }
        let n = ignitions.len();
        for i in ignitions {
            self.cells[i].state = CellState::Burning;
            self.cells[i].intensity = 0.3;
        }
        n
    }
}
