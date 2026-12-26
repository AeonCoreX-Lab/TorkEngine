//! Particle emitter with a deterministic jitter source.

use crate::vec3::Vec3;

/// Small xorshift64* generator: deterministic across platforms and
/// runs for a given seed (no OS entropy), which the determinism
/// tests rely on.
#[derive(Clone, Copy, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [-1, 1).
    pub fn next_signed(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32 / (1u64 << 23) as f32) - 1.0
    }
}

/// Emits particles from a disc (in the plane perpendicular to the
/// emission velocity, or XZ when velocity is ~zero) at a fixed rate.
#[derive(Clone, Debug)]
pub struct Emitter {
    pub position: Vec3,
    pub velocity: Vec3,
    /// Disc radius in metres (0 = point source).
    pub radius: f32,
    /// Particles per second.
    pub rate: f32,
    pub enabled: bool,
    accumulator: f32,
    rng: Rng,
}

impl Emitter {
    pub fn new(position: Vec3, velocity: Vec3, radius: f32, rate: f32, seed: u64) -> Self {
        Self {
            position,
            velocity,
            radius: radius.max(0.0),
            rate: rate.max(0.0),
            enabled: true,
            accumulator: 0.0,
            rng: Rng::new(seed),
        }
    }

    /// How many particles are due for this step; fractional remainder
    /// is carried over so the long-run rate is exact.
    pub fn due(&mut self, dt: f32) -> usize {
        if !self.enabled || dt <= 0.0 {
            return 0;
        }
        self.accumulator += self.rate * dt;
        let n = self.accumulator.floor();
        self.accumulator -= n;
        n as usize
    }

    /// Next spawn (position, velocity), jittered inside the disc.
    pub fn spawn(&mut self) -> (Vec3, Vec3) {
        // Basis perpendicular to emission direction (fallback: up).
        let dir = if self.velocity.length_sq() > 1e-8 {
            self.velocity * (1.0 / self.velocity.length())
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let helper = if dir.y.abs() < 0.9 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };
        let u = dir.cross(helper);
        let u = u * (1.0 / u.length().max(1e-9));
        let v = dir.cross(u);
        // Rejection-free disc sample: radius sqrt for uniform area.
        let a = self.rng.next_signed() * std::f32::consts::PI;
        let r = self.radius * (0.5 * (self.rng.next_signed() + 1.0)).sqrt();
        let offset = u * (r * a.cos()) + v * (r * a.sin());
        (self.position + offset, self.velocity)
    }
}
