use tork_vehicle::drivetrain::{DiffKind, DriveLayout};
use tork_vehicle::tire::{combined_slip_force, pacejka, TireConfig};
use tork_vehicle::{Assists, DriverInput, Surface, Vehicle, VehicleConfig, FL, RL, RR};

fn drive(v: &mut Vehicle, secs: f32, input: DriverInput) {
    let steps = (secs * 60.0) as usize;
    for _ in 0..steps {
        v.step(1.0 / 60.0, input);
    }
}

#[test]
fn pacejka_curve_shape() {
    let cfg = TireConfig::default();
    assert_eq!(pacejka(0.0, cfg.b_long, cfg.c_long, cfg.e_long), 0.0);
    let small = pacejka(0.04, cfg.b_long, cfg.c_long, cfg.e_long);
    let peak = pacejka(0.13, cfg.b_long, cfg.c_long, cfg.e_long);
    let beyond = pacejka(0.6, cfg.b_long, cfg.c_long, cfg.e_long);
    assert!(peak > small && small > 0.0, "rises to peak: {small} {peak}");
    assert!(beyond < peak, "falls past peak: {beyond} vs {peak}");
    assert!(pacejka(-0.13, cfg.b_long, cfg.c_long, cfg.e_long) < 0.0);
}

#[test]
fn combined_slip_respects_friction_ellipse() {
    let cfg = TireConfig::default();
    let (fx, fy) = combined_slip_force(&cfg, 0.4, 0.35, 4000.0, 1.0);
    let mag = (fx * fx + fy * fy).sqrt();
    assert!(mag <= 4000.0 * cfg.peak + 1.0, "mag {mag}");
    // Pure longitudinal still produces strong force.
    let (fx_only, _) = combined_slip_force(&cfg, 0.13, 0.0, 4000.0, 1.0);
    assert!(fx_only > 3000.0);
}

#[test]
fn accelerates_brakes_and_shifts() {
    let mut v = Vehicle::new(VehicleConfig::default());
    drive(&mut v, 6.0, DriverInput { throttle: 1.0, ..Default::default() });
    assert!(v.forward_speed_m_s() > 25.0, "speed {}", v.forward_speed_m_s());
    assert!(v.drivetrain.gear >= 2, "gear {}", v.drivetrain.gear);
    assert!(v.drivetrain.boost > 0.3, "turbo boost {}", v.drivetrain.boost);
    drive(&mut v, 5.0, DriverInput { brake: 1.0, ..Default::default() });
    assert!(v.speed_m_s() < 1.0, "stopped, speed {}", v.speed_m_s());
}

#[test]
fn steering_turns_and_load_transfers() {
    let mut v = Vehicle::new(VehicleConfig::default());
    drive(&mut v, 4.0, DriverInput { throttle: 0.8, ..Default::default() });
    // Squat: rear load exceeds front under acceleration earlier;
    // check transfer function directly via loads while accelerating.
    let mut v2 = Vehicle::new(VehicleConfig::default());
    drive(&mut v2, 1.0, DriverInput { throttle: 1.0, ..Default::default() });
    let front = v2.wheels[FL].load_n;
    let rear = v2.wheels[RL].load_n;
    assert!(rear > front, "squat: rear {rear} front {front}");
    let heading0 = v.heading_rad;
    drive(&mut v, 2.0, DriverInput { throttle: 0.4, steer: 0.7, ..Default::default() });
    assert!(v.heading_rad > heading0 + 0.2, "turned left {}", v.heading_rad - heading0);
}

#[test]
fn ice_has_far_less_grip_than_asphalt() {
    let braking_distance = |surface: Surface| {
        let mut v = Vehicle::new(VehicleConfig::default());
        v.set_all_surfaces(surface);
        // Launch gently to a comparable speed, then brake.
        drive(&mut v, 8.0, DriverInput { throttle: 0.55, ..Default::default() });
        let start = v.position;
        let v0 = v.speed_m_s();
        drive(&mut v, 12.0, DriverInput { brake: 1.0, ..Default::default() });
        ((v.position - start).length(), v0)
    };
    let (asphalt, va) = braking_distance(Surface::Asphalt);
    let (ice, vi) = braking_distance(Surface::Ice);
    // Normalise by entry speed squared (distance ~ v^2 / 2a).
    let a_norm = asphalt / (va * va);
    let i_norm = ice / (vi * vi);
    assert!(i_norm > a_norm * 2.0, "ice {i_norm} asphalt {a_norm}");
}

#[test]
fn abs_prevents_full_lock() {
    let locked_fraction = |abs: bool| {
        let mut cfg = VehicleConfig::default();
        cfg.assists = Assists { abs, ..Assists::all_off() };
        let mut v = Vehicle::new(cfg);
        drive(&mut v, 5.0, DriverInput { throttle: 1.0, ..Default::default() });
        // Sample wheel lock during hard braking while still moving.
        let mut locked = 0;
        let mut samples = 0;
        for _ in 0..180 {
            v.step(1.0 / 60.0, DriverInput { brake: 1.0, ..Default::default() });
            if v.speed_m_s() > 8.0 {
                samples += 1;
                if v.wheels[FL].omega_rad_s.abs() < 1.0 {
                    locked += 1;
                }
            }
        }
        locked as f32 / samples.max(1) as f32
    };
    assert!(locked_fraction(true) < locked_fraction(false));
}

#[test]
fn tcs_limits_wheelspin() {
    let max_kappa = |tcs: bool| {
        let mut cfg = VehicleConfig::default();
        cfg.assists = Assists { tcs, ..Assists::all_off() };
        cfg.drivetrain.layout = DriveLayout::RearWheelDrive;
        let mut v = Vehicle::new(cfg);
        v.set_all_surfaces(Surface::WetAsphalt);
        let mut worst = 0.0f32;
        for _ in 0..240 {
            v.step(1.0 / 60.0, DriverInput { throttle: 1.0, ..Default::default() });
            worst = worst.max(v.wheels[RR].slip_ratio);
        }
        worst
    };
    assert!(max_kappa(true) < max_kappa(false), "tcs on {} off {}", max_kappa(true), max_kappa(false));
}

#[test]
fn lsd_beats_open_diff_on_split_grip() {
    let distance = |diff: DiffKind| {
        let mut cfg = VehicleConfig::default();
        cfg.drivetrain.diff = diff;
        cfg.drivetrain.layout = DriveLayout::RearWheelDrive;
        cfg.assists = Assists::all_off();
        let mut v = Vehicle::new(cfg);
        v.wheels[RL].surface = Surface::Ice;
        v.wheels[RR].surface = Surface::Asphalt;
        drive(&mut v, 4.0, DriverInput { throttle: 0.9, ..Default::default() });
        v.position.length()
    };
    assert!(distance(DiffKind::LimitedSlip) > distance(DiffKind::Open) * 1.15,
        "lsd {} open {}", distance(DiffKind::LimitedSlip), distance(DiffKind::Open));
}

#[test]
fn awd_launches_harder_than_rwd_on_wet() {
    let speed_after = |layout: DriveLayout| {
        let mut cfg = VehicleConfig::default();
        cfg.drivetrain.layout = layout;
        let mut v = Vehicle::new(cfg);
        v.set_all_surfaces(Surface::WetAsphalt);
        drive(&mut v, 3.0, DriverInput { throttle: 1.0, ..Default::default() });
        v.forward_speed_m_s()
    };
    assert!(speed_after(DriveLayout::AllWheelDrive) > speed_after(DriveLayout::RearWheelDrive));
}

#[test]
fn deterministic_same_inputs_same_state() {
    let run = || {
        let mut v = Vehicle::new(VehicleConfig::default());
        for i in 0..600 {
            let steer = ((i as f32) * 0.02).sin() * 0.6;
            v.step(1.0 / 60.0, DriverInput { throttle: 0.9, steer, ..Default::default() });
        }
        (v.position.x.to_bits(), v.position.y.to_bits(), v.heading_rad.to_bits())
    };
    assert_eq!(run(), run());
}

#[test]
fn tire_heats_and_wears_under_slip() {
    let mut cfg = VehicleConfig::default();
    cfg.assists = Assists::all_off();
    let mut v = Vehicle::new(cfg);
    let t0 = v.wheels[RR].temp_c;
    drive(&mut v, 6.0, DriverInput { throttle: 1.0, steer: 0.5, ..Default::default() });
    assert!(v.wheels[RR].temp_c > t0, "temp {} -> {}", t0, v.wheels[RR].temp_c);
    assert!(v.wheels[RR].wear > 0.0);
}
