//! Spring-damper smoothing.
//!
//! Integration is semi-implicit Euler with internal substepping, so a
//! stiff spring stays stable at ordinary frame times. `damping_ratio`
//! 1.0 is critically damped (fastest settle without overshoot), below
//! 1 overshoots, above 1 is sluggish.

use crate::vec3::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    /// Angular frequency-ish stiffness, rad/s. Higher = snappier.
    pub stiffness: f32,
    pub damping_ratio: f32,
}

impl Spring {
    pub fn new(value: f32, stiffness: f32, damping_ratio: f32) -> Self {
        Self { value, velocity: 0.0, stiffness, damping_ratio }
    }

    pub fn update(&mut self, dt: f32, target: f32) -> f32 {
        if dt <= 0.0 {
            return self.value;
        }
        // Substep so dt * stiffness stays in the stable region.
        let steps = ((dt * self.stiffness.abs()) / 0.25).ceil().clamp(1.0, 64.0) as usize;
        let h = dt / steps as f32;
        let k = self.stiffness * self.stiffness;
        let c = 2.0 * self.damping_ratio * self.stiffness;
        for _ in 0..steps {
            let accel = k * (target - self.value) - c * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        self.value
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.velocity = 0.0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpringVec3 {
    pub value: Vec3,
    pub velocity: Vec3,
    pub stiffness: f32,
    pub damping_ratio: f32,
}

impl SpringVec3 {
    pub fn new(value: Vec3, stiffness: f32, damping_ratio: f32) -> Self {
        Self { value, velocity: Vec3::ZERO, stiffness, damping_ratio }
    }

    pub fn update(&mut self, dt: f32, target: Vec3) -> Vec3 {
        if dt <= 0.0 {
            return self.value;
        }
        let steps = ((dt * self.stiffness.abs()) / 0.25).ceil().clamp(1.0, 64.0) as usize;
        let h = dt / steps as f32;
        let k = self.stiffness * self.stiffness;
        let c = 2.0 * self.damping_ratio * self.stiffness;
        for _ in 0..steps {
            let accel = (target - self.value) * k - self.velocity * c;
            self.velocity = self.velocity + accel * h;
            self.value = self.value + self.velocity * h;
        }
        self.value
    }

    pub fn snap(&mut self, value: Vec3) {
        self.value = value;
        self.velocity = Vec3::ZERO;
    }
}

/// Frame-rate independent exponential smoothing factor for `rate`
/// (per second) over `dt`.
pub fn exp_damp_factor(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate.max(0.0) * dt.max(0.0)).exp()
}

/// Shortest-arc angle interpolation (radians).
pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a).rem_euclid(std::f32::consts::TAU);
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    a + d * t
}
