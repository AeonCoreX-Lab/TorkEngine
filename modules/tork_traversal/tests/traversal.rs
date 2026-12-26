use tork_traversal::*;

fn hit(x: f32, y: f32, z: f32, nx: f32, ny: f32, nz: f32, d: f32) -> RayHit {
    RayHit { point: Vec3::new(x, y, z), normal: Vec3::new(nx, ny, nz), distance: d }
}

#[test]
fn vault_accepts_low_obstacle_rejects_tall_and_far() {
    let cfg = ParkourConfig::default();
    let feet = Vec3::ZERO;
    let facing = Vec3::new(0.0, 0.0, 1.0);
    let face = hit(0.0, 0.5, 0.8, 0.0, 0.0, -1.0, 0.8);
    let top = hit(0.0, 0.9, 1.0, 0.0, 1.0, 0.0, 1.0);
    let (over, to) = vault_target(&cfg, feet, facing, Some(face), Some(top)).unwrap();
    assert!((over.y - 0.9).abs() < 1e-6);
    assert!(to.z > over.z, "landing beyond the obstacle");
    // Too tall: that is a ledge/climb, not a vault.
    let tall_top = hit(0.0, 2.0, 1.0, 0.0, 1.0, 0.0, 1.0);
    assert!(vault_target(&cfg, feet, facing, Some(face), Some(tall_top)).is_none());
    // Too far away.
    let far_face = hit(0.0, 0.5, 3.0, 0.0, 0.0, -1.0, 3.0);
    assert!(vault_target(&cfg, feet, facing, Some(far_face), Some(top)).is_none());
    // Face pointing away (backface / wall behind us).
    let away = hit(0.0, 0.5, 0.8, 0.0, 0.0, 1.0, 0.8);
    assert!(vault_target(&cfg, feet, facing, Some(away), Some(top)).is_none());
    assert!(vault_target(&cfg, feet, facing, None, Some(top)).is_none());
}

#[test]
fn vault_arc_clears_obstacle_and_lands() {
    let from = Vec3::ZERO;
    let over = Vec3::new(0.0, 0.9, 1.0);
    let to = Vec3::new(0.0, 0.0, 1.7);
    assert!((ParkourMachine::vault_position(from, over, to, 0.0).y).abs() < 1e-6);
    assert!(ParkourMachine::vault_position(from, over, to, 0.5).y > over.y);
    assert!((ParkourMachine::vault_position(from, over, to, 1.0).z - 1.7).abs() < 1e-6);
}

#[test]
fn ledge_grab_window() {
    let cfg = ParkourConfig::default();
    let facing = Vec3::new(0.0, 0.0, 1.0);
    let face = hit(0.0, 1.8, 0.6, 0.0, 0.0, -1.0, 0.6);
    let top = hit(0.0, 2.1, 0.8, 0.0, 1.0, 0.0, 0.8);
    let hand = ledge_grab_point(&cfg, Vec3::ZERO, facing, Some(face), Some(top)).unwrap();
    assert!((hand.y - 2.1).abs() < 1e-6);
    // Too low to hang from / too high to reach.
    let low = hit(0.0, 0.8, 0.8, 0.0, 1.0, 0.0, 0.8);
    assert!(ledge_grab_point(&cfg, Vec3::ZERO, facing, Some(face), Some(low)).is_none());
    let high = hit(0.0, 3.5, 0.8, 0.0, 1.0, 0.0, 0.8);
    assert!(ledge_grab_point(&cfg, Vec3::ZERO, facing, Some(face), Some(high)).is_none());
}

#[test]
fn wall_run_needs_speed_and_vertical_wall() {
    let cfg = ParkourConfig::default();
    let wall = hit(0.6, 1.0, 0.0, -1.0, 0.0, 0.0, 0.6);
    let mut input = ParkourInput {
        velocity: Vec3::new(0.0, 0.0, 6.0),
        right_wall_hit: Some(wall),
        ..Default::default()
    };
    assert_eq!(wall_run_side(&cfg, &input), Some(WallSide::Right));
    input.velocity = Vec3::new(0.0, 0.0, 2.0); // too slow
    assert_eq!(wall_run_side(&cfg, &input), None);
    input.velocity = Vec3::new(0.0, 0.0, 6.0);
    input.right_wall_hit = Some(hit(0.6, 1.0, 0.0, 0.0, 1.0, 0.0, 0.6)); // floor, not wall
    assert_eq!(wall_run_side(&cfg, &input), None);
    // Both walls: closer one wins.
    input.left_wall_hit = Some(hit(-0.4, 1.0, 0.0, 1.0, 0.0, 0.0, 0.4));
    input.right_wall_hit = Some(wall);
    assert_eq!(wall_run_side(&cfg, &input), Some(WallSide::Left));
}

#[test]
fn machine_transitions_vault_wallrun_ledge() {
    let cfg = ParkourConfig::default();
    let mut m = ParkourMachine::new(cfg);
    // Running into a vaultable obstacle starts a vault, then ends.
    let input = ParkourInput {
        grounded: true,
        velocity: Vec3::new(0.0, 0.0, 5.0),
        facing: Vec3::new(0.0, 0.0, 1.0),
        forward_hit: Some(hit(0.0, 0.5, 0.8, 0.0, 0.0, -1.0, 0.8)),
        top_hit: Some(hit(0.0, 0.9, 1.0, 0.0, 1.0, 0.0, 1.0)),
        ..Default::default()
    };
    assert!(matches!(m.update(1.0 / 60.0, Vec3::ZERO, &input), TraversalState::Vaulting { .. }));
    let idle = ParkourInput { grounded: true, ..Default::default() };
    let mut state = m.state;
    for _ in 0..60 {
        state = m.update(1.0 / 60.0, Vec3::ZERO, &idle);
    }
    assert_eq!(state, TraversalState::Grounded);
    // Airborne next to a wall at speed -> wall-run; jump exits.
    let air = ParkourInput {
        grounded: false,
        velocity: Vec3::new(0.0, 0.0, 6.0),
        facing: Vec3::new(0.0, 0.0, 1.0),
        right_wall_hit: Some(hit(0.6, 1.0, 0.0, -1.0, 0.0, 0.0, 0.6)),
        ..Default::default()
    };
    assert!(matches!(m.update(1.0 / 60.0, Vec3::ZERO, &air), TraversalState::WallRun { .. }));
    let jump = ParkourInput { jump_pressed: true, ..air };
    assert_eq!(m.update(1.0 / 60.0, Vec3::ZERO, &jump), TraversalState::Airborne);
    // Airborne facing a ledge -> hang; drop exits.
    let ledge = ParkourInput {
        grounded: false,
        velocity: Vec3::new(0.0, -1.0, 1.0),
        facing: Vec3::new(0.0, 0.0, 1.0),
        ledge_face_hit: Some(hit(0.0, 1.8, 0.6, 0.0, 0.0, -1.0, 0.6)),
        ledge_top_hit: Some(hit(0.0, 2.1, 0.8, 0.0, 1.0, 0.0, 0.8)),
        ..Default::default()
    };
    assert!(matches!(m.update(1.0 / 60.0, Vec3::ZERO, &ledge), TraversalState::LedgeHang { .. }));
    let drop = ParkourInput { drop_pressed: true, ..ledge };
    assert_eq!(m.update(1.0 / 60.0, Vec3::ZERO, &drop), TraversalState::Airborne);
}

#[test]
fn anchor_scoring_rejects_and_ranks() {
    let cfg = AnchorConfig::default();
    let pos = Vec3::ZERO;
    let facing = Vec3::new(0.0, 0.0, 1.0);
    let vel = Vec3::new(0.0, 0.0, 8.0);
    let mk = |id, x, y, z, occluded| AnchorCandidate {
        id,
        position: Vec3::new(x, y, z),
        normal: Vec3::UP,
        occluded,
        moving: false,
    };
    let ahead = mk(1, 0.0, 8.0, 15.0, false);
    let behind = mk(2, 0.0, 8.0, -15.0, false);
    let occluded = mk(3, 0.0, 8.0, 12.0, true);
    let too_far = mk(4, 0.0, 8.0, 100.0, false);
    let below = mk(5, 0.0, -2.0, 15.0, false);
    assert!(score_anchor(&cfg, pos, facing, vel, &ahead).is_some());
    for bad in [behind, occluded, too_far, below] {
        assert!(score_anchor(&cfg, pos, facing, vel, &bad).is_none(), "id {} must be rejected", bad.id);
    }
    // Dead-ahead at ideal height beats off-axis / wrong height.
    let off_axis = mk(6, 12.0, 2.0, 15.0, false);
    let (best, _) = find_best_anchor(&cfg, pos, facing, vel, &[off_axis, ahead, behind]).unwrap();
    assert_eq!(best, 1);
    assert!(find_best_anchor(&cfg, pos, facing, vel, &[behind, occluded]).is_none());
    // Momentum: moving toward an anchor scores it higher than
    // moving away from the same anchor.
    let toward = score_anchor(&cfg, pos, facing, vel, &ahead).unwrap();
    let away = score_anchor(&cfg, pos, facing, Vec3::new(0.0, 0.0, -8.0), &ahead).unwrap();
    assert!(toward > away);
}

#[test]
fn grapple_rope_constraint_and_momentum() {
    let cfg = SwingConfig::default();
    let mut s = GrappleSwing::attach(
        Vec3::new(0.0, 10.0, 0.0),
        Vec3::new(8.0, 4.0, 0.0),
        Vec3::ZERO,
    );
    let e0 = s.specific_energy(&cfg);
    let mut max_speed = 0.0f32;
    for _ in 0..240 {
        s.step(&cfg, 1.0 / 60.0, Vec3::ZERO, 0.0);
        assert!(s.position.sub(s.anchor).length() <= s.rope_length + 0.01);
        max_speed = max_speed.max(s.velocity.length());
    }
    // Falls through the bottom: gains real speed (pendulum, not spring).
    assert!(max_speed > 8.0, "max speed {max_speed}");
    // Energy roughly conserved (small integration loss allowed).
    let e1 = s.specific_energy(&cfg);
    assert!((e1 - e0).abs() < e0.abs() * 0.15 + 1.0, "e0 {e0} e1 {e1}");
}

#[test]
fn grapple_slack_rope_reel_and_release() {
    let cfg = SwingConfig::default();
    // Inside rope length: slack, gravity applies, rope does not pull.
    let mut s = GrappleSwing::attach(Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 8.0, 0.0), Vec3::ZERO);
    s.rope_length = 10.0;
    s.step(&cfg, 1.0 / 60.0, Vec3::ZERO, 0.0);
    assert!(!s.taut);
    assert!(s.velocity.y < 0.0);
    // Reeling in shortens the rope (clamped at min).
    let before = s.rope_length;
    for _ in 0..60 {
        s.step(&cfg, 1.0 / 60.0, Vec3::ZERO, -1.0);
    }
    assert!(s.rope_length < before);
    assert!(s.rope_length >= cfg.min_rope - 1e-6);
    // Release keeps velocity (boost applied).
    let boosted = SwingConfig { release_boost: 1.5, ..cfg };
    assert!((s.release_velocity(&boosted).length() - s.velocity.length() * 1.5).abs() < 1e-4);
    // Pumping adds energy compared with no input.
    let mut pumped = GrappleSwing::attach(Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO);
    let mut plain = pumped;
    for _ in 0..120 {
        pumped.step(&cfg, 1.0 / 60.0, Vec3::new(0.0, 0.0, 1.0), 0.0);
        plain.step(&cfg, 1.0 / 60.0, Vec3::ZERO, 0.0);
    }
    assert!(pumped.specific_energy(&cfg) > plain.specific_energy(&cfg));
}

#[test]
fn prop_socket_static_dynamic_held_cycle() {
    let mut prop = PropSocket::new(5.0);
    assert!(prop.is_static());
    // Weak tap does not wake it; strong impulse does.
    assert!(!prop.apply_impulse(Vec3::new(0.5, 0.0, 0.0)));
    assert!(prop.is_static());
    assert!(prop.apply_impulse(Vec3::new(20.0, 0.0, 0.0)));
    assert!(matches!(prop.state, PropState::Dynamic { .. }));
    // Grab, impulses ignored while held, throw back to dynamic.
    assert!(prop.grab(7));
    assert!(prop.is_held_by(7));
    assert!(!prop.grab(8), "already held");
    assert!(!prop.apply_impulse(Vec3::new(100.0, 0.0, 0.0)));
    assert!(prop.release(Vec3::new(0.0, 3.0, 8.0)));
    assert!(matches!(prop.state, PropState::Dynamic { .. }));
    // Settles back to static only after slow+grounded for settle_time.
    assert!(!prop.update(0.1, Vec3::new(0.05, 0.0, 0.0), true));
    let mut settled = false;
    for _ in 0..20 {
        settled = prop.update(0.1, Vec3::new(0.05, 0.0, 0.0), true) || settled;
    }
    assert!(settled && prop.is_static());
}

#[test]
fn prop_socket_mass_and_catch_limits() {
    let mut heavy = PropSocket::new(100.0);
    assert!(!heavy.grab(1), "too heavy to hold");
    assert!(heavy.apply_impulse(Vec3::new(500.0, 0.0, 0.0)), "but it can be dynamic");
    let mut fast = PropSocket::new(2.0);
    assert!(fast.apply_impulse(Vec3::new(40.0, 0.0, 0.0))); // 20 m/s
    assert!(!fast.grab(1), "too fast to catch");
    // Airborne slow prop does not settle.
    let mut falling = PropSocket::new(2.0);
    assert!(falling.grab(1));
    assert!(falling.release(Vec3::ZERO));
    for _ in 0..30 {
        assert!(!falling.update(0.1, Vec3::ZERO, false));
    }
    assert!(!falling.is_static());
}
