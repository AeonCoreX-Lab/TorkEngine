//! Particle system CPU reference: structure-of-arrays storage,
//! emitter with rate/burst, forces (gravity, drag, wind, curl
//! noise, point attractor), lifetime size/alpha curves.
//! Deterministic for a given seed — this is the reference the
//! queued compute-shader port must match.

use crate::noise::curl_flow;

#[derive(Clone, Copy, Debug)]
pub struct Curve {
    /// (t, value) keys, t in [0,1] over normalised lifetime.
    pub keys: [(f32, f32); 4],
}

impl Curve {
    pub fn constant(v: f32) -> Self {
        Self { keys: [(0.0, v), (0.33, v), (0.66, v), (1.0, v)] }
    }
    pub fn fade_in_out() -> Self {
        Self { keys: [(0.0, 0.0), (0.2, 1.0), (0.7, 1.0), (1.0, 0.0)] }
    }
    pub fn eval(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        for w in self.keys.windows(2) {
            let (t0, v0) = w[0];
            let (t1, v1) = w[1];
            if t <= t1 {
                if t1 - t0 < 1e-6 {
                    return v1;
                }
                let f = (t - t0) / (t1 - t0);
                return v0 + (v1 - v0) * f;
            }
        }
        self.keys[3].1
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Emitter {
    pub pos: [f32; 3],
    /// Base velocity direction (normalised by caller).
    pub direction: [f32; 3],
    pub speed: f32,
    /// Cone spread in [0,1]: 0 = pencil, 1 = sphere.
    pub spread: f32,
    pub rate_per_second: f32,
    pub lifetime: f32,
    pub lifetime_jitter: f32,
    pub start_size: f32,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            direction: [0.0, 1.0, 0.0],
            speed: 3.0,
            spread: 0.3,
            rate_per_second: 50.0,
            lifetime: 2.0,
            lifetime_jitter: 0.5,
            start_size: 0.2,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Forces {
    pub gravity: [f32; 3],
    pub drag: f32,
    pub wind: [f32; 3],
    /// Curl-noise strength (0 = off) and spatial scale.
    pub curl_strength: f32,
    pub curl_scale: f32,
    /// Optional point attractor (position, strength; negative repels).
    pub attractor: Option<([f32; 3], f32)>,
}

impl Default for Forces {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.8, 0.0],
            drag: 0.1,
            wind: [0.0; 3],
            curl_strength: 0.0,
            curl_scale: 0.5,
            attractor: None,
        }
    }
}

/// SoA particle storage: parallel arrays, swap-remove on death.
pub struct ParticleSystem {
    pub capacity: usize,
    pub pos: Vec<[f32; 3]>,
    pub vel: Vec<[f32; 3]>,
    pub age: Vec<f32>,
    pub lifetime: Vec<f32>,
    pub size: Vec<f32>,
    pub alpha: Vec<f32>,
    pub emitter: Emitter,
    pub forces: Forces,
    pub size_curve: Curve,
    pub alpha_curve: Curve,
    spawn_accumulator: f32,
    rng_state: u64,
    seed: u64,
}

impl ParticleSystem {
    pub fn new(capacity: usize, emitter: Emitter, forces: Forces, seed: u64) -> Self {
        Self {
            capacity,
            pos: Vec::with_capacity(capacity),
            vel: Vec::with_capacity(capacity),
            age: Vec::with_capacity(capacity),
            lifetime: Vec::with_capacity(capacity),
            size: Vec::with_capacity(capacity),
            alpha: Vec::with_capacity(capacity),
            emitter,
            forces,
            size_curve: Curve::constant(1.0),
            alpha_curve: Curve::fade_in_out(),
            spawn_accumulator: 0.0,
            rng_state: seed | 1,
            seed,
        }
    }

    pub fn alive(&self) -> usize {
        self.pos.len()
    }

    fn rand(&mut self) -> f32 {
        // xorshift64* — deterministic, no external RNG crate.
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }

    pub fn spawn_one(&mut self) -> bool {
        if self.pos.len() >= self.capacity {
            return false;
        }
        let e = self.emitter;
        let (r1, r2, r3, r4) = (self.rand(), self.rand(), self.rand(), self.rand());
        // Random direction blended with emitter direction by spread.
        let rand_dir = [r1 * 2.0 - 1.0, r2 * 2.0 - 1.0, r3 * 2.0 - 1.0];
        let mut dir = [
            e.direction[0] + rand_dir[0] * e.spread,
            e.direction[1] + rand_dir[1] * e.spread,
            e.direction[2] + rand_dir[2] * e.spread,
        ];
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt().max(1e-6);
        for d in &mut dir {
            *d /= len;
        }
        let speed = e.speed * (0.7 + 0.6 * r4);
        self.pos.push(e.pos);
        self.vel.push([dir[0] * speed, dir[1] * speed, dir[2] * speed]);
        self.age.push(0.0);
        let life = e.lifetime * (1.0 + (self.rand() * 2.0 - 1.0) * e.lifetime_jitter);
        self.lifetime.push(life.max(0.01));
        self.size.push(e.start_size);
        self.alpha.push(0.0);
        true
    }

    pub fn burst(&mut self, count: usize) -> usize {
        let mut spawned = 0;
        for _ in 0..count {
            if self.spawn_one() {
                spawned += 1;
            } else {
                break;
            }
        }
        spawned
    }

    fn kill(&mut self, i: usize) {
        self.pos.swap_remove(i);
        self.vel.swap_remove(i);
        self.age.swap_remove(i);
        self.lifetime.swap_remove(i);
        self.size.swap_remove(i);
        self.alpha.swap_remove(i);
    }

    pub fn update(&mut self, dt: f32) {
        let dt = dt.max(0.0);
        // Continuous emission.
        self.spawn_accumulator += self.emitter.rate_per_second * dt;
        while self.spawn_accumulator >= 1.0 {
            self.spawn_accumulator -= 1.0;
            if !self.spawn_one() {
                self.spawn_accumulator = 0.0;
                break;
            }
        }
        let f = self.forces;
        let drag_factor = (1.0 - f.drag * dt).clamp(0.0, 1.0);
        let mut i = 0;
        while i < self.pos.len() {
            self.age[i] += dt;
            if self.age[i] >= self.lifetime[i] {
                self.kill(i);
                continue; // swapped-in particle still needs update
            }
            let mut accel = [
                f.gravity[0] + f.wind[0],
                f.gravity[1] + f.wind[1],
                f.gravity[2] + f.wind[2],
            ];
            if f.curl_strength != 0.0 {
                let c = curl_flow(self.pos[i], f.curl_scale, self.seed);
                accel[0] += c[0] * f.curl_strength;
                accel[1] += c[1] * f.curl_strength;
                accel[2] += c[2] * f.curl_strength;
            }
            if let Some((target, strength)) = f.attractor {
                let d = [
                    target[0] - self.pos[i][0],
                    target[1] - self.pos[i][1],
                    target[2] - self.pos[i][2],
                ];
                let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.1);
                let s = strength / (dist * dist);
                accel[0] += d[0] / dist * s;
                accel[1] += d[1] / dist * s;
                accel[2] += d[2] / dist * s;
            }
            for k in 0..3 {
                self.vel[i][k] = (self.vel[i][k] + accel[k] * dt) * drag_factor;
                self.pos[i][k] += self.vel[i][k] * dt;
            }
            let t = self.age[i] / self.lifetime[i];
            self.size[i] = self.emitter.start_size * self.size_curve.eval(t);
            self.alpha[i] = self.alpha_curve.eval(t);
            i += 1;
        }
    }
}
