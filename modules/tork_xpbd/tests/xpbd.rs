use tork_xpbd::builders::*;
use tork_xpbd::{SolverSettings, Vec3, XpbdWorld};

fn run(world: &mut XpbdWorld, seconds: f32) {
    let steps = (seconds * 60.0) as usize;
    for _ in 0..steps {
        world.step(1.0 / 60.0);
    }
}

#[test]
fn rope_hangs_and_keeps_length() {
    let mut w = XpbdWorld::new(SolverSettings::default());
    let ids = rope(&mut w, Vec3::new(0.0, 5.0, 0.0), Vec3::new(1.0, 0.0, 0.0),
                   20, 0.25, 0.1, COMPLIANCE_ROPE);
    w.pin(ids[0]);
    run(&mut w, 3.0);
    assert!(w.all_finite());
    // End hangs below anchor, total stretch small.
    let end = w.particles[*ids.last().unwrap()].pos;
    assert!(end.y < 1.5, "end y {}", end.y);
    assert!(w.max_constraint_error() < 0.02, "err {}", w.max_constraint_error());
}

#[test]
fn cable_stretches_more_than_chain() {
    let stretch = |compliance: f32| {
        let mut w = XpbdWorld::new(SolverSettings::default());
        let ids = rope(&mut w, Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, -1.0, 0.0),
                       10, 0.5, 1.0, compliance);
        w.pin(ids[0]);
        run(&mut w, 2.0);
        10.0 - w.particles[*ids.last().unwrap()].pos.y
    };
    let chain = stretch(COMPLIANCE_CHAIN);
    let cable = stretch(COMPLIANCE_CABLE);
    assert!(cable > chain + 0.05, "chain {chain} cable {cable}");
}

#[test]
fn flag_pinned_top_row_stays() {
    let mut w = XpbdWorld::new(SolverSettings::default());
    let ids = flag(&mut w, Vec3::new(0.0, 3.0, 0.0), 16, 10, 0.2, 0.05, COMPLIANCE_CLOTH);
    run(&mut w, 2.0);
    assert!(w.all_finite());
    for c in 0..16 {
        let p = w.particles[ids[c]].pos;
        assert!((p.y - 3.0).abs() < 1e-6);
    }
    assert!(w.max_constraint_error() < 0.05, "err {}", w.max_constraint_error());
}

#[test]
fn soft_body_box_settles_on_ground() {
    let mut settings = SolverSettings::default();
    settings.ground_y = Some(0.0);
    let mut w = XpbdWorld::new(settings);
    let ids = soft_body_box(&mut w, Vec3::new(0.0, 1.5, 0.0), 4, 4, 4, 0.25,
                            0.2, COMPLIANCE_SOFT);
    run(&mut w, 3.0);
    assert!(w.all_finite());
    let min_y = ids.iter().map(|&i| w.particles[i].pos.y).fold(f32::MAX, f32::min);
    let max_y = ids.iter().map(|&i| w.particles[i].pos.y).fold(f32::MIN, f32::max);
    assert!(min_y >= -0.01, "min_y {min_y}");
    // Box keeps most of its height (did not collapse flat).
    assert!(max_y > 0.4, "max_y {max_y}");
}

#[test]
fn deterministic_same_seed_same_result() {
    let build = || {
        let mut w = XpbdWorld::new(SolverSettings::default());
        let ids = rope(&mut w, Vec3::ZERO, Vec3::new(1.0, 0.2, 0.0), 15, 0.3,
                       0.1, COMPLIANCE_ROPE);
        w.pin(ids[0]);
        run(&mut w, 1.0);
        w.particles[*ids.last().unwrap()].pos
    };
    assert_eq!(build(), build());
}
