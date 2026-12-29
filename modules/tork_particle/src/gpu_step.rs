//! CPU reference for the GPU particle step, operating on the
//! packed SoA buffers (`descriptor`) exactly as
//! `gpu/shaders/particle_integrate.glsl` does.
//!
//! This is the parity contract: same buffer layout, same order
//! of operations as `ParticleSystem::update` (age/death check,
//! gravity + wind + curl + attractor + bend sway acceleration,
//! linear drag factor `(1 - drag*dt)` clamped, integrate,
//! lifetime curves, then continuous analytic collision in list
//! order), so a particle spawned on either side follows the
//! same trajectory to float precision. The lavapipe self-test
//! dispatches the shader on the fixture in
//! `tests/gpu_parity.rs` and asserts these numbers back.
//!
//! Pool semantics differ from the CPU system in one stated way:
//! the GPU buffer is a fixed pool. Dead slots (age >= lifetime,
//! lifetime <= 0, or kill-collision) stay in place marked dead
//! (alpha 0) and, when `respawn` is on, are reborn from the
//! emitter on the next step instead of being swap-removed;
//! there is no rate accumulator — pool size is the emission
//! budget. Respawn randomness is a stateless hash of
//! (seed, index, frame), mirroring the CPU spawn distribution
//! (cone blend, speed/lifetime jitter) but not its RNG sequence.

use crate::collision::{Collider, CollisionOutcome};
use crate::noise::curl_flow;
use crate::particle::{Curve, Emitter, Forces};

/// The three SoA buffers as vec4 records, in binding order.
#[derive(Clone, Debug, Default)]
pub struct PackedParticles {
    /// position xyz, size
    pub position_size: Vec<[f32; 4]>,
    /// velocity xyz, age
    pub velocity_age: Vec<[f32; 4]>,
    /// lifetime, alpha, seed, pad
    pub meta: Vec<[f32; 4]>,
}

impl PackedParticles {
    pub fn new(capacity: usize) -> Self {
        Self {
            position_size: vec![[0.0; 4]; capacity],
            velocity_age: vec![[0.0; 4]; capacity],
            meta: vec![[0.0; 4]; capacity],
        }
    }

    pub fn capacity(&self) -> usize {
        self.position_size
            .len()
            .min(self.velocity_age.len())
            .min(self.meta.len())
    }

    pub fn is_alive(&self, i: usize) -> bool {
        self.meta[i][0] > 0.0 && self.velocity_age[i][3] < self.meta[i][0]
    }

    pub fn alive_count(&self) -> usize {
        (0..self.capacity()).filter(|&i| self.is_alive(i)).count()
    }
}

/// Foliage bend field as the shader samples it: vec4 cells
/// (displacement xz, velocity xz), centre-sampled nearest cell.
#[derive(Clone, Copy, Debug)]
pub struct BendGrid<'a> {
    pub cells: &'a [[f32; 4]],
    pub width: usize,
    pub height: usize,
    pub origin: [f32; 2],
    pub cell_size: f32,
}

impl BendGrid<'_> {
    pub fn sample(&self, world_xz: [f32; 2]) -> [f32; 2] {
        if self.width == 0 || self.height == 0 || self.cells.is_empty() {
            return [0.0; 2];
        }
        let cell = self.cell_size.max(1e-4);
        let gx = ((world_xz[0] - self.origin[0]) / cell - 0.5).floor() as i32;
        let gz = ((world_xz[1] - self.origin[1]) / cell - 0.5).floor() as i32;
        if gx < 0 || gz < 0 || gx >= self.width as i32 || gz >= self.height as i32 {
            return [0.0; 2];
        }
        let index = gz as usize * self.width + gx as usize;
        match self.cells.get(index) {
            Some(c) => [c[0], c[1]],
            None => [0.0; 2],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StepParams {
    pub emitter: Emitter,
    pub forces: Forces,
    pub size_curve: Curve,
    pub alpha_curve: Curve,
    pub dt: f32,
    pub time: f32,
    pub seed: u64,
    pub collision_radius_scale: f32,
    pub respawn: bool,
    /// Bend sway acceleration scale (0 = bend field ignored).
    pub sway: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepStats {
    pub alive: usize,
    pub respawned: usize,
    pub died: usize,
    pub killed: usize,
    pub collisions: usize,
}

/// Stateless respawn hash, identical in GLSL: 32-bit integer
/// mix of (seed, index, frame, salt) -> [0, 1).
pub fn respawn_hash(seed: u32, index: u32, frame: u32, salt: u32) -> f32 {
    let mut h = seed
        ^ index.wrapping_mul(0x9E37_79B1)
        ^ frame.wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn respawn(packed: &mut PackedParticles, i: usize, params: &StepParams) {
    let e = params.emitter;
    let seed32 = (params.seed as u32) ^ ((params.seed >> 32) as u32);
    let frame = (params.time.max(0.0) * 60.0) as u32;
    let r = |salt: u32| respawn_hash(seed32, i as u32, frame, salt);
    let (r1, r2, r3, r4, r5, r6) = (r(0), r(1), r(2), r(3), r(4), r(5));
    // Same spawn distribution as ParticleSystem::spawn_one.
    let rand_dir = [r1 * 2.0 - 1.0, r2 * 2.0 - 1.0, r3 * 2.0 - 1.0];
    let mut dir = [
        e.direction[0] + rand_dir[0] * e.spread,
        e.direction[1] + rand_dir[1] * e.spread,
        e.direction[2] + rand_dir[2] * e.spread,
    ];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
        .sqrt()
        .max(1e-6);
    for d in &mut dir {
        *d /= len;
    }
    let speed = e.speed * (0.7 + 0.6 * r4);
    let lifetime = (e.lifetime * (1.0 + (r5 * 2.0 - 1.0) * e.lifetime_jitter)).max(0.01);
    packed.position_size[i] = [
        e.pos[0],
        e.pos[1],
        e.pos[2],
        e.start_size * params.size_curve.eval(0.0),
    ];
    packed.velocity_age[i] = [dir[0] * speed, dir[1] * speed, dir[2] * speed, 0.0];
    packed.meta[i] = [lifetime, params.alpha_curve.eval(0.0), r6, 0.0];
}

fn mark_dead(packed: &mut PackedParticles, i: usize) {
    // Age pinned at lifetime, alpha zeroed: renderers skip it,
    // the next respawn step rebirths it. Position/velocity are
    // left as the death state for debugging readback.
    packed.velocity_age[i][3] = packed.meta[i][0].max(0.0);
    packed.meta[i][1] = 0.0;
}

/// Advance the packed pool one step. `bend` is sampled only
/// when `params.sway != 0`. Colliders resolve in list order,
/// continuous over the step segment, exactly as the CPU system.
pub fn step_packed(
    packed: &mut PackedParticles,
    colliders: &[Collider],
    bend: Option<BendGrid<'_>>,
    params: &StepParams,
) -> StepStats {
    let dt = params.dt.max(0.0);
    let f = params.forces;
    let drag_factor = (1.0 - f.drag * dt).clamp(0.0, 1.0);
    let mut stats = StepStats::default();
    for i in 0..packed.capacity() {
        let lifetime = packed.meta[i][0];
        let age = packed.velocity_age[i][3] + dt;
        if lifetime <= 0.0 || age >= lifetime {
            if params.respawn {
                respawn(packed, i, params);
                stats.respawned += 1;
                stats.alive += 1;
            } else {
                if lifetime > 0.0 && packed.velocity_age[i][3] < lifetime {
                    stats.died += 1;
                }
                mark_dead(packed, i);
            }
            continue;
        }
        packed.velocity_age[i][3] = age;
        let pos = [
            packed.position_size[i][0],
            packed.position_size[i][1],
            packed.position_size[i][2],
        ];
        let mut accel = [
            f.gravity[0] + f.wind[0],
            f.gravity[1] + f.wind[1],
            f.gravity[2] + f.wind[2],
        ];
        if f.curl_strength != 0.0 {
            let c = curl_flow(pos, f.curl_scale, params.seed);
            accel[0] += c[0] * f.curl_strength;
            accel[1] += c[1] * f.curl_strength;
            accel[2] += c[2] * f.curl_strength;
        }
        if let Some((target, strength)) = f.attractor {
            let d = [target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]];
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.1);
            let s = strength / (dist * dist);
            accel[0] += d[0] / dist * s;
            accel[1] += d[1] / dist * s;
            accel[2] += d[2] / dist * s;
        }
        if params.sway != 0.0 {
            if let Some(grid) = bend {
                let sway = grid.sample([pos[0], pos[2]]);
                accel[0] += sway[0] * params.sway;
                accel[2] += sway[1] * params.sway;
            }
        }
        let mut vel = [
            (packed.velocity_age[i][0] + accel[0] * dt) * drag_factor,
            (packed.velocity_age[i][1] + accel[1] * dt) * drag_factor,
            (packed.velocity_age[i][2] + accel[2] * dt) * drag_factor,
        ];
        let mut new_pos = [
            pos[0] + vel[0] * dt,
            pos[1] + vel[1] * dt,
            pos[2] + vel[2] * dt,
        ];
        let t = age / lifetime;
        let size = params.emitter.start_size * params.size_curve.eval(t);
        packed.position_size[i] = [new_pos[0], new_pos[1], new_pos[2], size];
        packed.meta[i][1] = params.alpha_curve.eval(t);
        let mut killed = false;
        if !colliders.is_empty() {
            let radius = size * params.collision_radius_scale;
            for collider in colliders {
                match collider.resolve(pos, &mut new_pos, &mut vel, radius) {
                    CollisionOutcome::Hit => stats.collisions += 1,
                    CollisionOutcome::Killed => {
                        stats.collisions += 1;
                        killed = true;
                        break;
                    }
                    CollisionOutcome::None => {}
                }
            }
            packed.position_size[i][0] = new_pos[0];
            packed.position_size[i][1] = new_pos[1];
            packed.position_size[i][2] = new_pos[2];
        }
        packed.velocity_age[i][0] = vel[0];
        packed.velocity_age[i][1] = vel[1];
        packed.velocity_age[i][2] = vel[2];
        if killed {
            stats.killed += 1;
            mark_dead(packed, i);
        } else {
            stats.alive += 1;
        }
    }
    stats
}
