//! Position Based Fluids solver (own implementation).
//!
//! Method (Macklin & Mueller, "Position Based Fluids", SIGGRAPH
//! 2013), implemented from the published equations, not from any
//! existing codebase: predict positions under gravity, then iterate
//! a density constraint `C_i = rho_i / rho0 - 1` with Lagrange
//! multipliers, an artificial-pressure term (`s_corr`) against
//! tensile instability / particle clumping, and finally derive
//! velocities from the position change. XSPH viscosity and optional
//! vorticity confinement are applied to the velocities.
//!
//! Everything is CPU `f32`, single-threaded and deterministic for a
//! fixed step sequence: neighbour order is fixed by
//! [`crate::hash::SpatialHash`], and no hash-map iteration order or
//! wall-clock input reaches the math.

use crate::emitter::Emitter;
use crate::hash::SpatialHash;
use crate::kernel::Kernel;
use crate::vec3::Vec3;

#[derive(Clone, Debug)]
pub struct FluidSettings {
    /// Rest particle spacing (m). Kernel radius defaults to 2x this.
    pub spacing: f32,
    /// Kernel support radius `h` (m); 0 = use `2 * spacing`.
    pub kernel_radius: f32,
    /// Particle mass (kg). Rest density is derived from the lattice
    /// sum, so only the mass/spacing ratio matters for behaviour.
    pub mass: f32,
    pub gravity: Vec3,
    /// Density-constraint iterations per substep.
    pub iterations: u32,
    /// Substeps per `step()` call (batched stepping: one call
    /// advances the full frame dt in `substeps` equal slices, which
    /// is far more stable than raising the iteration count).
    pub substeps: u32,
    /// Constraint relaxation epsilon (regularises the lambda solve).
    /// Dimensionless: added to the gradient denominator as
    /// `epsilon / spacing^2`, matching the denominator's scaling.
    pub epsilon: f32,
    /// Artificial pressure strength `k` (tensile instability fix).
    pub s_corr_k: f32,
    /// Artificial pressure exponent `n`.
    pub s_corr_n: i32,
    /// XSPH viscosity coefficient (0 = inviscid).
    pub viscosity: f32,
    /// Vorticity confinement strength (0 = off).
    pub vorticity: f32,
    /// Hard cap on particle count (emitters stop at the cap).
    pub max_particles: usize,
}

impl Default for FluidSettings {
    fn default() -> Self {
        Self {
            spacing: 0.05,
            kernel_radius: 0.0,
            mass: 0.125,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            iterations: 2,
            substeps: 4,
            epsilon: 1.5,
            s_corr_k: 0.001,
            s_corr_n: 4,
            viscosity: 0.05,
            vorticity: 0.0,
            max_particles: 100_000,
        }
    }
}

/// Axis-aligned boundary box. Particles are clamped inside it
/// (inset by half the spacing, the particle radius) every iteration,
/// so containment is exact, not a penalty force.
#[derive(Clone, Copy, Debug)]
pub struct BoundaryBox {
    pub min: Vec3,
    pub max: Vec3,
}

impl BoundaryBox {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        assert!(min.x < max.x && min.y < max.y && min.z < max.z);
        Self { min, max }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FluidStats {
    pub particles: usize,
    pub avg_neighbours: f32,
    /// Mean |rho/rho0 - 1| over particles with >= 1 neighbour,
    /// from the last substep's final iteration.
    pub mean_density_error: f32,
    pub max_density_error: f32,
    pub kinetic_energy: f32,
    pub max_speed: f32,
}

pub struct Fluid {
    settings: FluidSettings,
    kernel: Kernel,
    rest_density: f32,
    boundary: Option<BoundaryBox>,
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
    predicted: Vec<Vec3>,
    lambdas: Vec<f32>,
    densities: Vec<f32>,
    deltas: Vec<Vec3>,
    hash: SpatialHash,
    scratch_offsets: Vec<u32>,
    scratch_neighbours: Vec<u32>,
    scratch_velocities: Vec<Vec3>,
    /// Per-neighbour-pair kernel gradient/weight cached within one
    /// iteration (lambda pass fills, delta pass reuses).
    scratch_grads: Vec<Vec3>,
    scratch_weights: Vec<f32>,
    emitters: Vec<Emitter>,
    stats: FluidStats,
    /// Kernel weight at the s_corr reference distance (0.2 h).
    w_dq: f32,
}

impl Fluid {
    pub fn new(settings: FluidSettings) -> Self {
        assert!(settings.spacing > 0.0 && settings.mass > 0.0);
        let h = if settings.kernel_radius > 0.0 {
            settings.kernel_radius
        } else {
            2.0 * settings.spacing
        };
        let kernel = Kernel::new(h);
        let rest_density = kernel.lattice_rest_density(settings.spacing, settings.mass);
        Self {
            w_dq: kernel.weight(0.2 * h),
            settings,
            kernel,
            rest_density,
            boundary: None,
            positions: Vec::new(),
            velocities: Vec::new(),
            predicted: Vec::new(),
            lambdas: Vec::new(),
            densities: Vec::new(),
            deltas: Vec::new(),
            hash: SpatialHash::new(h),
            scratch_offsets: Vec::new(),
            scratch_neighbours: Vec::new(),
            scratch_velocities: Vec::new(),
            scratch_grads: Vec::new(),
            scratch_weights: Vec::new(),
            emitters: Vec::new(),
            stats: FluidStats::default(),
        }
    }

    pub fn settings(&self) -> &FluidSettings {
        &self.settings
    }
    pub fn rest_density(&self) -> f32 {
        self.rest_density
    }
    pub fn particle_count(&self) -> usize {
        self.positions.len()
    }
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }
    pub fn velocities(&self) -> &[Vec3] {
        &self.velocities
    }
    pub fn stats(&self) -> FluidStats {
        self.stats
    }
    pub fn set_boundary(&mut self, boundary: Option<BoundaryBox>) {
        self.boundary = boundary;
    }
    pub fn add_emitter(&mut self, emitter: Emitter) {
        self.emitters.push(emitter);
    }
    pub fn emitters_mut(&mut self) -> &mut [Emitter] {
        &mut self.emitters
    }

    /// Add one particle; returns false if the cap is reached.
    pub fn add_particle(&mut self, position: Vec3, velocity: Vec3) -> bool {
        if self.positions.len() >= self.settings.max_particles {
            return false;
        }
        self.positions.push(position);
        self.velocities.push(velocity);
        self.predicted.push(position);
        self.lambdas.push(0.0);
        self.densities.push(self.rest_density);
        self.deltas.push(Vec3::ZERO);
        true
    }

    /// Fill an axis-aligned block with a resting lattice at the
    /// configured spacing. Returns particles added.
    pub fn add_block(&mut self, min: Vec3, max: Vec3) -> usize {
        let s = self.settings.spacing;
        let mut added = 0;
        let mut p = min;
        while p.y <= max.y + 1e-6 {
            p.x = min.x;
            while p.x <= max.x + 1e-6 {
                p.z = min.z;
                while p.z <= max.z + 1e-6 {
                    if self.add_particle(p, Vec3::ZERO) {
                        added += 1;
                    }
                    p.z += s;
                }
                p.x += s;
            }
            p.y += s;
        }
        added
    }

    /// Advance one frame step of `dt` seconds, split into the
    /// configured number of substeps (batched stepping).
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        let sub = self.settings.substeps.max(1);
        let h = dt / sub as f32;
        for _ in 0..sub {
            self.emit(h);
            self.substep(h);
        }
    }

    /// Advance `frames` frame steps of `dt` each (batch API for
    /// tools/tests that run many steps without per-frame work).
    pub fn step_batch(&mut self, frames: u32, dt: f32) {
        for _ in 0..frames {
            self.step(dt);
        }
    }

    fn emit(&mut self, dt: f32) {
        // Collect first: emitters borrow while particles are added.
        let mut spawns: Vec<(Vec3, Vec3)> = Vec::new();
        for e in &mut self.emitters {
            for _ in 0..e.due(dt) {
                spawns.push(e.spawn());
            }
        }
        for (p, v) in spawns {
            if !self.add_particle(p, v) {
                break;
            }
        }
    }

    fn clamp_boundary(&self, p: Vec3) -> Vec3 {
        match self.boundary {
            None => p,
            Some(b) => {
                let r = 0.5 * self.settings.spacing;
                p.clamp(
                    b.min + Vec3::new(r, r, r),
                    b.max - Vec3::new(r, r, r),
                )
            }
        }
    }

    fn substep(&mut self, dt: f32) {
        let n = self.positions.len();
        if n == 0 {
            self.stats = FluidStats::default();
            return;
        }
        let g = self.settings.gravity;
        for i in 0..n {
            self.velocities[i] += g * dt;
            self.predicted[i] =
                self.clamp_boundary(self.positions[i] + self.velocities[i] * dt);
        }

        self.hash.rebuild(&self.predicted);
        // Take scratch buffers out so the borrow checker lets us
        // mutate particle state while reading neighbour lists.
        let mut offsets = std::mem::take(&mut self.scratch_offsets);
        let mut neighbours = std::mem::take(&mut self.scratch_neighbours);
        self.hash
            .build_lists_into(&self.predicted, self.kernel.h, &mut offsets, &mut neighbours);
        let inv_rho0 = 1.0 / self.rest_density;
        let mass = self.settings.mass;

        let mut grads = std::mem::take(&mut self.scratch_grads);
        let mut weights = std::mem::take(&mut self.scratch_weights);
        grads.clear();
        grads.resize(neighbours.len(), Vec3::ZERO);
        weights.clear();
        weights.resize(neighbours.len(), 0.0);
        for _ in 0..self.settings.iterations.max(1) {
            // Lambda solve (caches per-pair gradient/weight).
            for i in 0..n {
                let pi = self.predicted[i];
                let mut rho = mass * self.kernel.weight(0.0);
                let mut grad_sum = Vec3::ZERO;
                let mut grad_sq_sum = 0.0f32;
                for idx in offsets[i] as usize..offsets[i + 1] as usize {
                    let j = neighbours[idx];
                    let d = pi - self.predicted[j as usize];
                    let w = self.kernel.weight_r2(d.length_sq());
                    weights[idx] = w;
                    rho += mass * w;
                    let g = self.kernel.grad(d);
                    grads[idx] = g;
                    let grad = g * (mass * inv_rho0);
                    grad_sum += grad;
                    grad_sq_sum += grad.length_sq();
                }
                self.densities[i] = rho;
                let c = rho * inv_rho0 - 1.0;
                let denom = grad_sq_sum + grad_sum.length_sq()
                    + self.settings.epsilon / (self.settings.spacing * self.settings.spacing);
                self.lambdas[i] = if denom > 0.0 { -c / denom } else { 0.0 };
            }
            // Position corrections (Jacobi: read old, write deltas).
            for i in 0..n {
                let mut delta = Vec3::ZERO;
                for idx in offsets[i] as usize..offsets[i + 1] as usize {
                    let j = neighbours[idx];
                    let s_corr = if self.w_dq > 0.0 {
                        -self.settings.s_corr_k
                            * (weights[idx] / self.w_dq).powi(self.settings.s_corr_n)
                    } else {
                        0.0
                    };
                    let lambda_sum = self.lambdas[i] + self.lambdas[j as usize] + s_corr;
                    delta += grads[idx] * lambda_sum;
                }
                self.deltas[i] = delta * (mass * inv_rho0);
            }
            for i in 0..n {
                self.predicted[i] = self.clamp_boundary(self.predicted[i] + self.deltas[i]);
            }
        }

        // Velocity update from the actual position change.
        let inv_dt = 1.0 / dt;
        for i in 0..n {
            self.velocities[i] = (self.predicted[i] - self.positions[i]) * inv_dt;
            self.positions[i] = self.predicted[i];
        }

        self.apply_viscosity(&offsets, &neighbours);
        if self.settings.vorticity > 0.0 {
            self.apply_vorticity(&offsets, &neighbours, dt);
        }
        self.update_stats(&offsets, inv_rho0);
        self.scratch_offsets = offsets;
        self.scratch_neighbours = neighbours;
        self.scratch_grads = grads;
        self.scratch_weights = weights;
    }

    /// XSPH viscosity: blend each velocity toward the kernel-weighted
    /// neighbour average. `viscosity` is the blend coefficient.
    fn apply_viscosity(&mut self, offsets: &[u32], neighbours: &[u32]) {
        let c = self.settings.viscosity;
        if c <= 0.0 {
            return;
        }
        let mut old = std::mem::take(&mut self.scratch_velocities);
        old.clear();
        old.extend_from_slice(&self.velocities);
        for i in 0..old.len() {
            let mut dv = Vec3::ZERO;
            for &j in &neighbours[offsets[i] as usize..offsets[i + 1] as usize] {
                let d = self.positions[i] - self.positions[j as usize];
                let w = self.kernel.weight_r2(d.length_sq());
                dv += (old[j as usize] - old[i]) * w;
            }
            self.velocities[i] = old[i] + dv * (c * self.settings.mass / self.rest_density);
        }
        self.scratch_velocities = old;
    }

    /// Vorticity confinement (Fedkiw et al. 2001, as used by PBF):
    /// re-injects rotational detail the solver dissipates.
    fn apply_vorticity(&mut self, offsets: &[u32], neighbours: &[u32], dt: f32) {
        let n = self.positions.len();
        let inv_rho0 = self.settings.mass / self.rest_density;
        let mut omega = vec![Vec3::ZERO; n];
        for i in 0..n {
            let mut w = Vec3::ZERO;
            for &j in &neighbours[offsets[i] as usize..offsets[i + 1] as usize] {
                let d = self.positions[i] - self.positions[j as usize];
                let dv = self.velocities[j as usize] - self.velocities[i];
                w += dv.cross(self.kernel.grad(d));
            }
            omega[i] = w * inv_rho0;
        }
        let eps = self.settings.vorticity;
        for i in 0..n {
            let mut eta = Vec3::ZERO;
            for &j in &neighbours[offsets[i] as usize..offsets[i + 1] as usize] {
                let d = self.positions[i] - self.positions[j as usize];
                eta += self.kernel.grad(d) * (omega[j as usize].length() * inv_rho0);
            }
            let len = eta.length();
            if len > 1e-9 {
                let force = (eta * (1.0 / len)).cross(omega[i]) * eps;
                self.velocities[i] += force * dt;
            }
        }
    }

    fn update_stats(&mut self, offsets: &[u32], inv_rho0: f32) {
        let n = self.positions.len();
        let mut err_sum = 0.0f32;
        let mut err_max = 0.0f32;
        let mut counted = 0usize;
        let mut ke = 0.0f32;
        let mut max_speed = 0.0f32;
        for i in 0..n {
            if offsets[i + 1] > offsets[i] {
                let e = (self.densities[i] * inv_rho0 - 1.0).abs();
                err_sum += e;
                err_max = err_max.max(e);
                counted += 1;
            }
            let v2 = self.velocities[i].length_sq();
            ke += 0.5 * self.settings.mass * v2;
            max_speed = max_speed.max(v2.sqrt());
        }
        self.stats = FluidStats {
            particles: n,
            avg_neighbours: if n > 0 {
                (offsets[n] as f32) / n as f32
            } else {
                0.0
            },
            mean_density_error: if counted > 0 {
                err_sum / counted as f32
            } else {
                0.0
            },
            max_density_error: err_max,
            kinetic_energy: ke,
            max_speed,
        };
    }
}
