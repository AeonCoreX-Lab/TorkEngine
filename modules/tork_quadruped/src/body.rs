//! Quadruped body: momentum steering, gait phase advance,
//! terrain-fitted spine pitch/roll, foot targets + IK per leg.

use crate::gait::{foot_cycle, Gait};
use crate::ik::{two_bone_ik, IkSolution};
use crate::steering::{avoid_obstacles, max_yaw_rate, wrap_angle, Obstacle};
use crate::terrain::TerrainHeight;

pub const FL: usize = 0;
pub const FR: usize = 1;
pub const RL: usize = 2;
pub const RR: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct QuadrupedConfig {
    /// Hip offset from body centre: forward (front +) metres.
    pub hip_forward_m: f32,
    /// Hip offset sideways (left +) metres.
    pub hip_lateral_m: f32,
    pub upper_leg_m: f32,
    pub lower_leg_m: f32,
    /// Body centre height above ground when standing.
    pub body_height_m: f32,
    pub max_speed_m_s: f32,
    pub max_accel_m_s2: f32,
    /// Stride length at walk; grows with speed.
    pub base_stride_m: f32,
    pub turn_base_radius_m: f32,
    pub turn_radius_per_speed: f32,
    pub in_place_yaw_rate: f32,
    pub body_radius_m: f32,
    pub avoid_lookahead_m: f32,
}

impl Default for QuadrupedConfig {
    fn default() -> Self {
        QuadrupedConfig {
            hip_forward_m: 0.42,
            hip_lateral_m: 0.19,
            upper_leg_m: 0.34,
            lower_leg_m: 0.34,
            body_height_m: 0.58,
            max_speed_m_s: 9.0,
            max_accel_m_s2: 4.5,
            base_stride_m: 0.55,
            turn_base_radius_m: 0.7,
            turn_radius_per_speed: 0.55,
            in_place_yaw_rate: 2.2,
            body_radius_m: 0.35,
            avoid_lookahead_m: 3.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Leg {
    /// Foot target world position [x, y, z].
    pub foot: [f32; 3],
    pub hip: [f32; 3],
    pub stance: bool,
    pub ik: IkSolution,
}

#[derive(Clone, Copy, Debug)]
pub struct QuadrupedOutput {
    pub position: [f32; 2], // x, z
    pub body_y: f32,
    pub heading_rad: f32,
    pub speed_m_s: f32,
    pub gait: Gait,
    /// Spine pitch (nose up +) and roll (left side up +), radians.
    pub pitch_rad: f32,
    pub roll_rad: f32,
    pub legs: [Leg; 4],
    pub phase: f32,
}

pub struct Quadruped {
    pub cfg: QuadrupedConfig,
    pub position: [f32; 2],
    pub heading_rad: f32,
    pub speed_m_s: f32,
    pub phase: f32,
    pub gait: Gait,
    /// Force a gait instead of auto-selecting by speed.
    pub forced_gait: Option<Gait>,
    pitch_rad: f32,
    roll_rad: f32,
    body_y: f32,
}

impl Quadruped {
    pub fn new(cfg: QuadrupedConfig, position: [f32; 2], heading_rad: f32) -> Self {
        Quadruped {
            cfg,
            position,
            heading_rad,
            speed_m_s: 0.0,
            phase: 0.0,
            gait: Gait::Idle,
            forced_gait: None,
            pitch_rad: 0.0,
            roll_rad: 0.0,
            body_y: cfg.body_height_m,
        }
    }

    fn hip_local(&self, leg: usize) -> (f32, f32) {
        let f = self.cfg.hip_forward_m;
        let l = self.cfg.hip_lateral_m;
        match leg {
            FL => (f, l),
            FR => (f, -l),
            RL => (-f, l),
            _ => (-f, -l),
        }
    }

    /// Advance one step toward `desired_velocity` (x, z) m/s,
    /// avoiding circular obstacles, feet planted on `terrain`.
    pub fn step(
        &mut self,
        dt: f32,
        desired_velocity: [f32; 2],
        obstacles: &[Obstacle],
        terrain: &dyn TerrainHeight,
    ) -> QuadrupedOutput {
        let cfg = self.cfg;
        let desired_speed = (desired_velocity[0].powi(2) + desired_velocity[1].powi(2))
            .sqrt()
            .min(cfg.max_speed_m_s);

        // Steering: desired heading + obstacle avoidance, yaw
        // capped by momentum turn radius.
        if desired_speed > 0.05 {
            let desired_heading = desired_velocity[1].atan2(desired_velocity[0]);
            let adjusted = avoid_obstacles(
                self.position,
                desired_heading,
                obstacles,
                cfg.avoid_lookahead_m,
                cfg.body_radius_m,
            );
            let error = wrap_angle(adjusted - self.heading_rad);
            let yaw_cap = max_yaw_rate(
                self.speed_m_s,
                cfg.turn_base_radius_m,
                cfg.turn_radius_per_speed,
                cfg.in_place_yaw_rate,
            );
            let yaw_step = error.clamp(-yaw_cap * dt, yaw_cap * dt);
            self.heading_rad = wrap_angle(self.heading_rad + yaw_step);
            // Slow down for sharp turns (momentum).
            let turn_factor = error.cos().clamp(0.15, 1.0);
            let target_speed = desired_speed * turn_factor;
            self.accelerate_toward(target_speed, dt);
        } else {
            self.accelerate_toward(0.0, dt);
        }

        let forward = [self.heading_rad.cos(), self.heading_rad.sin()];
        let left = [-forward[1], forward[0]];
        self.position[0] += forward[0] * self.speed_m_s * dt;
        self.position[1] += forward[1] * self.speed_m_s * dt;

        // Gait + phase. Stride length grows with speed; phase
        // frequency = speed / stride so stance feet match ground.
        self.gait = self.forced_gait.unwrap_or_else(|| Gait::for_speed(self.speed_m_s));
        let max_stride = (cfg.upper_leg_m + cfg.lower_leg_m) * 1.5;
        let stride_m = (cfg.base_stride_m + self.speed_m_s * 0.32).min(max_stride);
        if self.speed_m_s > 0.02 {
            self.phase = (self.phase + dt * self.speed_m_s / stride_m).rem_euclid(1.0);
        }

        // Ground alignment: sample terrain under each hip, fit
        // spine pitch/roll, smooth toward it.
        let mut hip_xz = [[0.0f32; 2]; 4];
        let mut ground = [0.0f32; 4];
        for leg in 0..4 {
            let (f, l) = self.hip_local(leg);
            hip_xz[leg] = [
                self.position[0] + forward[0] * f + left[0] * l,
                self.position[1] + forward[1] * f + left[1] * l,
            ];
            ground[leg] = terrain.height_at(hip_xz[leg][0], hip_xz[leg][1]);
        }
        let avg_ground = ground.iter().sum::<f32>() / 4.0;
        let front_avg = (ground[FL] + ground[FR]) * 0.5;
        let rear_avg = (ground[RL] + ground[RR]) * 0.5;
        let left_avg = (ground[FL] + ground[RL]) * 0.5;
        let right_avg = (ground[FR] + ground[RR]) * 0.5;
        let target_pitch =
            ((front_avg - rear_avg) / (2.0 * cfg.hip_forward_m).max(0.01)).atan();
        let target_roll =
            ((left_avg - right_avg) / (2.0 * cfg.hip_lateral_m).max(0.01)).atan();
        let blend = (dt * 7.0).clamp(0.0, 1.0);
        self.pitch_rad += (target_pitch - self.pitch_rad) * blend;
        self.roll_rad += (target_roll - self.roll_rad) * blend;
        let target_body_y = avg_ground + cfg.body_height_m;
        self.body_y += (target_body_y - self.body_y) * blend;

        // Foot targets + IK.
        let offsets = self.gait.phase_offsets();
        let duty = self.gait.duty_factor();
        let lift_m = self.gait.lift_height_m();
        let mut legs = [Leg {
            foot: [0.0; 3],
            hip: [0.0; 3],
            stance: true,
            ik: two_bone_ik([0.0; 3], [0.0, -0.5, 0.0], cfg.upper_leg_m, cfg.lower_leg_m, [1.0, 0.0, 0.0]),
        }; 4];
        for leg in 0..4 {
            let (forward_offset, lift, stance) =
                foot_cycle(self.phase + offsets[leg], duty);
            let along = if self.gait == Gait::Idle {
                0.0
            } else {
                forward_offset * stride_m
            };
            let foot_x = hip_xz[leg][0] + forward[0] * along;
            let foot_z = hip_xz[leg][1] + forward[1] * along;
            let foot_ground = terrain.height_at(foot_x, foot_z);
            let foot_y = foot_ground + lift * lift_m;
            let hip_y = self.body_y + (ground[leg] - avg_ground) * 0.5;
            let hip = [hip_xz[leg][0], hip_y, hip_xz[leg][1]];
            let foot = [foot_x, foot_y, foot_z];
            // Front elbows point backward, rear knees forward.
            let pole_sign = if leg == FL || leg == FR { -1.0 } else { 1.0 };
            let pole = [forward[0] * pole_sign, 0.0, forward[1] * pole_sign];
            legs[leg] = Leg {
                foot,
                hip,
                stance,
                ik: two_bone_ik(hip, foot, cfg.upper_leg_m, cfg.lower_leg_m, pole),
            };
        }

        QuadrupedOutput {
            position: self.position,
            body_y: self.body_y,
            heading_rad: self.heading_rad,
            speed_m_s: self.speed_m_s,
            gait: self.gait,
            pitch_rad: self.pitch_rad,
            roll_rad: self.roll_rad,
            legs,
            phase: self.phase,
        }
    }

    fn accelerate_toward(&mut self, target_speed: f32, dt: f32) {
        let max_delta = self.cfg.max_accel_m_s2 * dt;
        let delta = (target_speed - self.speed_m_s).clamp(-max_delta, max_delta);
        self.speed_m_s = (self.speed_m_s + delta).max(0.0);
    }
}
