//! Suspension vertical-load model: static distribution, dive/squat
//! (longitudinal transfer), lateral transfer split by anti-roll
//! stiffness, and spring/damper compression readout per wheel.
//! Planar body, so this computes loads, not body pitch/roll angles
//! beyond a cosmetic estimate.

use crate::math::clamp;

#[derive(Clone, Copy, Debug)]
pub struct SuspensionConfig {
    pub spring_rate_n_per_m: f32,
    pub damper_n_per_m_s: f32,
    /// Fraction of lateral load transfer taken by the front axle
    /// (anti-roll bar tuning): >0.5 = more understeer.
    pub front_roll_stiffness_share: f32,
    pub rest_length_m: f32,
}

impl Default for SuspensionConfig {
    fn default() -> Self {
        SuspensionConfig {
            spring_rate_n_per_m: 32_000.0,
            damper_n_per_m_s: 3_200.0,
            front_roll_stiffness_share: 0.55,
            rest_length_m: 0.42,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Suspension {
    /// Current compression per wheel, metres (FL, FR, RL, RR).
    pub compression_m: [f32; 4],
    prev_compression_m: [f32; 4],
    /// Cosmetic body pitch/roll estimates, radians.
    pub pitch_rad: f32,
    pub roll_rad: f32,
}

pub struct LoadInputs {
    pub mass_kg: f32,
    pub gravity: f32,
    /// Distance CG -> front axle / rear axle, metres.
    pub cg_to_front_m: f32,
    pub cg_to_rear_m: f32,
    pub track_m: f32,
    pub cg_height_m: f32,
    /// Body-frame acceleration from the previous substep:
    /// x forward (dive/squat), y left (lateral transfer).
    pub accel_forward: f32,
    pub accel_left: f32,
}

impl Suspension {
    pub fn new() -> Self {
        Suspension::default()
    }

    /// Vertical load per wheel (FL, FR, RL, RR), newtons, always
    /// >= 0 and summing to mass*gravity (transfer only moves load).
    pub fn wheel_loads(&self, inp: &LoadInputs, cfg: &SuspensionConfig) -> [f32; 4] {
        let wheelbase = inp.cg_to_front_m + inp.cg_to_rear_m;
        let weight = inp.mass_kg * inp.gravity;
        // Static axle loads.
        let front_axle = weight * inp.cg_to_rear_m / wheelbase;
        let rear_axle = weight * inp.cg_to_front_m / wheelbase;
        // Longitudinal transfer: accelerating forward loads the rear.
        let long_transfer = inp.mass_kg * inp.accel_forward * inp.cg_height_m / wheelbase;
        let front_axle = front_axle - long_transfer;
        let rear_axle = rear_axle + long_transfer;
        // Lateral transfer: accelerating left loads the right wheels.
        let lat_total = inp.mass_kg * inp.accel_left * inp.cg_height_m / inp.track_m;
        let front_lat = lat_total * cfg.front_roll_stiffness_share;
        let rear_lat = lat_total * (1.0 - cfg.front_roll_stiffness_share);
        // Left wheels lose what right wheels gain when accel_left > 0.
        let mut loads = [
            front_axle * 0.5 - front_lat,
            front_axle * 0.5 + front_lat,
            rear_axle * 0.5 - rear_lat,
            rear_axle * 0.5 + rear_lat,
        ];
        // A wheel cannot pull the ground up: clamp and renormalise.
        for l in loads.iter_mut() {
            *l = l.max(0.0);
        }
        let sum: f32 = loads.iter().sum();
        if sum > 0.0 {
            for l in loads.iter_mut() {
                *l *= weight / sum;
            }
        }
        loads
    }

    /// Update spring compression + cosmetic pitch/roll from loads.
    pub fn update(&mut self, loads: &[f32; 4], cfg: &SuspensionConfig, dt: f32) {
        self.prev_compression_m = self.compression_m;
        for i in 0..4 {
            // Static deflection plus a damped approach to it.
            let target = clamp(loads[i] / cfg.spring_rate_n_per_m, 0.0, cfg.rest_length_m);
            let vel = (target - self.compression_m[i]) / dt.max(1e-4);
            let damped = target - cfg.damper_n_per_m_s * vel / cfg.spring_rate_n_per_m * 0.02;
            self.compression_m[i] += (damped - self.compression_m[i]) * clamp(dt * 18.0, 0.0, 1.0);
        }
        let front = (self.compression_m[0] + self.compression_m[1]) * 0.5;
        let rear = (self.compression_m[2] + self.compression_m[3]) * 0.5;
        let left = (self.compression_m[0] + self.compression_m[2]) * 0.5;
        let right = (self.compression_m[1] + self.compression_m[3]) * 0.5;
        self.pitch_rad = ((front - rear) / 2.7).atan();
        self.roll_rad = ((right - left) / 1.6).atan();
    }

    pub fn compression_velocity(&self, wheel: usize, dt: f32) -> f32 {
        (self.compression_m[wheel] - self.prev_compression_m[wheel]) / dt.max(1e-4)
    }
}
