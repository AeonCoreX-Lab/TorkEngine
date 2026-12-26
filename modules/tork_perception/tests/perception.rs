use tork_perception::eqs::score_all;
use tork_perception::sight::visibility;
use tork_perception::{
    audible, best_point, can_see, generate_grid, generate_ring, line_of_sight,
    perceived_loudness, EqContext, EqWeights, Hearing, Segment, Sight, StimulusKind,
    StimulusMemory, Vec2,
};

fn wall(x: f32) -> Segment {
    Segment::new(Vec2::new(x, -5.0), Vec2::new(x, 5.0))
}

#[test]
fn sight_cone_range_and_occlusion() {
    let sight = Sight::default();
    let obs = Vec2::ZERO;
    let facing = Vec2::new(1.0, 0.0);
    assert!(can_see(&sight, obs, facing, Vec2::new(10.0, 0.0), &[]));
    assert!(!can_see(&sight, obs, facing, Vec2::new(-10.0, 0.0), &[]), "behind");
    assert!(!can_see(&sight, obs, facing, Vec2::new(100.0, 0.0), &[]), "out of range");
    assert!(!can_see(&sight, obs, facing, Vec2::new(10.0, 0.0), &[wall(5.0)]), "occluded");
    // Proximity sense works even behind.
    assert!(can_see(&sight, obs, facing, Vec2::new(-1.0, 0.0), &[]));
    // Visibility stronger when close and centred.
    let near = visibility(&sight, obs, facing, Vec2::new(5.0, 0.0), &[]);
    let far = visibility(&sight, obs, facing, Vec2::new(30.0, 0.0), &[]);
    let edge = visibility(&sight, obs, facing, Vec2::new(5.0, 6.0), &[]);
    assert!(near > far && near > edge && far > 0.0);
}

#[test]
fn los_endpoint_graze_does_not_block() {
    // Sight line ending exactly at a wall corner: not blocked.
    let seg = Segment::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 5.0));
    assert!(line_of_sight(Vec2::ZERO, Vec2::new(5.0, 0.0), &[seg]));
    assert!(!line_of_sight(Vec2::ZERO, Vec2::new(10.0, 2.5), &[seg]));
}

#[test]
fn hearing_falloff_and_occlusion() {
    let hearing = Hearing::default();
    let listener = Vec2::ZERO;
    let near = perceived_loudness(&hearing, listener, Vec2::new(2.0, 0.0), 10.0, &[]);
    let far = perceived_loudness(&hearing, listener, Vec2::new(20.0, 0.0), 10.0, &[]);
    assert!(near > far * 50.0, "inverse square: {near} vs {far}");
    let muffled = perceived_loudness(&hearing, listener, Vec2::new(10.0, 0.0), 10.0, &[wall(5.0)]);
    let clear = perceived_loudness(&hearing, listener, Vec2::new(10.0, 0.0), 10.0, &[]);
    assert!(muffled < clear * 0.6);
    assert!(audible(&hearing, listener, Vec2::new(5.0, 0.0), 10.0, &[]));
    assert!(!audible(&hearing, listener, Vec2::new(79.0, 0.0), 0.5, &[]));
    assert_eq!(perceived_loudness(&hearing, listener, Vec2::new(200.0, 0.0), 1e6, &[]), 0.0);
}

#[test]
fn memory_decay_merge_forget() {
    let mut mem = StimulusMemory::default();
    mem.report(StimulusKind::Sound, Vec2::new(10.0, 0.0), 1.0, Some(42));
    mem.report(StimulusKind::Sound, Vec2::new(11.0, 0.0), 0.8, Some(42));
    assert_eq!(mem.len(), 1, "merged");
    assert_eq!(mem.last_known_position(42).map(|p| p.x > 10.0), Some(true));
    mem.report(StimulusKind::Sight, Vec2::new(-20.0, 0.0), 0.5, None);
    assert_eq!(mem.len(), 2);
    assert_eq!(mem.strongest(None).unwrap().kind, StimulusKind::Sound);
    // Decay: after many tau, everything forgotten.
    for _ in 0..100 {
        mem.tick(1.0);
    }
    assert!(mem.is_empty(), "forgotten after decay");
}

#[test]
fn memory_capacity_evicts_weakest() {
    let mut mem = StimulusMemory::default();
    mem.capacity = 2;
    mem.merge_radius_m = 0.1;
    mem.report(StimulusKind::Sight, Vec2::new(0.0, 0.0), 0.9, None);
    mem.report(StimulusKind::Sight, Vec2::new(50.0, 0.0), 0.2, None);
    mem.report(StimulusKind::Sight, Vec2::new(100.0, 0.0), 0.8, None);
    assert_eq!(mem.len(), 2);
    assert!(mem.all().iter().all(|s| s.strength > 0.5), "weakest evicted");
}

#[test]
fn eqs_candidates_counts() {
    assert_eq!(generate_grid(Vec2::ZERO, 10.0, 5.0).len(), 25);
    assert_eq!(generate_ring(Vec2::ZERO, 10.0, 3, 8).len(), 1 + 24);
}

#[test]
fn eqs_finds_cover_from_threat() {
    // Threat east, wall between querier area and threat. Best
    // point should be behind the wall (threat cannot see it).
    let threat = Vec2::new(30.0, 0.0);
    let occluders = [wall(10.0)];
    let ctx = EqContext { querier: Vec2::ZERO, threat: Some(threat), target: None };
    let weights = EqWeights::default();
    let candidates = generate_grid(Vec2::ZERO, 15.0, 3.0);
    let best = best_point(&ctx, &weights, &occluders, &candidates, f32::MIN).unwrap();
    assert!(
        !line_of_sight(threat, best.position, &occluders),
        "best point {:?} should be in cover",
        best.position
    );
    // And it should outscore the querier's exposed start... start
    // is also behind wall here; use an exposed candidate instead.
    let scored = score_all(&ctx, &weights, &occluders, &candidates);
    let exposed = scored.iter().find(|p| p.position.x > 12.0).unwrap();
    assert!(best.score > exposed.score);
}

#[test]
fn eqs_sees_target_and_min_score() {
    let ctx = EqContext {
        querier: Vec2::ZERO,
        threat: None,
        target: Some(Vec2::new(20.0, 0.0)),
    };
    let weights = EqWeights { near_querier: 0.0, cover_from_threat: 0.0, sees_target: 5.0, far_from_threat: 0.0, ..Default::default() };
    let candidates = generate_grid(Vec2::ZERO, 10.0, 5.0);
    // Long wall so diagonal corner-grazes cannot see around it.
    let occluders = [Segment::new(Vec2::new(5.0, -9.0), Vec2::new(5.0, 9.0))];
    // Points west of wall cannot see target; east can.
    let best = best_point(&ctx, &weights, &occluders, &candidates, 1.0).unwrap();
    assert!(best.position.x >= 5.0, "best {:?} must be at/past the wall", best.position);
    assert!(line_of_sight(best.position, Vec2::new(20.0, 0.0), &occluders));
    // Impossible min score filters everything.
    assert!(best_point(&ctx, &weights, &occluders, &candidates, 999.0).is_none());
    assert!(best_point(&ctx, &weights, &occluders, &[], f32::MIN).is_none());
}

#[test]
fn eqs_deterministic_tie_break() {
    let ctx = EqContext { querier: Vec2::ZERO, threat: None, target: None };
    let weights = EqWeights { near_querier: 0.0, cover_from_threat: 0.0, sees_target: 0.0, far_from_threat: 0.0, ..Default::default() };
    let candidates = generate_ring(Vec2::ZERO, 10.0, 2, 8);
    let a = best_point(&ctx, &weights, &[], &candidates, f32::MIN).unwrap();
    let b = best_point(&ctx, &weights, &[], &candidates, f32::MIN).unwrap();
    assert_eq!(a.index, 0, "all equal: lowest index wins");
    assert_eq!(a.index, b.index);
}
