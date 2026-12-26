use tork_combat::{
    deflect_velocity, Acupoint, AcupressureState, ChiConfig, ChiConstraint, ChiEvent,
    ParryOutcome, ParryWindow, TimeControl, Vec3,
};

#[test]
fn hit_stop_freezes_then_eases_back() {
    let mut time = TimeControl::new();
    assert_eq!(time.tick(0.016), 1.0);
    time.hit_stop(0.09);
    let frozen = time.tick(0.016);
    assert!(frozen <= 0.06, "hit-stop scale {frozen}");
    assert!(time.in_hit_stop());
    // Run past the freeze: scale recovers toward 1, not instantly.
    let mut scale = frozen;
    for _ in 0..8 {
        scale = time.tick(0.016);
    }
    assert!(!time.in_hit_stop());
    assert!(scale > frozen && scale < 1.0, "easing back: {scale}");
    for _ in 0..60 {
        scale = time.tick(0.016);
    }
    assert_eq!(scale, 1.0);
}

#[test]
fn hit_stop_wins_over_dilation_and_weaker_hit_does_not_shorten() {
    let mut time = TimeControl::new();
    time.dilate(0.35, 1.0);
    assert!((time.tick(0.016) - 0.35).abs() < 0.01);
    time.hit_stop(0.2);
    assert!(time.tick(0.016) <= 0.06, "hit-stop overrides dilation");
    // A weaker hit during the freeze must not shorten it.
    time.hit_stop(0.01);
    for _ in 0..6 {
        time.tick(0.016); // ~0.1s total
    }
    assert!(time.in_hit_stop(), "freeze was shortened by weaker hit");
    // After hit-stop ends, dilation is still running underneath.
    for _ in 0..10 {
        time.tick(0.016);
    }
    assert!(!time.in_hit_stop());
    assert!(time.in_dilation());
}

#[test]
fn parry_window_judges_perfect_normal_early_late() {
    let mut parry = ParryWindow::default();
    // No input at all: unopposed.
    assert_eq!(parry.judge_strike(), ParryOutcome::TooLate);

    assert!(parry.press());
    parry.tick(0.05); // inside perfect window (0.09)
    assert_eq!(parry.judge_strike(), ParryOutcome::Perfect);

    let mut parry = ParryWindow::default();
    assert!(parry.press());
    parry.tick(0.15); // past perfect, inside active (0.22)
    assert_eq!(parry.judge_strike(), ParryOutcome::Normal);

    let mut parry = ParryWindow::default();
    assert!(parry.press());
    parry.tick(0.4); // window over: pressed too early
    assert_eq!(parry.judge_strike(), ParryOutcome::TooEarly);
}

#[test]
fn parry_mashing_does_not_extend_window() {
    let mut parry = ParryWindow::default();
    assert!(parry.press());
    parry.tick(0.1);
    assert!(!parry.press(), "press during active/recovery is eaten");
    parry.tick(0.2);
    assert!(!parry.ready());
    parry.tick(0.3); // past active + recovery (0.22 + 0.35)
    assert!(parry.ready());
    assert!(parry.press());
}

#[test]
fn deflect_reflects_velocity_about_facing() {
    // Projectile flying -Z into a defender facing +Z.
    let incoming = Vec3::new(2.0, 0.0, -10.0);
    let deflected = deflect_velocity(incoming, Vec3::new(0.0, 0.0, 1.0), 1.0);
    assert!((deflected.x - 2.0).abs() < 1e-5);
    assert!((deflected.z - 10.0).abs() < 1e-5, "sent back: {deflected:?}");
    // Normal parry keeps only part of the speed.
    let soft = deflect_velocity(incoming, Vec3::new(0.0, 0.0, 1.0), 0.5);
    assert!((soft.length() - incoming.length() * 0.5).abs() < 1e-4);
}

#[test]
fn chi_hold_pulls_toward_point_and_compensates_gravity() {
    let mut chi = ChiConstraint::new(ChiConfig::default());
    assert_eq!(chi.grab(30.0), ChiEvent::Grabbed);
    let gravity = Vec3::new(0.0, -9.8, 0.0);
    // Body 1m left of hold point, stationary: force pulls +X and
    // pushes up against gravity.
    let (force, event) = chi.hold_force(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::ZERO,
        Vec3::new(1.0, 1.0, 0.0),
        gravity,
    );
    assert!(event.is_none());
    assert!(force.x > 0.0, "pulls toward hold point: {force:?}");
    assert!((force.y - 30.0 * 9.8).abs() < 1.0, "gravity compensated: {force:?}");
    // Body exactly at hold point, stationary: pure hover force.
    let (hover, _) = chi.hold_force(
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::ZERO,
        Vec3::new(1.0, 1.0, 0.0),
        gravity,
    );
    assert!(hover.x.abs() < 1e-4 && hover.y > 0.0);
}

#[test]
fn chi_refuses_too_heavy_and_breaks_when_overstretched() {
    let mut chi = ChiConstraint::new(ChiConfig::default());
    assert_eq!(chi.grab(500.0), ChiEvent::GrabRefusedTooHeavy);
    assert!(!chi.is_holding());

    assert_eq!(chi.grab(20.0), ChiEvent::Grabbed);
    // Dragged far beyond max_distance: hold breaks, force zero.
    let (force, event) = chi.hold_force(
        Vec3::ZERO,
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(0.0, -9.8, 0.0),
    );
    assert_eq!(event, Some(ChiEvent::Broke));
    assert_eq!(force, Vec3::ZERO);
    assert!(!chi.is_holding());
}

#[test]
fn chi_throw_scales_with_mass_and_releases() {
    let mut chi = ChiConstraint::new(ChiConfig::default());
    assert!(chi.throw(Vec3::new(1.0, 0.0, 0.0), 20.0).is_none(), "nothing held");

    chi.grab(20.0); // reference mass: full power
    let (velocity, event) = chi.throw(Vec3::new(1.0, 0.0, 0.0), 20.0).expect("held");
    assert_eq!(event, ChiEvent::Thrown);
    assert!((velocity.length() - 20.0).abs() < 0.01);
    assert!(!chi.is_holding());

    chi.grab(80.0); // heavy: leaves slower
    let (heavy_velocity, _) = chi.throw(Vec3::new(1.0, 0.0, 0.0), 20.0).expect("held");
    assert!(heavy_velocity.length() < velocity.length());
    assert!(heavy_velocity.length() > 5.0, "still a real throw");
}

#[test]
fn acupressure_effects_apply_combine_and_expire() {
    let mut state = AcupressureState::new();
    assert_eq!(state.modifiers().move_speed, 1.0);
    state.strike(Acupoint::LegMeridian);
    state.strike(Acupoint::QiGate);
    let m = state.modifiers();
    assert!((m.move_speed - 0.35).abs() < 1e-6);
    assert_eq!(m.chi_regen, 0.0, "qi gate sealed");
    assert_eq!(m.damage_dealt, 1.0, "other channels untouched");
    assert_eq!(state.active_count(), 2);

    // Leg meridian lasts 3s, qi gate 4s.
    let expired = state.tick(3.1);
    assert_eq!(expired, vec![Acupoint::LegMeridian]);
    assert_eq!(state.modifiers().move_speed, 1.0);
    assert!(state.is_active(Acupoint::QiGate));
    let expired = state.tick(1.0);
    assert_eq!(expired, vec![Acupoint::QiGate]);
    assert_eq!(state.active_count(), 0);
}

#[test]
fn acupressure_restrike_refreshes_without_stacking() {
    let mut state = AcupressureState::new();
    state.strike(Acupoint::ArmMeridian);
    state.tick(3.0); // 0.5s left of 3.5
    state.strike(Acupoint::ArmMeridian); // refresh to full
    assert_eq!(state.active_count(), 1, "no duplicate effect");
    assert!(
        (state.modifiers().damage_dealt - 0.55).abs() < 1e-6,
        "magnitude must not stack"
    );
    state.tick(3.0);
    assert!(state.is_active(Acupoint::ArmMeridian), "refresh extended it");
    state.clear();
    assert_eq!(state.active_count(), 0);
    assert_eq!(state.modifiers().damage_dealt, 1.0);
}
