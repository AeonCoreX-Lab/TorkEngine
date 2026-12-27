//! Deterministic step orchestration. Order per step:
//! emitters -> buoyancy -> vorticity confinement -> advect velocity
//! -> pressure projection -> advect density/temperature ->
//! dissipation/damping -> boundaries/clamps. No randomness, no
//! wall clock: the same initial state and step sequence reproduce
//! bit-for-bit, at any thread count (every kernel is
//! slab-parallel over independent output cells; see `parallel`).

use crate::advect::{advect_scalars, advect_velocity};
use crate::forces::{apply_buoyancy, apply_vorticity_confinement};
use crate::grid::FlowGrid;
use crate::math::Vec3;
use crate::parallel::{run_slabs, run_slabs3};
use crate::pressure::project;

impl FlowGrid {
    /// Advance the simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.ensure_scratch();
        self.apply_emitters(dt);
        apply_buoyancy(self, dt);
        apply_vorticity_confinement(self, dt);
        advect_velocity(self, dt);
        self.enforce_boundaries();
        project(self);
        advect_scalars(self, dt);
        self.apply_dissipation(dt);
        self.enforce_boundaries();
    }

    /// Advance `frames` steps of `dt` in one call.
    pub fn step_batch(&mut self, frames: usize, dt: f32) {
        for _ in 0..frames {
            self.step(dt);
        }
    }

    fn apply_emitters(&mut self, dt: f32) {
        // Clone the (small) emitter list so cells can be mutated
        // while iterating; emitter count is tiny next to cell count.
        // Emitters apply in list order (a later emitter's injection
        // velocity overrides an earlier one's in overlap); within
        // one emitter every cell is independent, hence slab-parallel.
        let emitters = self.emitters.clone();
        let dims = self.dims;
        let slab = dims[0] * dims[1];
        let cell_size = self.cell_size;
        let threads = self.effective_threads();
        for emitter in &emitters {
            if !emitter.enabled {
                continue;
            }
            let FlowGrid {
                density,
                temperature,
                velocity,
                obstacle,
                ..
            } = self;
            run_slabs3(
                density,
                temperature,
                velocity,
                dims[2],
                threads,
                |z0, density_chunk, temperature_chunk, velocity_chunk| {
                    let base = z0 * slab;
                    let mut j = 0;
                    for z in z0..z0 + density_chunk.len() / slab {
                        for y in 0..dims[1] {
                            for x in 0..dims[0] {
                                if !obstacle[base + j] {
                                    let centre = Vec3::new(
                                        x as f32 + 0.5,
                                        y as f32 + 0.5,
                                        z as f32 + 0.5,
                                    ) * cell_size;
                                    if emitter.contains(centre) {
                                        density_chunk[j] += emitter.density_rate * dt;
                                        temperature_chunk[j] += emitter.heat_rate * dt;
                                        if let Some(injected) = emitter.velocity {
                                            velocity_chunk[j] = injected;
                                        }
                                    }
                                }
                                j += 1;
                            }
                        }
                    }
                },            );
        }
    }

    fn apply_dissipation(&mut self, dt: f32) {
        let s = self.settings;
        let density_keep = (-s.density_dissipation * dt).exp();
        let temperature_keep = (-s.temperature_dissipation * dt).exp();
        let velocity_keep = (-s.velocity_damping * dt).exp();
        let nz = self.dims[2];
        let slab = self.dims[0] * self.dims[1];
        let threads = self.effective_threads();
        let FlowGrid {
            density,
            temperature,
            velocity,
            obstacle,
            ..
        } = self;
        run_slabs3(
            density,
            temperature,
            velocity,
            nz,
            threads,
            |z0, density_chunk, temperature_chunk, velocity_chunk| {
                let base = z0 * slab;
                for (j, ((d, t), v)) in density_chunk
                    .iter_mut()
                    .zip(temperature_chunk.iter_mut())
                    .zip(velocity_chunk.iter_mut())
                    .enumerate()
                {
                    let i = base + j;
                    if obstacle[i] {
                        *d = 0.0;
                        *t = s.ambient_temperature;
                        *v = Vec3::ZERO;
                        continue;
                    }
                    *d = (*d * density_keep).clamp(0.0, 50.0);
                    *t = s.ambient_temperature
                        + (*t - s.ambient_temperature) * temperature_keep;
                    *t = t.clamp(-5.0, 20.0);
                    *v = (*v * velocity_keep).clamp_length(s.max_speed);
                }
            },
        );
    }

    /// Closed domain: no flow through the outer walls (normal
    /// velocity zeroed on boundary cells) and none inside obstacles.
    fn enforce_boundaries(&mut self) {
        let dims = self.dims;
        let slab = dims[0] * dims[1];
        let threads = self.effective_threads();
        let FlowGrid {
            velocity, obstacle, ..
        } = self;
        run_slabs(velocity, dims[2], threads, |z0, chunk| {
            let base = z0 * slab;
            let mut j = 0;
            for z in z0..z0 + chunk.len() / slab {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        if obstacle[base + j] {
                            chunk[j] = Vec3::ZERO;
                        } else {
                            if x == 0 || x == dims[0] - 1 {
                                chunk[j].x = 0.0;
                            }
                            if y == 0 || y == dims[1] - 1 {
                                chunk[j].y = 0.0;
                            }
                            if z == 0 || z == dims[2] - 1 {
                                chunk[j].z = 0.0;
                            }
                        }
                        j += 1;
                    }
                }
            }
        });
    }
}
