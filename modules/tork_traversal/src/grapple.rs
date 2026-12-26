//! Grapple pendulum swing solver.
//!
//! A rope constraint, not a spring: while the player is closer
//! than the rope length the rope is slack and gravity rules; once
//! taut, position is projected back onto the sphere around the
//! anchor and the outward radial velocity component is removed.
//! Tangential velocity — the momentum the player brought in — is
//! preserved, which is what makes swings gain speed through the
//! bottom of the arc instead of feeling like a damped spring.

use crate::vec3::{clamp, finite, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrappleSwing {
    pub anchor: Vec3,
    pub rope_length: f32,
    pub position: Vec3,
    pub velocity: Vec3,
    /// Whether the rope was taut on the last step.
    pub taut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwingConfig {
    pub gravity: f32,
    /// Reel-in / let-out speed limit, m/s of rope length.
    pub reel_speed: f32,
    pub min_rope: f32,
    pub max_rope: f32,
    /// Extra tangential acceleration from player input (pumping).
    pub pump_accel: f32,
    /// Velocity multiplier kept on release (>1 = slingshot boost).
    pub release_boost: f32,
}
impl Default for SwingConfig {
    fn default() -> Self {
        Self {
            gravity: 22.0,
            reel_speed: 8.0,
            min_rope: 3.0,
            max_rope: 60.0,
            pump_accel: 6.0,
            release_boost: 1.0,
        }
    }
}

impl GrappleSwing {
    /// Start a swing; rope length defaults to the current distance
    /// to the anchor so attaching never yanks the player.
    pub fn attach(anchor: Vec3, position: Vec3, velocity: Vec3) -> Self {
        let rope_length = position.sub(anchor).length().max(0.1);
        Self { anchor, rope_length, position, velocity, taut: false }
    }

    /// One integration step. `input_dir` is the player's desired
    /// horizontal direction (pumping); `reel` is -1 (shorten),
    /// 0, or +1 (lengthen), scaled by `reel_speed`.
    /// Sub-stepped internally so large frame times stay stable.
    pub fn step(&mut self, cfg: &SwingConfig, dt: f32, input_dir: Vec3, reel: f32) {
        let dt = clamp(dt, 0.0, 0.1);
        if dt == 0.0 {
            return;
        }
        let steps = ((dt / (1.0 / 240.0)).ceil() as u32).clamp(1, 24);
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.substep(cfg, h, input_dir, reel);
        }
    }

    fn substep(&mut self, cfg: &SwingConfig, h: f32, input_dir: Vec3, reel: f32) {
        self.rope_length = clamp(
            self.rope_length + clamp(reel, -1.0, 1.0) * cfg.reel_speed.max(0.0) * h,
            cfg.min_rope.max(0.1),
            cfg.max_rope.max(cfg.min_rope),
        );
        // Gravity + pumping (horizontal input, projected later by
        // the constraint so it can only add tangential energy).
        let pump = input_dir.horizontal_dir(Vec3::ZERO);
        let accel = Vec3::new(
            pump.x * cfg.pump_accel.max(0.0),
            -finite(cfg.gravity).abs(),
            pump.z * cfg.pump_accel.max(0.0),
        );
        self.velocity = self.velocity.add(accel.scale(h));
        self.position = self.position.add(self.velocity.scale(h));

        let offset = self.position.sub(self.anchor);
        let dist = offset.length();
        self.taut = dist >= self.rope_length;
        if self.taut && dist > 1e-6 {
            let radial = offset.scale(1.0 / dist);
            self.position = self.anchor.add(radial.scale(self.rope_length));
            let radial_speed = self.velocity.dot(radial);
            if radial_speed > 0.0 {
                // Remove only the outward component: tangential
                // momentum is untouched.
                self.velocity = self.velocity.sub(radial.scale(radial_speed));
            }
        }
    }

    /// Velocity to hand back to the character controller on release.
    pub fn release_velocity(&self, cfg: &SwingConfig) -> Vec3 {
        self.velocity.scale(clamp(cfg.release_boost, 0.0, 3.0))
    }

    /// Mechanical energy per unit mass relative to the anchor
    /// height; roughly conserved while taut with no input, which
    /// the tests use as the momentum-preservation check.
    pub fn specific_energy(&self, cfg: &SwingConfig) -> f32 {
        0.5 * self.velocity.dot(self.velocity)
            + finite(cfg.gravity).abs() * (self.position.y - self.anchor.y)
    }
}
