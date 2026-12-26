//! Spring-arm rig: a smoothed pivot follows the target, the camera
//! sits at the end of an arm behind it (yaw/pitch), the arm shortens
//! instantly against obstacles and recovers smoothly, trauma shake is
//! layered on top, and FOV widens with target speed.

use crate::collision::{clear_fraction, Obstacle};
use crate::shake::TraumaShake;
use crate::spring::{exp_damp_factor, lerp_angle, Spring, SpringVec3};
use crate::vec3::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct RigSettings {
    pub arm_length: f32,
    /// Never pull closer than this, even inside geometry.
    pub min_arm_length: f32,
    /// Collision sphere radius around the camera.
    pub probe_radius: f32,
    pub pivot_stiffness: f32,
    pub pivot_damping: f32,
    /// Yaw/pitch smoothing rate, per second.
    pub angle_rate: f32,
    /// Arm recovery rate after an obstruction clears, per second.
    pub arm_recover_rate: f32,
    /// Look-at point smoothing stiffness.
    pub look_stiffness: f32,
    pub base_fov_deg: f32,
    /// Extra FOV at/above `fov_kick_speed`.
    pub max_fov_kick_deg: f32,
    /// Speed (m/s) at which the full kick applies; kick is linear below.
    pub fov_kick_speed: f32,
    pub fov_rate: f32,
    /// Offset of the look-at point from the pivot (e.g. head height).
    pub look_offset: Vec3,
}

impl Default for RigSettings {
    fn default() -> Self {
        Self {
            arm_length: 5.0,
            min_arm_length: 0.6,
            probe_radius: 0.3,
            pivot_stiffness: 6.0,
            pivot_damping: 1.0,
            angle_rate: 10.0,
            arm_recover_rate: 2.5,
            look_stiffness: 12.0,
            base_fov_deg: 60.0,
            max_fov_kick_deg: 12.0,
            fov_kick_speed: 14.0,
            fov_rate: 3.0,
            look_offset: Vec3::new(0.0, 1.6, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub position: Vec3,
    pub look_at: Vec3,
    /// Normalised view direction (position -> look_at).
    pub forward: Vec3,
    pub fov_deg: f32,
    /// Arm length actually used after collision shortening.
    pub arm_length: f32,
    /// Shake offset included in `position` (for debugging / HUD).
    pub shake_offset: Vec3,
    /// Shake rotation (pitch, yaw, roll) radians, applied by caller.
    pub shake_rotation: Vec3,
}

#[derive(Clone, Debug)]
pub struct CameraRig {
    pub settings: RigSettings,
    pub shake: TraumaShake,
    pivot: SpringVec3,
    look: SpringVec3,
    yaw: f32,
    pitch: f32,
    current_arm: f32,
    fov: Spring,
    initialised: bool,
}

impl CameraRig {
    pub fn new(settings: RigSettings) -> Self {
        Self {
            fov: Spring::new(settings.base_fov_deg, settings.fov_rate.max(0.1), 1.0),
            current_arm: settings.arm_length,
            settings,
            shake: TraumaShake::new(),
            pivot: SpringVec3::new(Vec3::ZERO, settings.pivot_stiffness, settings.pivot_damping),
            look: SpringVec3::new(Vec3::ZERO, settings.look_stiffness, 1.0),
            yaw: 0.0,
            pitch: 0.0,
            initialised: false,
        }
    }

    pub fn add_trauma(&mut self, amount: f32) {
        self.shake.add_trauma(amount);
    }

    /// Teleport: pivot/look snap to the target, no spring travel.
    pub fn snap_to(&mut self, target: Vec3, yaw: f32, pitch: f32) {
        self.pivot.snap(target);
        self.look.snap(target + self.settings.look_offset);
        self.yaw = yaw;
        self.pitch = pitch;
        self.current_arm = self.settings.arm_length;
        self.initialised = true;
    }

    /// Advance one frame.
    ///
    /// * `target` — followed position (character root).
    /// * `desired_yaw` / `desired_pitch` — orbit angles, radians.
    ///   Yaw 0 puts the camera on +Z behind a target facing -Z.
    /// * `target_speed` — for the FOV kick, m/s.
    /// * `obstacles` — caller-supplied collision geometry.
    /// * `time` — absolute time for shake noise.
    pub fn update(
        &mut self,
        dt: f32,
        target: Vec3,
        desired_yaw: f32,
        desired_pitch: f32,
        target_speed: f32,
        obstacles: &[Obstacle],
        time: f32,
    ) -> CameraPose {
        let s = self.settings;
        if !self.initialised {
            self.snap_to(target, desired_yaw, desired_pitch);
        }
        let dt = dt.max(0.0);

        // Pivot + look-at springs.
        self.pivot.stiffness = s.pivot_stiffness;
        self.pivot.damping_ratio = s.pivot_damping;
        let pivot = self.pivot.update(dt, target);
        self.look.stiffness = s.look_stiffness;
        let look_at = self.look.update(dt, target + s.look_offset);

        // Orbit angles, shortest-arc smoothed; pitch clamped off poles.
        let af = exp_damp_factor(s.angle_rate, dt);
        self.yaw = lerp_angle(self.yaw, desired_yaw, af);
        let pitch_target = desired_pitch.clamp(-1.45, 1.45);
        self.pitch += (pitch_target - self.pitch) * af;

        // Arm direction: from pivot out to where the camera wants to be.
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let arm_dir = Vec3::new(sy * cp, sp, cy * cp).normalized();
        let arm_origin = pivot + s.look_offset;

        // Collision: shorten instantly, recover smoothly.
        let clear = clear_fraction(arm_origin, arm_dir * s.arm_length, s.probe_radius, obstacles);
        let allowed = (s.arm_length * clear).max(s.min_arm_length.min(s.arm_length));
        if allowed < self.current_arm {
            self.current_arm = allowed;
        } else {
            let rf = exp_damp_factor(s.arm_recover_rate, dt);
            self.current_arm += (allowed - self.current_arm) * rf;
        }

        // FOV kick by speed.
        let kick = if s.fov_kick_speed > 1e-6 {
            s.max_fov_kick_deg * (target_speed.abs() / s.fov_kick_speed).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.fov.stiffness = s.fov_rate.max(0.1);
        let fov_deg = self.fov.update(dt, s.base_fov_deg + kick);

        // Shake.
        self.shake.update(dt);
        let shake_offset = self.shake.offset(time);
        let shake_rotation = self.shake.rotation_offset(time);

        let position = arm_origin + arm_dir * self.current_arm + shake_offset;
        let forward = (look_at - position).normalized();
        CameraPose {
            position,
            look_at,
            forward,
            fov_deg,
            arm_length: self.current_arm,
            shake_offset,
            shake_rotation,
        }
    }
}
