//! Trauma-based camera shake (the model popularised by Squirrel
//! Eiserloh's GDC talk): impacts add *trauma* in `[0, 1]`, trauma
//! decays linearly, and shake amplitude is `trauma²` times smooth
//! deterministic noise — small hits barely move the camera, big hits
//! saturate instead of exploding.

use crate::vec3::Vec3;

/// Deterministic 1D value noise in `[-1, 1]`: hashed lattice points,
/// smoothstep interpolation. Same input, same output, every run.
fn noise1(x: f32, seed: u32) -> f32 {
    fn hash(n: i32, seed: u32) -> f32 {
        let mut h = (n as u32).wrapping_mul(0x9E37_79B1) ^ seed.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 13;
        h = h.wrapping_mul(0xC2B2_AE35);
        h ^= h >> 16;
        (h as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i as i32, seed);
    let b = hash(i as i32 + 1, seed);
    a + (b - a) * u
}

#[derive(Clone, Copy, Debug)]
pub struct TraumaShake {
    pub trauma: f32,
    /// Trauma removed per second.
    pub decay_rate: f32,
    /// Noise frequency, Hz.
    pub frequency: f32,
    /// Peak positional offset at trauma 1, metres per axis.
    pub max_offset: Vec3,
    /// Peak rotational offset at trauma 1, radians (pitch, yaw, roll).
    pub max_rotation: Vec3,
    pub seed: u32,
}

impl Default for TraumaShake {
    fn default() -> Self {
        Self {
            trauma: 0.0,
            decay_rate: 1.2,
            frequency: 18.0,
            max_offset: Vec3::new(0.35, 0.35, 0.2),
            max_rotation: Vec3::new(0.06, 0.06, 0.09),
            seed: 0x70_72_6B_21, // "tork!"
        }
    }
}

impl TraumaShake {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add trauma from an impact; clamped so repeated hits saturate.
    pub fn add_trauma(&mut self, amount: f32) {
        self.trauma = (self.trauma + amount.max(0.0)).clamp(0.0, 1.0);
    }

    pub fn update(&mut self, dt: f32) {
        self.trauma = (self.trauma - self.decay_rate * dt.max(0.0)).max(0.0);
    }

    /// Current shake strength, `trauma²`.
    pub fn amplitude(&self) -> f32 {
        self.trauma * self.trauma
    }

    /// Positional offset at absolute time `t`. Each axis is bounded by
    /// `max_offset * amplitude`.
    pub fn offset(&self, t: f32) -> Vec3 {
        let a = self.amplitude();
        if a <= 0.0 {
            return Vec3::ZERO;
        }
        let x = t * self.frequency;
        Vec3::new(
            noise1(x, self.seed) * self.max_offset.x,
            noise1(x, self.seed.wrapping_add(101)) * self.max_offset.y,
            noise1(x, self.seed.wrapping_add(202)) * self.max_offset.z,
        ) * a
    }

    /// Rotational offset (pitch, yaw, roll) in radians at time `t`.
    pub fn rotation_offset(&self, t: f32) -> Vec3 {
        let a = self.amplitude();
        if a <= 0.0 {
            return Vec3::ZERO;
        }
        let x = t * self.frequency;
        Vec3::new(
            noise1(x, self.seed.wrapping_add(303)) * self.max_rotation.x,
            noise1(x, self.seed.wrapping_add(404)) * self.max_rotation.y,
            noise1(x, self.seed.wrapping_add(505)) * self.max_rotation.z,
        ) * a
    }
}
