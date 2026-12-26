use tork_crash::deform::{DeformableBody, Vec3};
use tork_crash::joint::{BreakableJoint, JointState};
use tork_crash::zones::{DamageZone, DamageZones, ZoneState};

fn panel() -> DeformableBody {
    // Row of vertices along X at 0.5 m spacing.
    let verts: Vec<Vec3> = (0..9).map(|i| Vec3::new(i as f32 * 0.5, 0.0, 0.0)).collect();
    DeformableBody::new(verts, 0.4, 0.0)
}

#[test]
fn impact_dents_near_vertices_more_than_far() {
    let mut body = panel();
    let report = body.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 0.3);
    assert!(report.affected > 0);
    let centre = body.vertices[4].offset.length(); // x = 2.0
    let edge = body.vertices[6].offset.length(); // x = 3.0
    assert!(centre > edge && edge > 0.0, "centre {centre} edge {edge}");
    // Outside the radius: untouched.
    assert_eq!(body.vertices[0].offset, Vec3::ZERO);
    assert_eq!(body.vertices[8].offset, Vec3::ZERO);
    // Dent direction follows the impact direction.
    assert!(body.vertices[4].offset.y < 0.0);
}

#[test]
fn dents_accumulate_permanently_and_clamp() {
    let mut body = panel();
    body.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 0.2);
    let after_one = body.vertices[4].offset.length();
    body.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 0.2);
    let after_two = body.vertices[4].offset.length();
    assert!(after_two > after_one, "dents must accumulate");
    // Huge impact cannot exceed the clamp.
    body.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 10.0);
    assert!(body.vertices[4].offset.length() <= 0.4 + 1e-6);
}

#[test]
fn stiffness_scales_depth_and_repair_restores() {
    let mut soft = panel();
    let mut stiff = DeformableBody::new(
        (0..9).map(|i| Vec3::new(i as f32 * 0.5, 0.0, 0.0)).collect(),
        0.4,
        0.5,
    );
    soft.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 0.3);
    stiff.apply_impact(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, -1.0, 0.0), 1.5, 0.3);
    assert!(stiff.total_dent() < soft.total_dent());
    soft.repair(0.5);
    let half = soft.total_dent();
    soft.repair(1.0);
    assert_eq!(soft.total_dent(), 0.0);
    assert!(half > 0.0);
}

#[test]
fn joint_breaks_instantly_over_limit() {
    let mut joint = BreakableJoint::new(10_000.0, 500.0);
    assert_eq!(joint.apply_load(5_000.0, 0.0, 0.016), JointState::Intact);
    assert_eq!(joint.apply_load(10_000.0, 0.0, 0.016), JointState::Broken);
    assert!(joint.is_broken());
    assert_eq!(joint.remaining_strength(), 0.0);
    joint.reset();
    assert!(!joint.is_broken());
}

#[test]
fn joint_fatigue_accumulates_then_fails() {
    let mut joint = BreakableJoint::new(10_000.0, 500.0);
    // Stress ratio 0.9: above the 0.7 yield, below instant failure.
    let state = joint.apply_load(9_000.0, 0.0, 1.0);
    assert_eq!(state, JointState::Fatiguing);
    assert!(joint.damage() > 0.0 && !joint.is_broken());
    // Sustained load eventually breaks it.
    let mut broke = false;
    for _ in 0..100 {
        if joint.apply_load(9_000.0, 0.0, 1.0) == JointState::Broken {
            broke = true;
            break;
        }
    }
    assert!(broke);
    // Combined force+torque can exceed the limit together.
    let mut joint2 = BreakableJoint::new(10_000.0, 500.0);
    assert!(joint2.stress_ratio(8_000.0, 400.0) > 1.0);
    assert_eq!(joint2.apply_load(8_000.0, 400.0, 0.016), JointState::Broken);
}

#[test]
fn zones_take_falloff_damage_and_change_state() {
    let mut zones = DamageZones::new(vec![
        DamageZone::new("engine", Vec3::new(2.0, 0.0, 0.0), 0.8, 100.0),
        DamageZone::new("fuel", Vec3::new(-2.0, 0.0, 0.0), 0.6, 60.0),
    ]);
    assert_eq!(zones.integrity(), 1.0);
    // Hit at the engine: engine takes the brunt, fuel is out of reach.
    let dealt = zones.apply_damage(Vec3::new(2.0, 0.0, 0.0), 0.5, 80.0);
    assert_eq!(dealt.len(), 1);
    assert_eq!(dealt[0].0, "engine");
    let engine = zones.zone("engine").unwrap();
    assert!(engine.health < 40.0);
    assert_eq!(engine.state(), ZoneState::Critical);
    assert_eq!(zones.zone("fuel").unwrap().state(), ZoneState::Intact);
    assert!(zones.integrity() < 1.0);
}

#[test]
fn zone_destroyed_and_repair() {
    let mut zones = DamageZones::new(vec![DamageZone::new(
        "cabin",
        Vec3::ZERO,
        1.0,
        50.0,
    )]);
    zones.apply_damage(Vec3::ZERO, 1.0, 10_000.0);
    assert_eq!(zones.zone("cabin").unwrap().state(), ZoneState::Destroyed);
    assert_eq!(zones.integrity(), 0.0);
    zones.repair_all();
    assert_eq!(zones.integrity(), 1.0);
    assert_eq!(zones.zone("cabin").unwrap().state(), ZoneState::Intact);
}

#[test]
fn degenerate_impacts_are_noops() {
    let mut body = panel();
    assert_eq!(
        body.apply_impact(Vec3::ZERO, Vec3::ZERO, 1.0, 0.3).affected,
        0
    );
    assert_eq!(
        body.apply_impact(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), 0.0, 0.3).affected,
        0
    );
    assert_eq!(body.total_dent(), 0.0);
}
