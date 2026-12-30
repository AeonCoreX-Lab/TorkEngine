use tork_arsa::balance::{capture_point, evaluate, support_polygon, BalanceState};
use tork_arsa::rig::build_rig;
use tork_arsa::*;

fn standing() -> ArsaCharacter {
    ArsaCharacter::new(BodyProfile::default(), ArsaConfig::default(), Vec3::ZERO)
}

fn run(c: &mut ArsaCharacter, seconds: f32) {
    let steps = (seconds * 60.0) as u32;
    for _ in 0..steps {
        c.step(1.0 / 60.0);
    }
}

#[test]
fn rig_masses_sum_to_profile_and_scale() {
    let rig = build_rig(BodyProfile::default());
    let total: f32 = rig.iter().map(|s| s.mass).sum();
    assert!((total - 75.0).abs() < 0.01, "total {total}");
    let brute = build_rig(BodyProfile { height_m: 2.17, mass_kg: 135.0, muscle: 1.8 });
    let total: f32 = brute.iter().map(|s| s.mass).sum();
    assert!((total - 135.0).abs() < 0.01);
    // Taller + heavier + more muscle: thicker thigh, longer shin.
    assert!(brute[Bone::ThighL.index()].radius > rig[Bone::ThighL.index()].radius);
    assert!(brute[Bone::ShinL.index()].length > rig[Bone::ShinL.index()].length);
    // Clamping: absurd profile cannot make a degenerate rig.
    let clamped = build_rig(BodyProfile { height_m: 9.0, mass_kg: 1.0, muscle: 99.0 });
    assert!(clamped.iter().all(|s| s.mass > 0.0 && s.radius > 0.0));
}

#[test]
fn capture_point_moves_with_velocity() {
    let com = Vec3::new(0.0, 1.0, 0.0);
    let still = capture_point(com, Vec3::ZERO, 9.81);
    assert!(still.distance_xz(com) < 1e-6);
    let moving = capture_point(com, Vec3::new(1.0, 0.0, 0.0), 9.81);
    // sqrt(h/g) = 0.319 s -> capture point ~0.32 m ahead.
    assert!((moving.x - 0.319).abs() < 0.01, "cp x {}", moving.x);
}

#[test]
fn support_polygon_and_margin() {
    let feet = [
        Vec3::new(-0.1, 0.0, -0.1),
        Vec3::new(0.1, 0.0, -0.1),
        Vec3::new(0.1, 0.0, 0.15),
        Vec3::new(-0.1, 0.0, 0.15),
        Vec3::ZERO, // interior point must be dropped
    ];
    let poly = support_polygon(&feet);
    assert_eq!(poly.len(), 4);
    let inside = evaluate(Vec3::new(0.0, 1.0, 0.0), Vec3::ZERO, &feet, 9.81, 0.9, 1.0);
    assert_eq!(inside.state, BalanceState::Balanced);
    assert!(inside.margin > 0.0, "margin {}", inside.margin);
    let pushed = evaluate(
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(1.2, 0.0, 0.0),
        &feet,
        9.81,
        0.9,
        1.0,
    );
    assert_eq!(pushed.state, BalanceState::Staggering);
    assert!(pushed.margin < 0.0);
    assert!(pushed.step_target.x > 0.3);
    let airborne = evaluate(Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO, &[], 9.81, 0.9, 1.0);
    assert_eq!(airborne.state, BalanceState::Airborne);
}

#[test]
fn standing_character_stays_upright() {
    let mut c = standing();
    let (com0, _) = c.com();
    run(&mut c, 3.0);
    let (com, _) = c.com();
    assert!(com.y > com0.y * 0.8, "com fell: {} -> {}", com0.y, com.y);
    assert_eq!(c.state(), CharacterState::Standing);
}

#[test]
fn limp_character_collapses() {
    let mut c = standing();
    c.knock_out();
    // A perfectly symmetric statue needs a nudge; any real hit
    // provides one.
    c.apply_impulse(Bone::Chest, Vec3::new(0.0, 0.0, 25.0));
    run(&mut c, 3.0);
    let (com, _) = c.com();
    assert!(com.y < 0.45, "limp com should be on ground, {}", com.y);
    assert_eq!(c.state(), CharacterState::Unconscious);
}

#[test]
fn muscles_hold_more_than_limp() {
    let mut active = standing();
    let mut limp = standing();
    limp.knock_out();
    // Same shove to both.
    for c in [&mut active, &mut limp] {
        c.apply_impulse(Bone::Chest, Vec3::new(60.0, 0.0, 40.0));
        run(c, 2.0);
    }
    assert!(
        active.com().0.y > limp.com().0.y + 0.15,
        "active {} vs limp {}",
        active.com().0.y,
        limp.com().0.y
    );
}

#[test]
fn big_hit_knocks_down_then_recovers() {
    let mut c = standing();
    c.apply_impulse(Bone::Chest, Vec3::new(0.0, 0.0, 900.0));
    let mut saw_fallen = false;
    for _ in 0..(60 * 8) {
        c.step(1.0 / 60.0);
        if c.state() == CharacterState::Fallen {
            saw_fallen = true;
        }
    }
    assert!(saw_fallen, "900 N·s chest hit must knock down");
    // After floor delay + get-up it must at least attempt recovery
    // (Recovering/Standing/Staggering), not stay Fallen forever.
    assert_ne!(c.state(), CharacterState::Fallen, "state {:?}", c.state());
}

#[test]
fn knee_never_bends_backward() {
    let mut c = standing();
    // Force shin target far backward; hinge limit must hold.
    let back = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -2.5);
    for _ in 0..120 {
        c.set_target(Bone::ShinL, back);
        c.step(1.0 / 60.0);
    }
    let thigh = c.bone_quat(Bone::ThighL);
    let rel = thigh.conjugate().mul(c.bone_quat(Bone::ShinL));
    let flex = rel.to_rotation_vector().x;
    assert!(flex > -0.2, "knee flexed backward: {flex} rad");
}

#[test]
fn deterministic_same_inputs_same_outputs() {
    let mut a = standing();
    let mut b = standing();
    for c in [&mut a, &mut b] {
        c.apply_hit(Bone::UpperArmL, Vec3::new(30.0, 10.0, -50.0));
        run(c, 2.0);
    }
    for bone in [Bone::Pelvis, Bone::Head, Bone::HandL, Bone::FootR] {
        assert_eq!(a.bone_pos(bone), b.bone_pos(bone));
        assert_eq!(a.bone_quat(bone), b.bone_quat(bone));
    }
}

#[test]
fn obstacle_sphere_pushes_bodies_out() {
    let mut c = ArsaCharacter::new(
        BodyProfile::default(),
        ArsaConfig::default(),
        Vec3::new(0.0, 1.5, 0.0),
    );
    c.set_obstacles(vec![Obstacle::Sphere {
        center: Vec3::new(0.0, 0.4, 0.0),
        radius: 0.4,
    }]);
    run(&mut c, 2.0);
    // Pelvis must rest on/above the sphere, not sink through it.
    assert!(c.bone_pos(Bone::Pelvis).y > 0.55, "pelvis {}", c.bone_pos(Bone::Pelvis).y);
}

#[test]
fn motor_targets_for_host_mode() {
    let mut c = standing();
    let targets = c.motor_targets(1.0 / 60.0);
    assert_eq!(targets.len(), 17);
    assert!(targets.iter().all(|t| t.max_torque > 0.0));
    // Legs stronger than head.
    let leg = targets[Bone::ThighL.index()].max_torque;
    let head = targets[Bone::Head.index()].max_torque;
    assert!(leg > head * 3.0);
    c.knock_out();
    let limp = c.motor_targets(1.0 / 60.0);
    assert!(limp.iter().all(|t| t.max_torque == 0.0));
}

#[test]
fn wound_weakens_limb_and_reaches() {
    let mut c = standing();
    c.apply_hit(Bone::ForearmL, Vec3::new(5.0, 0.0, 0.0));
    let targets = c.motor_targets(1.0 / 60.0);
    let wounded = targets[Bone::ForearmL.index()].max_torque;
    let healthy = targets[Bone::ForearmR.index()].max_torque;
    assert!(wounded < healthy * 0.5, "{wounded} vs {healthy}");
}

#[test]
fn default_backend_is_arsa() {
    assert_eq!(DEFAULT_RAGDOLL_BACKEND, RagdollBackend::Arsa);
}
