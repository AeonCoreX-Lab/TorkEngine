use tork_megacity::buoyancy::{BuoyantBody, Vec3, Wave, WaveField};
use tork_megacity::interest::{InterestEntity, InterestManager};
use tork_megacity::streaming::{CellCoord, StreamingPredictor};

fn predictor() -> StreamingPredictor {
    StreamingPredictor {
        cell_size_m: 100.0,
        lookahead_s: 2.0,
        load_radius_m: 100.0,
        unload_radius_m: 130.0,
    }
}

#[test]
fn lookahead_prioritises_cells_ahead_over_behind() {
    let p = predictor();
    // Player at origin moving +X at 20 m/s: predicted (40, 0).
    let ahead = CellCoord { x: 0, z: 0 }; // centre (50, 50)
    let behind = CellCoord { x: -1, z: 0 }; // centre (-50, 50)
    let pos = [0.0, 0.0];
    let vel = [20.0, 0.0];
    assert!(p.priority(ahead, pos, vel) > p.priority(behind, pos, vel));
    let ranked = p.rank_cells(&[behind, ahead], pos, vel);
    assert_eq!(ranked[0].0, ahead);
    // Standing still, both are equidistant-ish; moving flips it.
    let still_ahead = p.priority(ahead, pos, [0.0, 0.0]);
    let still_behind = p.priority(behind, pos, [0.0, 0.0]);
    assert!((still_ahead - still_behind).abs() < 1e-6);
}

#[test]
fn load_unload_hysteresis_band() {
    let p = predictor();
    let pos = [0.0, 0.0];
    let vel = [0.0, 0.0];
    // Cell centre (150, 50): distance ~158 > unload radius.
    let far = CellCoord { x: 1, z: 0 };
    assert!(!p.should_load(far, pos, vel));
    assert!(p.should_unload(far, pos, vel));
    // Cell centre (50, 50): distance ~71 < load radius.
    let near = CellCoord { x: 0, z: 0 };
    assert!(p.should_load(near, pos, vel));
    assert!(!p.should_unload(near, pos, vel));
    // Predicted position moves the load window with velocity.
    assert_eq!(p.predicted_pos(pos, [20.0, 0.0]), [40.0, 0.0]);
}

#[test]
fn cells_in_radius_enumerates_centres() {
    let p = predictor();
    let cells = p.cells_in_radius([0.0, 0.0], 80.0);
    // Centres (+-50, +-50) are ~71 m away; the next ring is >80.
    assert_eq!(cells.len(), 4);
    assert!(cells.contains(&CellCoord { x: 0, z: 0 }));
    assert!(cells.contains(&CellCoord { x: -1, z: -1 }));
    assert!(p.cells_in_radius([0.0, 0.0], 10.0).is_empty());
}

#[test]
fn wave_height_bounded_by_amplitude_sum() {
    let field = WaveField {
        waves: vec![
            Wave { dir: [1.0, 0.0], wavelength_m: 20.0, amplitude_m: 0.5, speed_mps: 5.0 },
            Wave { dir: [0.0, 1.0], wavelength_m: 9.0, amplitude_m: 0.25, speed_mps: 3.0 },
        ],
        base_height_m: 1.0,
    };
    for i in 0..50 {
        let h = field.height_at(i as f32 * 1.7, i as f32 * 0.3, i as f32 * 0.11);
        assert!(h >= 1.0 - 0.75 - 1e-6 && h <= 1.0 + 0.75 + 1e-6, "h={h}");
    }
    let n = field.normal_at(3.0, 4.0, 0.5);
    assert!((n.length() - 1.0).abs() < 1e-5 && n.y > 0.0);
    assert_eq!(WaveField::calm(2.0).height_at(100.0, 100.0, 9.0), 2.0);
}

#[test]
fn buoyancy_pushes_up_and_torques_offset_points() {
    let calm = WaveField::calm(0.0);
    // Two points 1 m under calm water, 1000 N per metre each.
    let mut body = BuoyantBody::new(
        vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(-2.0, 0.0, 0.0)],
        1000.0,
        100.0, // spray effectively off
    );
    let r = body.evaluate(Vec3::new(0.0, -1.0, 0.0), &calm, 0.0, 0.016);
    assert_eq!(r.submerged_points, 2);
    assert!((r.force.y - 2000.0).abs() < 1e-3);
    // Symmetric points: torque cancels.
    assert!(r.torque.length() < 1e-3);
    // Above water: no force.
    let dry = body.evaluate(Vec3::new(0.0, 1.0, 0.0), &calm, 0.0, 0.016);
    assert_eq!(dry.submerged_points, 0);
    assert_eq!(dry.force, Vec3::ZERO);
    // Single offset point: torque about Z.
    let mut single = BuoyantBody::new(vec![Vec3::new(2.0, 0.0, 0.0)], 1000.0, 100.0);
    let r2 = single.evaluate(Vec3::new(0.0, -1.0, 0.0), &calm, 0.0, 0.016);
    assert!(r2.torque.z > 0.0);
}

#[test]
fn spray_fires_on_fast_entry_not_slow() {
    let calm = WaveField::calm(0.0);
    let mut body = BuoyantBody::new(vec![Vec3::ZERO], 1000.0, 2.0);
    // Slam: 1 m of depth appearing in 0.1 s = 10 m/s closing.
    let slam = body.evaluate(Vec3::new(0.0, -1.0, 0.0), &calm, 0.0, 0.1);
    assert_eq!(slam.spray_events.len(), 1);
    assert!(slam.spray_events[0].intensity > 0.0);
    // Holding depth: no new spray.
    let hold = body.evaluate(Vec3::new(0.0, -1.0, 0.0), &calm, 0.1, 0.1);
    assert!(hold.spray_events.is_empty());
    // Gentle entry: 0.05 m in 0.1 s = 0.5 m/s, under threshold.
    let mut gentle = BuoyantBody::new(vec![Vec3::ZERO], 1000.0, 2.0);
    let soft = gentle.evaluate(Vec3::new(0.0, -0.05, 0.0), &calm, 0.0, 0.1);
    assert!(soft.spray_events.is_empty());
}

#[test]
fn interest_filters_outside_aoi() {
    let mgr = InterestManager {
        aoi_radius_m: 200.0,
        bandwidth_bytes_per_s: 100_000,
    };
    let entities = [
        InterestEntity { id: 1, pos: [10.0, 0.0], importance: 1.0, bytes_per_update: 100, max_rate_hz: 10.0 },
        InterestEntity { id: 2, pos: [500.0, 0.0], importance: 10.0, bytes_per_update: 100, max_rate_hz: 10.0 },
    ];
    let alloc = mgr.allocate([0.0, 0.0], &entities);
    assert_eq!(alloc.len(), 1);
    assert_eq!(alloc[0].id, 1);
    assert!((alloc[0].rate_hz - 10.0).abs() < 1e-6);
}

#[test]
fn interest_budget_respected_and_near_wins() {
    let mgr = InterestManager {
        aoi_radius_m: 500.0,
        bandwidth_bytes_per_s: 1500,
    };
    // Each wants 100 B x 10 Hz = 1000 B/s; budget funds 1.5 of them.
    let entities = [
        InterestEntity { id: 1, pos: [10.0, 0.0], importance: 1.0, bytes_per_update: 100, max_rate_hz: 10.0 },
        InterestEntity { id: 2, pos: [200.0, 0.0], importance: 1.0, bytes_per_update: 100, max_rate_hz: 10.0 },
        InterestEntity { id: 3, pos: [300.0, 0.0], importance: 1.0, bytes_per_update: 100, max_rate_hz: 10.0 },
    ];
    let alloc = mgr.allocate([0.0, 0.0], &entities);
    let total: u32 = alloc.iter().map(|a| a.bytes_per_s).sum();
    assert!(total <= 1500, "over budget: {total}");
    let rate = |id: u32| alloc.iter().find(|a| a.id == id).map(|a| a.rate_hz).unwrap_or(0.0);
    assert!((rate(1) - 10.0).abs() < 1e-6, "nearest fully funded");
    assert!((rate(2) - 5.0).abs() < 1e-6, "next partially funded");
    assert_eq!(rate(3), 0.0, "farthest gets nothing");
    // Importance can outrank distance.
    let mgr2 = InterestManager { aoi_radius_m: 500.0, bandwidth_bytes_per_s: 1000 };
    let entities2 = [
        InterestEntity { id: 1, pos: [10.0, 0.0], importance: 0.1, bytes_per_update: 100, max_rate_hz: 10.0 },
        InterestEntity { id: 2, pos: [200.0, 0.0], importance: 5.0, bytes_per_update: 100, max_rate_hz: 10.0 },
    ];
    let alloc2 = mgr2.allocate([0.0, 0.0], &entities2);
    assert_eq!(alloc2[0].id, 2);
}
