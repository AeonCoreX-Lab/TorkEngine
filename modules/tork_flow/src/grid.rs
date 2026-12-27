//! The 3D collocated grid: density, excess temperature, velocity
//! and an obstacle mask, with trilinear sampling.

use crate::emitter::Emitter;
use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowSettings {
    /// Upward acceleration per unit of excess temperature.
    pub buoyancy_temperature: f32,
    /// Downward acceleration per unit of density (smoke weight).
    pub buoyancy_density: f32,
    /// Vorticity-confinement strength; 0 disables it.
    pub vorticity_strength: f32,
    /// Density dissipation rate (1/s, exponential decay).
    pub density_dissipation: f32,
    /// Excess-temperature dissipation rate (1/s, toward ambient).
    pub temperature_dissipation: f32,
    /// Velocity damping rate (1/s, exponential).
    pub velocity_damping: f32,
    /// Ambient excess temperature (temperature is stored as excess
    /// over ambient, so this is normally 0).
    pub ambient_temperature: f32,
    /// Jacobi iterations for the pressure projection; 0 skips it.
    pub pressure_iterations: usize,
    /// Hard speed cap (world units/s) as a blow-up guard.
    pub max_speed: f32,
    /// Worker threads for the slab-parallel kernels: 0 = auto
    /// (available parallelism), 1 = serial. Results are bitwise
    /// identical for any value; small grids stay serial
    /// regardless (see `parallel::PARALLEL_MIN_CELLS`).
    pub threads: usize,
}

impl Default for FlowSettings {
    fn default() -> Self {
        Self {
            buoyancy_temperature: 2.0,
            buoyancy_density: 0.5,
            vorticity_strength: 1.0,
            density_dissipation: 0.1,
            temperature_dissipation: 0.5,
            velocity_damping: 0.05,
            ambient_temperature: 0.0,
            pressure_iterations: 30,
            max_speed: 20.0,
            threads: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowStats {
    /// Sum of density * cell volume.
    pub total_density: f32,
    pub max_density: f32,
    pub max_temperature: f32,
    pub max_speed: f32,
    /// Sum of 0.5 |v|^2 * cell volume over fluid cells.
    pub kinetic_energy: f32,
    /// Density-weighted centre of mass (world space); grid centre
    /// when there is no density.
    pub center_of_mass: Vec3,
}

#[derive(Clone, Debug)]
pub struct FlowGrid {
    pub(crate) dims: [usize; 3],
    pub(crate) cell_size: f32,
    pub(crate) settings: FlowSettings,
    pub(crate) density: Vec<f32>,
    pub(crate) temperature: Vec<f32>,
    pub(crate) velocity: Vec<Vec3>,
    pub(crate) obstacle: Vec<bool>,
    pub(crate) emitters: Vec<Emitter>,
    // Reused kernel scratch (allocated lazily on first step, then
    // kept): advection targets, curl, divergence and the two
    // Jacobi pressure buffers. ~44 bytes/cell on top of the
    // fields, in exchange for zero allocation per step.
    pub(crate) scratch_velocity: Vec<Vec3>,
    pub(crate) scratch_density: Vec<f32>,
    pub(crate) scratch_temperature: Vec<f32>,
    pub(crate) scratch_curl: Vec<Vec3>,
    pub(crate) scratch_divergence: Vec<f32>,
    pub(crate) scratch_pressure: Vec<f32>,
    pub(crate) scratch_pressure_next: Vec<f32>,
}

impl FlowGrid {
    pub fn new(dims: [usize; 3], cell_size: f32, settings: FlowSettings) -> Self {
        let dims = [dims[0].max(3), dims[1].max(3), dims[2].max(3)];
        let n = dims[0] * dims[1] * dims[2];
        Self {
            dims,
            cell_size: cell_size.max(1e-6),
            settings,
            density: vec![0.0; n],
            temperature: vec![settings.ambient_temperature; n],
            velocity: vec![Vec3::ZERO; n],
            obstacle: vec![false; n],
            emitters: Vec::new(),
            scratch_velocity: Vec::new(),
            scratch_density: Vec::new(),
            scratch_temperature: Vec::new(),
            scratch_curl: Vec::new(),
            scratch_divergence: Vec::new(),
            scratch_pressure: Vec::new(),
            scratch_pressure_next: Vec::new(),
        }
    }

    pub fn dims(&self) -> [usize; 3] {
        self.dims
    }
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }
    pub fn settings(&self) -> FlowSettings {
        self.settings
    }
    pub fn set_settings(&mut self, settings: FlowSettings) {
        self.settings = settings;
    }

    /// Threads the kernels will actually use: the configured
    /// count (0 = available parallelism), capped by the number
    /// of z-slabs and a hard maximum, and forced to 1 on grids
    /// too small to amortise thread spawning.
    pub fn effective_threads(&self) -> usize {
        let cells = self.dims[0] * self.dims[1] * self.dims[2];
        if cells < crate::parallel::PARALLEL_MIN_CELLS {
            return 1;
        }
        let want = if self.settings.threads == 0 {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        } else {
            self.settings.threads
        };
        want.clamp(1, crate::parallel::MAX_THREADS)
            .min(self.dims[2])
    }

    pub(crate) fn ensure_scratch(&mut self) {
        let n = self.dims[0] * self.dims[1] * self.dims[2];
        if self.scratch_velocity.len() != n {
            self.scratch_velocity = vec![Vec3::ZERO; n];
            self.scratch_density = vec![0.0; n];
            self.scratch_temperature = vec![self.settings.ambient_temperature; n];
            self.scratch_curl = vec![Vec3::ZERO; n];
            self.scratch_divergence = vec![0.0; n];
            self.scratch_pressure = vec![0.0; n];
            self.scratch_pressure_next = vec![0.0; n];
        }
    }
    /// World-space size of the domain (origin is the min corner).
    pub fn world_size(&self) -> Vec3 {
        Vec3::new(
            self.dims[0] as f32,
            self.dims[1] as f32,
            self.dims[2] as f32,
        ) * self.cell_size
    }

    pub(crate) fn idx(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.dims[1] + y) * self.dims[0] + x
    }
    pub(crate) fn in_bounds(&self, x: i32, y: i32, z: i32) -> bool {
        x >= 0
            && y >= 0
            && z >= 0
            && (x as usize) < self.dims[0]
            && (y as usize) < self.dims[1]
            && (z as usize) < self.dims[2]
    }
    pub fn cell_center(&self, x: usize, y: usize, z: usize) -> Vec3 {
        Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5) * self.cell_size
    }

    // ---- emitters -------------------------------------------------

    pub fn add_emitter(&mut self, emitter: Emitter) -> usize {
        self.emitters.push(emitter);
        self.emitters.len() - 1
    }
    pub fn emitters_mut(&mut self) -> &mut [Emitter] {
        &mut self.emitters
    }
    pub fn clear_emitters(&mut self) {
        self.emitters.clear();
    }

    // ---- obstacles ------------------------------------------------

    pub fn set_obstacle_cell(&mut self, x: usize, y: usize, z: usize, solid: bool) {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            let i = self.idx(x, y, z);
            self.obstacle[i] = solid;
            if solid {
                self.velocity[i] = Vec3::ZERO;
                self.density[i] = 0.0;
                self.temperature[i] = self.settings.ambient_temperature;
            }
        }
    }

    /// Mark every cell whose centre lies in the world-space box.
    pub fn set_obstacle_box(&mut self, min: Vec3, max: Vec3, solid: bool) {
        for z in 0..self.dims[2] {
            for y in 0..self.dims[1] {
                for x in 0..self.dims[0] {
                    let c = self.cell_center(x, y, z);
                    if c.x >= min.x && c.x <= max.x && c.y >= min.y && c.y <= max.y && c.z >= min.z
                        && c.z <= max.z
                    {
                        self.set_obstacle_cell(x, y, z, solid);
                    }
                }
            }
        }
    }

    pub fn set_obstacle_sphere(&mut self, center: Vec3, radius: f32, solid: bool) {
        for z in 0..self.dims[2] {
            for y in 0..self.dims[1] {
                for x in 0..self.dims[0] {
                    if (self.cell_center(x, y, z) - center).length() <= radius {
                        self.set_obstacle_cell(x, y, z, solid);
                    }
                }
            }
        }
    }

    pub fn is_obstacle(&self, x: usize, y: usize, z: usize) -> bool {
        x < self.dims[0]
            && y < self.dims[1]
            && z < self.dims[2]
            && self.obstacle[self.idx(x, y, z)]
    }
    pub fn obstacle_count(&self) -> usize {
        self.obstacle.iter().filter(|&&o| o).count()
    }

    // ---- direct field access --------------------------------------

    pub fn density_at_cell(&self, x: usize, y: usize, z: usize) -> f32 {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            self.density[self.idx(x, y, z)]
        } else {
            0.0
        }
    }
    pub fn temperature_at_cell(&self, x: usize, y: usize, z: usize) -> f32 {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            self.temperature[self.idx(x, y, z)]
        } else {
            self.settings.ambient_temperature
        }
    }
    pub fn velocity_at_cell(&self, x: usize, y: usize, z: usize) -> Vec3 {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            self.velocity[self.idx(x, y, z)]
        } else {
            Vec3::ZERO
        }
    }
    pub fn set_density_cell(&mut self, x: usize, y: usize, z: usize, value: f32) {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            let i = self.idx(x, y, z);
            if !self.obstacle[i] {
                self.density[i] = value.max(0.0);
            }
        }
    }
    pub fn set_temperature_cell(&mut self, x: usize, y: usize, z: usize, value: f32) {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            let i = self.idx(x, y, z);
            if !self.obstacle[i] {
                self.temperature[i] = value;
            }
        }
    }
    pub fn set_velocity_cell(&mut self, x: usize, y: usize, z: usize, value: Vec3) {
        if x < self.dims[0] && y < self.dims[1] && z < self.dims[2] {
            let i = self.idx(x, y, z);
            if !self.obstacle[i] {
                self.velocity[i] = value;
            }
        }
    }
    pub fn set_velocity_all(&mut self, value: Vec3) {
        for i in 0..self.velocity.len() {
            if !self.obstacle[i] {
                self.velocity[i] = value;
            }
        }
    }

    /// Add a spherical blob of density (and optional excess heat).
    pub fn add_blob(&mut self, center: Vec3, radius: f32, density: f32, temperature: f32) {
        for z in 0..self.dims[2] {
            for y in 0..self.dims[1] {
                for x in 0..self.dims[0] {
                    let d = (self.cell_center(x, y, z) - center).length();
                    if d <= radius {
                        let falloff = 1.0 - d / radius.max(1e-6);
                        let i = self.idx(x, y, z);
                        if !self.obstacle[i] {
                            self.density[i] += density * falloff;
                            self.temperature[i] += temperature * falloff;
                        }
                    }
                }
            }
        }
    }

    // ---- trilinear sampling (world space) -------------------------

    pub fn sample_density(&self, point: Vec3) -> f32 {
        self.sample_scalar(&self.density, self.world_to_grid(point), true)
    }
    pub fn sample_temperature(&self, point: Vec3) -> f32 {
        self.sample_scalar(&self.temperature, self.world_to_grid(point), false)
    }
    pub fn sample_velocity(&self, point: Vec3) -> Vec3 {
        self.sample_velocity_grid(self.world_to_grid(point))
    }

    /// Grid coordinates where cell centres sit at integers.
    pub(crate) fn world_to_grid(&self, p: Vec3) -> Vec3 {
        p * (1.0 / self.cell_size) - Vec3::new(0.5, 0.5, 0.5)
    }

    pub(crate) fn sample_scalar(&self, field: &[f32], g: Vec3, zero_in_obstacle: bool) -> f32 {
        let (base, frac) = self.trilinear_coords(g);
        let mut sum = 0.0;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    let (x, y, z) = (base[0] + dx, base[1] + dy, base[2] + dz);
                    let w = weight(frac, dx, dy, dz);
                    let v = if self.in_bounds(x, y, z) {
                        let i = self.idx(x as usize, y as usize, z as usize);
                        if zero_in_obstacle && self.obstacle[i] {
                            0.0
                        } else {
                            field[i]
                        }
                    } else {
                        0.0
                    };
                    sum += v * w;
                }
            }
        }
        sum
    }

    pub(crate) fn sample_velocity_grid(&self, g: Vec3) -> Vec3 {
        let (base, frac) = self.trilinear_coords(g);
        let mut sum = Vec3::ZERO;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    let (x, y, z) = (base[0] + dx, base[1] + dy, base[2] + dz);
                    let w = weight(frac, dx, dy, dz);
                    if self.in_bounds(x, y, z) {
                        let i = self.idx(x as usize, y as usize, z as usize);
                        if !self.obstacle[i] {
                            sum = sum + self.velocity[i] * w;
                        }
                    }
                }
            }
        }
        sum
    }

    fn trilinear_coords(&self, g: Vec3) -> ([i32; 3], [f32; 3]) {
        let c = [
            g.x.clamp(0.0, (self.dims[0] - 1) as f32),
            g.y.clamp(0.0, (self.dims[1] - 1) as f32),
            g.z.clamp(0.0, (self.dims[2] - 1) as f32),
        ];
        let base = [
            (c[0].floor() as i32).min(self.dims[0] as i32 - 2).max(0),
            (c[1].floor() as i32).min(self.dims[1] as i32 - 2).max(0),
            (c[2].floor() as i32).min(self.dims[2] as i32 - 2).max(0),
        ];
        let frac = [
            (c[0] - base[0] as f32).clamp(0.0, 1.0),
            (c[1] - base[1] as f32).clamp(0.0, 1.0),
            (c[2] - base[2] as f32).clamp(0.0, 1.0),
        ];
        (base, frac)
    }

    // ---- diagnostics ----------------------------------------------

    pub fn stats(&self) -> FlowStats {
        let cell_vol = self.cell_size.powi(3);
        let mut stats = FlowStats {
            center_of_mass: self.world_size() * 0.5,
            ..FlowStats::default()
        };
        let mut weighted = Vec3::ZERO;
        let mut density_sum = 0.0f32;
        for z in 0..self.dims[2] {
            for y in 0..self.dims[1] {
                for x in 0..self.dims[0] {
                    let i = self.idx(x, y, z);
                    if self.obstacle[i] {
                        continue;
                    }
                    let d = self.density[i];
                    density_sum += d;
                    weighted = weighted + self.cell_center(x, y, z) * d;
                    stats.max_density = stats.max_density.max(d);
                    stats.max_temperature = stats.max_temperature.max(self.temperature[i]);
                    let v = self.velocity[i];
                    stats.max_speed = stats.max_speed.max(v.length());
                    stats.kinetic_energy += 0.5 * v.dot(v) * cell_vol;
                }
            }
        }
        stats.total_density = density_sum * cell_vol;
        if density_sum > 1e-9 {
            stats.center_of_mass = weighted * (1.0 / density_sum);
        }
        stats
    }

    pub fn total_density(&self) -> f32 {
        self.stats().total_density
    }
}

fn weight(frac: [f32; 3], dx: i32, dy: i32, dz: i32) -> f32 {
    let wx = if dx == 0 { 1.0 - frac[0] } else { frac[0] };
    let wy = if dy == 0 { 1.0 - frac[1] } else { frac[1] };
    let wz = if dz == 0 { 1.0 - frac[2] } else { frac[2] };
    wx * wy * wz
}

/// Flat index of (x, y, z); x fastest, then y, then z.
pub(crate) fn index(dims: [usize; 3], x: usize, y: usize, z: usize) -> usize {
    (z * dims[1] + y) * dims[0] + x
}

/// Velocity at a possibly out-of-bounds cell: zero outside the
/// domain and inside obstacles (the closed-wall / solid rule
/// every stencil in this crate shares).
pub(crate) fn velocity_or_zero(
    velocity: &[Vec3],
    obstacle: &[bool],
    dims: [usize; 3],
    x: i32,
    y: i32,
    z: i32,
) -> Vec3 {
    if x >= 0
        && y >= 0
        && z >= 0
        && (x as usize) < dims[0]
        && (y as usize) < dims[1]
        && (z as usize) < dims[2]
    {
        let i = index(dims, x as usize, y as usize, z as usize);
        if obstacle[i] {
            Vec3::ZERO
        } else {
            velocity[i]
        }
    } else {
        Vec3::ZERO
    }
}
