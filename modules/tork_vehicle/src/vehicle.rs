//! Vehicle body: fixed-substep deterministic integration of planar
//! motion + yaw, four spinning wheels, loads, assists, tire state.

use crate::assists::Assists;
use crate::drivetrain::{DriveLayout, Drivetrain, DrivetrainConfig};
use crate::math::{clamp, Vec2};
use crate::surface::Surface;
use crate::suspension::{LoadInputs, Suspension, SuspensionConfig};
use crate::tire::{patch_force, temperature_grip_factor, wear_grip_factor, TireConfig};

pub const FL: usize = 0;
pub const FR: usize = 1;
pub const RL: usize = 2;
pub const RR: usize = 3;

#[derive(Clone, Copy, Debug, Default)]
pub struct DriverInput {
    pub throttle: f32,  // 0..1
    pub brake: f32,     // 0..1
    pub steer: f32,     // -1 (right) .. 1 (left)
    pub handbrake: bool,
    pub reverse: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct WheelState {
    pub omega_rad_s: f32,
    pub slip_ratio: f32,
    pub slip_angle_rad: f32,
    pub load_n: f32,
    pub force_long_n: f32,
    pub force_lat_n: f32,
    /// Relaxation-lagged forces actually applied (tire carcass
    /// compliance): force builds over ~0.35 m of rolling.
    pub applied_long_n: f32,
    pub applied_lat_n: f32,
    pub temp_c: f32,
    pub wear: f32, // 0 new .. 1 worn out
    pub surface: Surface,
}

impl Default for WheelState {
    fn default() -> Self {
        WheelState {
            omega_rad_s: 0.0,
            slip_ratio: 0.0,
            slip_angle_rad: 0.0,
            load_n: 0.0,
            force_long_n: 0.0,
            force_lat_n: 0.0,
            applied_long_n: 0.0,
            applied_lat_n: 0.0,
            temp_c: 75.0,
            wear: 0.0,
            surface: Surface::Asphalt,
        }
    }
}

#[derive(Clone, Debug)]
pub struct VehicleConfig {
    pub mass_kg: f32,
    pub yaw_inertia_kg_m2: f32,
    pub cg_to_front_m: f32,
    pub cg_to_rear_m: f32,
    pub track_m: f32,
    pub cg_height_m: f32,
    pub gravity: f32,
    pub max_steer_rad: f32,
    pub brake_torque_nm: f32,
    pub front_brake_share: f32,
    pub drag_cd_a: f32,
    pub tire: TireConfig,
    pub suspension: SuspensionConfig,
    pub drivetrain: DrivetrainConfig,
    pub assists: Assists,
    /// Fixed integration rate; `step` splits dt into substeps of at
    /// most 1/substep_hz seconds.
    pub substep_hz: f32,
    pub ambient_temp_c: f32,
    pub optimal_tire_temp_c: f32,
}

impl Default for VehicleConfig {
    fn default() -> Self {
        VehicleConfig {
            mass_kg: 1280.0,
            yaw_inertia_kg_m2: 2100.0,
            cg_to_front_m: 1.35,
            cg_to_rear_m: 1.35,
            track_m: 1.6,
            cg_height_m: 0.52,
            gravity: 9.81,
            max_steer_rad: 0.62,
            brake_torque_nm: 2800.0,
            front_brake_share: 0.62,
            drag_cd_a: 0.68,
            tire: TireConfig::default(),
            suspension: SuspensionConfig::default(),
            drivetrain: DrivetrainConfig::default(),
            assists: Assists::default(),
            substep_hz: 120.0,
            ambient_temp_c: 25.0,
            optimal_tire_temp_c: 85.0,
        }
    }
}

pub struct Vehicle {
    pub cfg: VehicleConfig,
    pub position: Vec2,
    pub velocity: Vec2,
    pub heading_rad: f32,
    pub yaw_rate: f32,
    pub wheels: [WheelState; 4],
    pub drivetrain: Drivetrain,
    pub suspension: Suspension,
    /// Body-frame acceleration of the last substep (forward, left).
    pub last_accel: Vec2,
    pub steer_angle_rad: f32,
    pub sim_time_s: f64,
}

impl Vehicle {
    pub fn new(cfg: VehicleConfig) -> Self {
        let drivetrain = Drivetrain::new(&cfg.drivetrain);
        Vehicle {
            cfg,
            position: Vec2::ZERO,
            velocity: Vec2::ZERO,
            heading_rad: 0.0,
            yaw_rate: 0.0,
            wheels: [WheelState::default(); 4],
            drivetrain,
            suspension: Suspension::new(),
            last_accel: Vec2::ZERO,
            steer_angle_rad: 0.0,
            sim_time_s: 0.0,
        }
    }

    pub fn forward(&self) -> Vec2 {
        Vec2::new(self.heading_rad.cos(), self.heading_rad.sin())
    }
    pub fn left(&self) -> Vec2 {
        Vec2::new(-self.heading_rad.sin(), self.heading_rad.cos())
    }
    pub fn speed_m_s(&self) -> f32 {
        self.velocity.length()
    }
    pub fn forward_speed_m_s(&self) -> f32 {
        self.velocity.dot(self.forward())
    }
    pub fn set_all_surfaces(&mut self, s: Surface) {
        for w in self.wheels.iter_mut() {
            w.surface = s;
        }
    }

    fn wheel_local(&self, i: usize) -> (f32, f32) {
        let half_track = self.cfg.track_m * 0.5;
        match i {
            FL => (self.cfg.cg_to_front_m, half_track),
            FR => (self.cfg.cg_to_front_m, -half_track),
            RL => (-self.cfg.cg_to_rear_m, half_track),
            _ => (-self.cfg.cg_to_rear_m, -half_track),
        }
    }

    fn driven_omega_mean(&self) -> f32 {
        let idx: &[usize] = match self.cfg.drivetrain.layout {
            DriveLayout::FrontWheelDrive => &[FL, FR],
            DriveLayout::RearWheelDrive => &[RL, RR],
            DriveLayout::AllWheelDrive => &[FL, FR, RL, RR],
        };
        idx.iter().map(|&i| self.wheels[i].omega_rad_s).sum::<f32>() / idx.len() as f32
    }

    fn worst_driven_kappa(&self) -> f32 {
        let idx: &[usize] = match self.cfg.drivetrain.layout {
            DriveLayout::FrontWheelDrive => &[FL, FR],
            DriveLayout::RearWheelDrive => &[RL, RR],
            DriveLayout::AllWheelDrive => &[FL, FR, RL, RR],
        };
        idx.iter()
            .map(|&i| self.wheels[i].slip_ratio)
            .fold(0.0f32, f32::max)
    }

    /// Advance by `dt` seconds, split into fixed substeps.
    pub fn step(&mut self, dt: f32, input: DriverInput) {
        if dt <= 0.0 {
            return;
        }
        let n = ((dt * self.cfg.substep_hz).ceil() as usize).max(1);
        let h = dt / n as f32;
        for _ in 0..n {
            self.substep(h, input);
        }
        self.sim_time_s += dt as f64;
    }

    fn substep(&mut self, dt: f32, input: DriverInput) {
        let cfg = self.cfg.clone();
        let fwd = self.forward();
        let left = self.left();
        let speed = self.speed_m_s();

        // Steering: speed-sensitive lock + auto-countersteer.
        let max_steer = cfg.max_steer_rad / (1.0 + speed * 0.045);
        let rear_alpha = (self.wheels[RL].slip_angle_rad + self.wheels[RR].slip_angle_rad) * 0.5;
        let counter = cfg.assists.countersteer_rad(rear_alpha, max_steer);
        self.steer_angle_rad = clamp(input.steer, -1.0, 1.0) * max_steer + counter;

        // Loads from previous acceleration (dive/squat, lateral).
        let loads = self.suspension.wheel_loads(
            &LoadInputs {
                mass_kg: cfg.mass_kg,
                gravity: cfg.gravity,
                cg_to_front_m: cfg.cg_to_front_m,
                cg_to_rear_m: cfg.cg_to_rear_m,
                track_m: cfg.track_m,
                cg_height_m: cfg.cg_height_m,
                accel_forward: self.last_accel.x,
                accel_left: self.last_accel.y,
            },
            &cfg.suspension,
        );
        self.suspension.update(&loads, &cfg.suspension, dt);

        // Drivetrain with TCS throttle cut.
        let tcs_scale = cfg.assists.tcs_throttle_scale(self.worst_driven_kappa());
        let throttle = clamp(input.throttle, 0.0, 1.0) * tcs_scale;
        let driven_omega = self.driven_omega_mean();
        let mut total_torque = self.drivetrain.step(
            &cfg.drivetrain,
            throttle,
            driven_omega,
            cfg.tire.radius_m,
            dt,
        );
        if input.reverse {
            total_torque = -total_torque.abs();
        }
        let omegas = [
            self.wheels[0].omega_rad_s,
            self.wheels[1].omega_rad_s,
            self.wheels[2].omega_rad_s,
            self.wheels[3].omega_rad_s,
        ];
        let drive_torque = self
            .drivetrain
            .split_torque(&cfg.drivetrain, total_torque, &omegas);

        let mut force = Vec2::ZERO;
        let mut yaw_moment = 0.0f32;

        for i in 0..4 {
            let (a, b) = self.wheel_local(i);
            let r = fwd.scale(a) + left.scale(b);
            let wheel_vel = self.velocity + (left.scale(a) - fwd.scale(b)).scale(self.yaw_rate);
            let steer = if i == FL || i == FR {
                self.steer_angle_rad
            } else {
                0.0
            };
            let wf = fwd.scale(steer.cos()) + left.scale(steer.sin());
            let wl = fwd.scale(-steer.sin()) + left.scale(steer.cos());
            let v_long = wheel_vel.dot(wf);
            let v_lat = wheel_vel.dot(wl);

            let w = &mut self.wheels[i];
            w.load_n = loads[i];
            // Slip ratio with the bounded denominator variant
            // (max of road speed and tread speed): stays in -1..1
            // and does not explode at launch / lock-up.
            let tread_speed = w.omega_rad_s * cfg.tire.radius_m;
            let kappa = (tread_speed - v_long)
                / v_long.abs().max(tread_speed.abs()).max(6.0);
            let alpha = v_lat.atan2(v_long.abs().max(1.0));
            w.slip_ratio = kappa;
            w.slip_angle_rad = alpha;

            let props = w.surface.props();
            let mu = props.mu
                * temperature_grip_factor(w.temp_c, cfg.optimal_tire_temp_c)
                * wear_grip_factor(w.wear);
            // Patch twist grows with yaw rate.
            let alpha_spread = clamp(self.yaw_rate * 0.02, -0.05, 0.05);
            let (mut fx, fy) = patch_force(&cfg.tire, kappa, alpha, alpha_spread, loads[i], mu);

            // Rolling resistance + loose-surface drag oppose travel.
            let resist = props.rolling_resistance * loads[i]
                + props.loose_drag * v_long.abs();
            fx -= resist * (v_long / v_long.abs().max(0.5)).clamp(-1.0, 1.0);

            w.force_long_n = fx;
            w.force_lat_n = fy;
            // Tire relaxation: applied force lags the curve force.
            let tau = 0.35 / v_long.abs().max(5.0);
            let blend = clamp(dt / tau, 0.0, 1.0);
            w.applied_long_n += (fx - w.applied_long_n) * blend;
            w.applied_lat_n += (fy - w.applied_lat_n) * blend;
            let fx = w.applied_long_n;
            let fy = w.applied_lat_n;
            let f_world = wf.scale(fx) + wl.scale(fy);
            force = force + f_world;
            yaw_moment += r.x * f_world.y - r.y * f_world.x;

            // Wheel spin dynamics.
            let brake_share = if i == FL || i == FR {
                cfg.front_brake_share * 0.5
            } else {
                (1.0 - cfg.front_brake_share) * 0.5
            };
            let mut brake_torque =
                clamp(input.brake, 0.0, 1.0) * cfg.brake_torque_nm * brake_share * 2.0;
            brake_torque *= cfg.assists.abs_brake_scale(kappa, v_long);
            let driver_brake_torque = brake_torque;
            if throttle > 0.02 {
                brake_torque += cfg.assists.tcs_brake_torque(kappa);
            }
            if input.handbrake && (i == RL || i == RR) {
                brake_torque += cfg.brake_torque_nm * 0.9;
            }
            let brake_sign = if w.omega_rad_s.abs() > 0.05 {
                w.omega_rad_s.signum()
            } else {
                v_long.signum()
            };
            let net_torque = drive_torque[i] - brake_torque * brake_sign - fx * cfg.tire.radius_m;
            let prev_omega = w.omega_rad_s;
            // Semi-implicit wheel spin: the tire force stiffens the
            // wheel equation (dfx/domega is large near zero slip),
            // so fold the linearised tire slope into the effective
            // inertia instead of oscillating at 120 Hz.
            let eps = 0.01f32;
            let slope = (crate::tire::pacejka(kappa + eps, cfg.tire.b_long, cfg.tire.c_long, cfg.tire.e_long)
                - crate::tire::pacejka(kappa - eps, cfg.tire.b_long, cfg.tire.c_long, cfg.tire.e_long))
                / (2.0 * eps)
                * mu
                * loads[i];
            let denom = v_long.abs().max(tread_speed.abs()).max(6.0);
            let dfx_domega = slope * cfg.tire.radius_m / denom;
            let eff_inertia = cfg.tire.inertia_kg_m2
                + dt * cfg.tire.radius_m * dfx_domega.max(0.0);
            w.omega_rad_s += net_torque / eff_inertia * dt;
            // Brakes alone cannot spin a stopped wheel backwards.
            if driver_brake_torque > 0.0
                && drive_torque[i].abs() < driver_brake_torque
                && prev_omega.signum() != w.omega_rad_s.signum()
            {
                w.omega_rad_s = 0.0;
            }

            // Tire temperature + wear from slip power.
            let slip_power = (fx * (w.omega_rad_s * cfg.tire.radius_m - v_long)).abs()
                + (fy * v_lat).abs();
            let heating = slip_power * 0.000_18 * props.heat_rate;
            let cooling = (w.temp_c - cfg.ambient_temp_c) * 0.01;
            w.temp_c += (heating - cooling) * dt;
            w.temp_c = clamp(w.temp_c, cfg.ambient_temp_c, 160.0);
            w.wear = clamp(
                w.wear + (kappa.abs() + alpha.abs()) * slip_power * 1e-10 * props.wear_rate,
                0.0,
                1.0,
            );
        }

        // Aero drag + stability assist moment.
        let drag = self.velocity.scale(-0.5 * 1.225 * cfg.drag_cd_a * speed);
        force = force + drag;
        yaw_moment += cfg.assists.stability_yaw_moment(
            self.steer_angle_rad,
            self.forward_speed_m_s(),
            cfg.cg_to_front_m + cfg.cg_to_rear_m,
            self.yaw_rate,
        );

        let accel = force.scale(1.0 / cfg.mass_kg);
        self.last_accel = Vec2::new(accel.dot(fwd), accel.dot(left));
        self.velocity = self.velocity + accel.scale(dt);
        self.position = self.position + self.velocity.scale(dt);
        self.yaw_rate += yaw_moment / cfg.yaw_inertia_kg_m2 * dt;
        // Mild yaw damping keeps the simcade model settled.
        self.yaw_rate *= 1.0 - 0.25 * dt;
        self.heading_rad += self.yaw_rate * dt;
    }
}
