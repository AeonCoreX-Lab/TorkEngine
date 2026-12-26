//! Wave field + sample-point buoyancy with spray events.

use std::ops::{Add, Mul};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

impl Default for Vec3 {
    fn default() -> Vec3 {
        Vec3::ZERO
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

/// One travelling sine wave on the water surface.
#[derive(Clone, Copy, Debug)]
pub struct Wave {
    /// Travel direction on the ground plane (normalised by caller
    /// or here).
    pub dir: [f32; 2],
    pub wavelength_m: f32,
    pub amplitude_m: f32,
    /// Phase speed, metres per second.
    pub speed_mps: f32,
}

/// Sum-of-sines water surface. Height only (no horizontal
/// Gerstner displacement), which is what buoyancy sampling needs.
#[derive(Clone, Debug, Default)]
pub struct WaveField {
    pub waves: Vec<Wave>,
    /// Still-water level, world Y.
    pub base_height_m: f32,
}

impl WaveField {
    pub fn calm(base_height_m: f32) -> WaveField {
        WaveField {
            waves: Vec::new(),
            base_height_m,
        }
    }

    pub fn height_at(&self, x: f32, z: f32, time_s: f32) -> f32 {
        let mut h = self.base_height_m;
        for w in &self.waves {
            let dl = (w.dir[0] * w.dir[0] + w.dir[1] * w.dir[1]).sqrt().max(1e-6);
            let (dx, dz) = (w.dir[0] / dl, w.dir[1] / dl);
            let k = std::f32::consts::TAU / w.wavelength_m.max(1e-6);
            let phase = k * (dx * x + dz * z) - k * w.speed_mps * time_s;
            h += w.amplitude_m * phase.sin();
        }
        h
    }

    /// Surface normal via central differences.
    pub fn normal_at(&self, x: f32, z: f32, time_s: f32) -> Vec3 {
        let e = 0.5;
        let hx = self.height_at(x + e, z, time_s) - self.height_at(x - e, z, time_s);
        let hz = self.height_at(x, z + e, time_s) - self.height_at(x, z - e, time_s);
        let n = Vec3::new(-hx / (2.0 * e), 1.0, -hz / (2.0 * e));
        let l = n.length().max(1e-12);
        n * (1.0 / l)
    }
}

/// A splash/spray trigger at one sample point.
#[derive(Clone, Copy, Debug)]
pub struct SprayEvent {
    /// World position of the sample point.
    pub point: Vec3,
    /// Closing speed past the threshold, m/s — scale particles by it.
    pub intensity: f32,
}

#[derive(Clone, Debug, Default)]
pub struct BuoyancyResult {
    /// Total buoyancy force (world frame, +Y up), newtons-ish
    /// (caller tunes `buoyancy_per_meter` against its gravity/mass).
    pub force: Vec3,
    /// Torque about the body origin.
    pub torque: Vec3,
    pub spray_events: Vec<SprayEvent>,
    pub submerged_points: usize,
}

/// A body floating via sample points (hull corners etc.).
#[derive(Clone, Debug)]
pub struct BuoyantBody {
    /// Sample points relative to the body origin.
    pub sample_offsets: Vec<Vec3>,
    /// Upward force per metre of submersion, per sample point.
    pub buoyancy_per_meter: f32,
    /// Water-entry closing speed above which spray fires, m/s.
    pub spray_threshold_mps: f32,
    prev_depths: Vec<f32>,
}

impl BuoyantBody {
    pub fn new(
        sample_offsets: Vec<Vec3>,
        buoyancy_per_meter: f32,
        spray_threshold_mps: f32,
    ) -> BuoyantBody {
        let n = sample_offsets.len();
        BuoyantBody {
            sample_offsets,
            buoyancy_per_meter,
            spray_threshold_mps,
            prev_depths: vec![0.0; n],
        }
    }

    /// Evaluate buoyancy at a body position (orientation is the
    /// caller's: rotate `sample_offsets` before constructing, or
    /// rebuild per step — this model is translation-only).
    /// Spray fires when a point's submersion depth grows faster
    /// than the threshold; the first evaluation of an already
    /// submerged point counts as an entry.
    pub fn evaluate(
        &mut self,
        pos: Vec3,
        waves: &WaveField,
        time_s: f32,
        dt: f32,
    ) -> BuoyancyResult {
        let mut result = BuoyancyResult::default();
        if self.prev_depths.len() != self.sample_offsets.len() {
            self.prev_depths = vec![0.0; self.sample_offsets.len()];
        }
        for (i, offset) in self.sample_offsets.iter().enumerate() {
            let world = pos + *offset;
            let surface = waves.height_at(world.x, world.z, time_s);
            let depth = (surface - world.y).max(0.0);
            if depth > 0.0 {
                result.submerged_points += 1;
                let f = Vec3::new(0.0, self.buoyancy_per_meter * depth, 0.0);
                result.force = result.force + f;
                result.torque = result.torque + offset.cross(f);
                if dt > 0.0 {
                    let closing = (depth - self.prev_depths[i]) / dt;
                    if closing > self.spray_threshold_mps {
                        result.spray_events.push(SprayEvent {
                            point: world,
                            intensity: closing - self.spray_threshold_mps,
                        });
                    }
                }
            }
            self.prev_depths[i] = depth;
        }
        result
    }
}
