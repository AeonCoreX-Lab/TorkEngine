//! Drivetrain: torque-curve engine, gearbox, clutch, differentials
//! (open / limited-slip), FWD/RWD/AWD torque split, turbo boost.

use crate::math::clamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveLayout {
    FrontWheelDrive,
    RearWheelDrive,
    AllWheelDrive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Open,
    LimitedSlip,
}

#[derive(Clone, Debug)]
pub struct DrivetrainConfig {
    /// (rpm, torque Nm) points, ascending rpm.
    pub torque_curve: Vec<(f32, f32)>,
    /// Gear ratios, index 0 = 1st. Reverse handled by sign of input.
    pub gear_ratios: Vec<f32>,
    pub final_drive: f32,
    pub idle_rpm: f32,
    pub redline_rpm: f32,
    pub shift_up_rpm: f32,
    pub shift_down_rpm: f32,
    pub layout: DriveLayout,
    /// AWD: fraction of torque sent to the front axle.
    pub awd_front_share: f32,
    pub diff: DiffKind,
    /// LSD locking strength 0..1 (torque bias per wheel-speed diff).
    pub lsd_lock: f32,
    /// Turbo: max extra torque fraction at full boost.
    pub turbo_max_boost: f32,
    /// Clutch engagement rate per second (1 = instant-ish).
    pub clutch_rate: f32,
    pub drivetrain_efficiency: f32,
}

impl Default for DrivetrainConfig {
    fn default() -> Self {
        DrivetrainConfig {
            torque_curve: vec![
                (900.0, 170.0),
                (2000.0, 330.0),
                (3500.0, 430.0),
                (5000.0, 460.0),
                (6500.0, 430.0),
                (7500.0, 370.0),
            ],
            gear_ratios: vec![3.6, 2.4, 1.7, 1.25, 0.95, 0.75],
            final_drive: 3.9,
            idle_rpm: 900.0,
            redline_rpm: 7500.0,
            shift_up_rpm: 7100.0,
            shift_down_rpm: 2600.0,
            layout: DriveLayout::RearWheelDrive,
            awd_front_share: 0.4,
            diff: DiffKind::LimitedSlip,
            lsd_lock: 0.45,
            turbo_max_boost: 0.35,
            clutch_rate: 6.0,
            drivetrain_efficiency: 0.88,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Drivetrain {
    pub gear: usize, // 0-based into gear_ratios
    pub rpm: f32,
    /// Turbo boost pressure 0..1 (fraction of turbo_max_boost).
    pub boost: f32,
    /// Clutch engagement 0 (open) .. 1 (locked).
    pub clutch: f32,
    shift_timer_s: f32,
}

impl Drivetrain {
    pub fn new(cfg: &DrivetrainConfig) -> Self {
        Drivetrain {
            gear: 0,
            rpm: cfg.idle_rpm,
            boost: 0.0,
            clutch: 0.0,
            shift_timer_s: 0.0,
        }
    }

    pub fn engine_torque_nm(&self, cfg: &DrivetrainConfig, throttle: f32) -> f32 {
        let base = sample_curve(&cfg.torque_curve, self.rpm);
        base * clamp(throttle, 0.0, 1.0) * (1.0 + cfg.turbo_max_boost * self.boost)
    }

    /// Advance engine state. `driven_wheel_omega` is the mean angular
    /// speed of driven wheels (rad/s); the clutch blends engine rpm
    /// toward the rpm the wheels impose through the current gear.
    /// Returns total wheel torque (Nm) before diff split.
    pub fn step(
        &mut self,
        cfg: &DrivetrainConfig,
        throttle: f32,
        driven_wheel_omega: f32,
        wheel_radius_m: f32,
        dt: f32,
    ) -> f32 {
        let _ = wheel_radius_m;
        // Turbo spool: builds with throttle and rpm, decays off-throttle.
        let spool = clamp(throttle, 0.0, 1.0) * clamp((self.rpm - 1800.0) / 3200.0, 0.0, 1.0);
        let rate = if spool > self.boost { 1.6 } else { 3.5 };
        self.boost += (spool - self.boost) * clamp(rate * dt, 0.0, 1.0);

        // Clutch engages when throttle applied or already rolling.
        let clutch_target = if throttle > 0.02 || driven_wheel_omega.abs() > 2.0 {
            1.0
        } else {
            0.0
        };
        self.clutch += (clutch_target - self.clutch) * clamp(cfg.clutch_rate * dt, 0.0, 1.0);

        let ratio = cfg.gear_ratios[self.gear] * cfg.final_drive;
        let wheel_imposed_rpm = driven_wheel_omega.abs() * ratio * 60.0 / std::f32::consts::TAU;
        // Launch slip: in 1st gear at low wheel speed the clutch
        // slips, holding engine rpm up in the torque band instead of
        // bogging down to wheel speed. It locks progressively as
        // wheel-imposed rpm approaches the launch rpm.
        let launch_rpm = 3400.0;
        if self.gear == 0 && throttle > 0.02 && wheel_imposed_rpm < launch_rpm {
            self.clutch = clamp(wheel_imposed_rpm / launch_rpm, 0.15, 1.0);
        }
        // Free-revving part (clutch open/slipping) vs locked part.
        let free_rpm = cfg.idle_rpm
            + clamp(throttle, 0.0, 1.0) * (cfg.redline_rpm - cfg.idle_rpm) * 0.85;
        let mut target_rpm = free_rpm * (1.0 - self.clutch) + wheel_imposed_rpm.max(cfg.idle_rpm) * self.clutch;
        if self.gear == 0 && throttle > 0.02 {
            target_rpm = target_rpm.max(launch_rpm * clamp(throttle, 0.0, 1.0));
        }
        self.rpm += (target_rpm - self.rpm) * clamp(dt * 9.0, 0.0, 1.0);
        self.rpm = clamp(self.rpm, cfg.idle_rpm * 0.7, cfg.redline_rpm);

        // Automatic shifting with a short torque cut.
        self.shift_timer_s = (self.shift_timer_s - dt).max(0.0);
        if self.shift_timer_s <= 0.0 {
            if self.rpm > cfg.shift_up_rpm && self.gear + 1 < cfg.gear_ratios.len() {
                self.gear += 1;
                self.shift_timer_s = 0.22;
            } else if self.rpm < cfg.shift_down_rpm && self.gear > 0 && driven_wheel_omega > 3.0 {
                self.gear -= 1;
                self.shift_timer_s = 0.22;
            }
        }

        if self.shift_timer_s > 0.0 {
            return 0.0; // torque cut during shift
        }
        let engine = self.engine_torque_nm(cfg, throttle);
        // Rev limiter: cut torque at redline.
        let limiter = if self.rpm >= cfg.redline_rpm - 30.0 { 0.15 } else { 1.0 };
        // A slipping clutch still transmits most of the torque; the
        // slip shows up as rpm difference, not lost drive.
        let transmit = if throttle > 0.02 {
            0.65 + 0.35 * self.clutch
        } else {
            self.clutch
        };
        engine * ratio * cfg.drivetrain_efficiency * transmit * limiter
    }

    /// Split total wheel torque to FL, FR, RL, RR.
    /// Open diff: equal torque per axle wheel (the spinning wheel
    /// wastes it). LSD: biases torque toward the slower wheel of
    /// each driven axle by `lsd_lock`.
    pub fn split_torque(
        &self,
        cfg: &DrivetrainConfig,
        total_nm: f32,
        wheel_omega: &[f32; 4],
    ) -> [f32; 4] {
        let (front_share, rear_share) = match cfg.layout {
            DriveLayout::FrontWheelDrive => (1.0, 0.0),
            DriveLayout::RearWheelDrive => (0.0, 1.0),
            DriveLayout::AllWheelDrive => {
                let f = clamp(cfg.awd_front_share, 0.0, 1.0);
                (f, 1.0 - f)
            }
        };
        let mut out = [0.0f32; 4];
        for (axle, share) in [(0usize, front_share), (2usize, rear_share)] {
            let axle_torque = total_nm * share;
            if axle_torque == 0.0 {
                continue;
            }
            let (l, r) = (axle, axle + 1);
            let bias = match cfg.diff {
                DiffKind::Open => 0.0,
                DiffKind::LimitedSlip => {
                    // Positive bias = more torque to the left wheel
                    // when the right wheel spins faster.
                    let d = wheel_omega[r] - wheel_omega[l];
                    clamp(d * 0.08, -1.0, 1.0) * clamp(cfg.lsd_lock, 0.0, 1.0)
                }
            };
            out[l] = axle_torque * 0.5 * (1.0 + bias);
            out[r] = axle_torque * 0.5 * (1.0 - bias);
        }
        out
    }
}

pub fn sample_curve(curve: &[(f32, f32)], x: f32) -> f32 {
    if curve.is_empty() {
        return 0.0;
    }
    if x <= curve[0].0 {
        return curve[0].1;
    }
    for w in curve.windows(2) {
        if x <= w[1].0 {
            let t = (x - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    curve[curve.len() - 1].1
}
