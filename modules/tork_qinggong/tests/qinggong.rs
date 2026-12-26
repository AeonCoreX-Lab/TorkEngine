use tork_qinggong::{
    gravity_scale_at, Event, GravityZone, Qinggong, QinggongConfig, Stamina, StepInput,
    TraversalState, Vec3, WallSide,
};

const DT: f32 = 1.0 / 60.0;

fn make() -> Qinggong {
    Qinggong::new(QinggongConfig::default(), Stamina::new(100.0, 25.0, 0.8))
}

fn airborne_input() -> StepInput {
    StepInput::default()
}

#[test]
fn water_skim_above_threshold_emits_ripples() {
    let mut q = make();
    q.set_velocity(Vec3::new(10.0, -1.0, 0.0));
    let input = StepInput { on_water: true, ..airborne_input() };
    let mut ripples = 0;
    let mut started = false;
    for _ in 0..60 {
        let out = q.step(DT, input, &[]);
        assert_eq!(out.state, TraversalState::WaterSkim);
        assert!(out.velocity.y >= -0.001, "skimming must not sink");
        ripples += out.events.iter().filter(|e| **e == Event::Ripple).count();
        started |= out.events.contains(&Event::WaterSkimStarted);
    }
    assert!(started);
    assert!(ripples >= 3, "expected periodic ripples, got {ripples}");
}

#[test]
fn water_skim_below_threshold_sinks() {
    let mut q = make();
    q.set_velocity(Vec3::new(4.0, 0.0, 0.0)); // below skim_min_speed 7
    let input = StepInput { on_water: true, ..airborne_input() };
    let out = q.step(DT, input, &[]);
    assert_eq!(out.state, TraversalState::Airborne);
    assert!(out.events.contains(&Event::Sank));
    assert!(out.velocity.y < 0.0, "gravity should pull the character under");
}

#[test]
fn wall_run_starts_drains_and_ends_on_exhaustion() {
    let mut q = Qinggong::new(
        QinggongConfig::default(),
        Stamina::new(10.0, 25.0, 0.8), // small pool: ~0.55s of wall-run
    );
    q.set_velocity(Vec3::new(9.0, 0.0, 0.0));
    let input = StepInput { wall: Some(WallSide::Left), ..airborne_input() };
    let out = q.step(DT, input, &[]);
    assert_eq!(out.state, TraversalState::WallRun(WallSide::Left));
    assert!(out.events.contains(&Event::WallRunStarted(WallSide::Left)));
    // Reduced gravity: falls much slower than free fall.
    let mut ended = false;
    for _ in 0..240 {
        // Keep horizontal speed up as the character body would.
        let mut v = q.velocity();
        v.x = 9.0;
        q.set_velocity(v);
        let out = q.step(DT, input, &[]);
        if out.events.contains(&Event::WallRunEnded) {
            ended = true;
            assert_eq!(out.state, TraversalState::Airborne);
            break;
        }
    }
    assert!(ended, "wall-run must end when stamina runs out");
    assert!(q.stamina.is_exhausted());
}

#[test]
fn wall_run_needs_minimum_speed() {
    let mut q = make();
    q.set_velocity(Vec3::new(3.0, 0.0, 0.0)); // below wall_run_min_speed 6
    let input = StepInput { wall: Some(WallSide::Right), ..airborne_input() };
    let out = q.step(DT, input, &[]);
    assert_eq!(out.state, TraversalState::Airborne);
}

#[test]
fn dash_charges_consume_deny_and_refill_on_ground() {
    let mut q = make();
    q.set_velocity(Vec3::new(0.0, -5.0, 0.0));
    let dash = StepInput {
        want_dash: true,
        dash_direction: Vec3::new(1.0, 0.0, 0.0),
        ..airborne_input()
    };
    let out = q.step(DT, dash, &[]);
    assert_eq!(out.state, TraversalState::Dash);
    assert!(out.events.contains(&Event::DashUsed { charges_left: 1 }));
    assert!((out.velocity.x - 18.0).abs() < 0.01);
    assert_eq!(out.gravity_scale, 0.0, "gravity suspended during dash");

    // Burn the second charge after the first dash ends, then a
    // third attempt is denied.
    for _ in 0..30 {
        q.step(DT, airborne_input(), &[]);
    }
    let out = q.step(DT, dash, &[]);
    assert!(out.events.contains(&Event::DashUsed { charges_left: 0 }));
    for _ in 0..30 {
        q.step(DT, airborne_input(), &[]);
    }
    let out = q.step(DT, dash, &[]);
    assert!(out.events.contains(&Event::DashDenied));

    // Landing refills charges.
    let ground = StepInput { grounded: true, ..airborne_input() };
    q.step(DT, ground, &[]);
    assert_eq!(q.dash_charges(), 2);
}

#[test]
fn glide_caps_fall_speed_and_costs_stamina() {
    let mut q = make();
    q.set_velocity(Vec3::new(8.0, -20.0, 0.0));
    let input = StepInput { want_glide: true, ..airborne_input() };
    let before = q.stamina.current;
    for _ in 0..60 {
        let out = q.step(DT, input, &[]);
        assert_eq!(out.state, TraversalState::Glide);
        assert!(
            out.velocity.y >= -2.5 - 0.001,
            "fall speed not capped: {}",
            out.velocity.y
        );
    }
    assert!(q.stamina.current < before, "glide must drain stamina");
}

#[test]
fn gravity_zone_scales_fall_and_strongest_wins() {
    let mild = GravityZone::new(Vec3::ZERO, 10.0, 0.6);
    let strong = GravityZone::new(Vec3::ZERO, 5.0, 0.2);
    let heavy = GravityZone::new(Vec3::new(100.0, 0.0, 0.0), 5.0, 2.0);
    assert_eq!(gravity_scale_at(&[mild, strong], Vec3::ZERO), 0.2);
    assert_eq!(gravity_scale_at(&[mild, strong], Vec3::new(8.0, 0.0, 0.0)), 0.6);
    assert_eq!(gravity_scale_at(&[mild, strong], Vec3::new(50.0, 0.0, 0.0)), 1.0);
    assert_eq!(gravity_scale_at(&[heavy], Vec3::new(100.0, 0.0, 0.0)), 2.0);

    // In the light zone the character falls slower.
    let mut q = make();
    q.set_velocity(Vec3::ZERO);
    let input = StepInput { position: Vec3::ZERO, ..airborne_input() };
    let out = q.step(0.5, input, &[strong]);
    assert!((out.gravity_scale - 0.2).abs() < 1e-6);
    assert!(out.velocity.y > -3.0, "light gravity: vy {}", out.velocity.y);
}

#[test]
fn stamina_regen_waits_for_delay_and_ground() {
    let mut s = Stamina::new(100.0, 25.0, 0.8);
    assert!(s.try_spend(40.0));
    assert_eq!(s.current, 60.0);
    // During the delay: no regen even when allowed.
    s.tick(0.5, true);
    assert_eq!(s.current, 60.0);
    // After the delay, regen runs.
    s.tick(0.5, true);
    assert!(s.current > 60.0);
    // Not allowed (mid-air): no regen regardless of delay.
    let before = s.current;
    s.tick(2.0, false);
    assert_eq!(s.current, before);
    // Overspend is refused without partial drain.
    assert!(!s.try_spend(1000.0));
    assert_eq!(s.current, before);
}

#[test]
fn grounded_clears_fall_and_state() {
    let mut q = make();
    q.set_velocity(Vec3::new(5.0, -15.0, 0.0));
    let input = StepInput { grounded: true, ..airborne_input() };
    let out = q.step(DT, input, &[]);
    assert_eq!(out.state, TraversalState::Grounded);
    assert!(out.velocity.y >= -0.5, "landing should kill fall speed");
}
