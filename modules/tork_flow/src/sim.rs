//! Deterministic step orchestration. Order per step:
//! emitters -> buoyancy -> vorticity confinement -> advect velocity
//! -> pressure projection -> advect density/temperature ->
//! dissipation/damping -> boundaries/clamps. Fixed loop order, no
//! randomness, no wall clock: the same initial state and step
//! sequence reproduce bit-for-bit.

use crate::advect::{advect_scalars, advect_velocity};
use crate::forces::{apply_buoyancy, apply_vorticity_confinement};
use crate::grid::FlowGrid;
use crate::math::Vec3;
use crate::pressure::project;

impl FlowGrid {
    /// Advance the simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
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
        let emitters = self.emitters.clone();
        for emitter in &emitters {
            if !emitter.enabled {
                continue;
            }
            for z in 0..self.dims[2] {
                for y in 0..self.dims[1] {
                    for x in 0..self.dims[0] {
                        if !emitter.contains(self.cell_center(x, y, z)) {
                            continue;
                        }
                        let i = self.idx(x, y, z);
                        if self.obstacle[i] {
                            continue;
                        }
                        self.density[i] += emitter.density_rate * dt;
                        self.temperature[i] += emitter.heat_rate * dt;
                        if let Some(v) = emitter.velocity {
                            self.velocity[i] = v;
                        }
                    }
                }
            }
        }
    }

    fn apply_dissipation(&mut self, dt: f32) {
        let s = self.settings;
        let density_keep = (-s.density_dissipation * dt).exp();
        let temperature_keep = (-s.temperature_dissipation * dt).exp();
        let velocity_keep = (-s.velocity_damping * dt).exp();
        for i in 0..self.density.len() {
            if self.obstacle[i] {
                self.density[i] = 0.0;
                self.temperature[i] = s.ambient_temperature;
                self.velocity[i] = Vec3::ZERO;
                continue;
            }
            self.density[i] = (self.density[i] * density_keep).clamp(0.0, 50.0);
            self.temperature[i] = s.ambient_temperature
                + (self.temperature[i] - s.ambient_temperature) * temperature_keep;
            self.temperature[i] = self.temperature[i].clamp(-5.0, 20.0);
            self.velocity[i] = (self.velocity[i] * velocity_keep).clamp_length(s.max_speed);
        }
    }

    /// Closed domain: no flow through the outer walls (normal
    /// velocity zeroed on boundary cells) and none inside obstacles.
    fn enforce_boundaries(&mut self) {
        let [nx, ny, nz] = self.dims;
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let i = self.idx(x, y, z);
                    if self.obstacle[i] {
                        self.velocity[i] = Vec3::ZERO;
                        continue;
                    }
                    if x == 0 || x == nx - 1 {
                        self.velocity[i].x = 0.0;
                    }
                    if y == 0 || y == ny - 1 {
                        self.velocity[i].y = 0.0;
                    }
                    if z == 0 || z == nz - 1 {
                        self.velocity[i].z = 0.0;
                    }
                }
            }
        }
    }
}
