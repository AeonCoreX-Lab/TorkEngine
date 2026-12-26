use tork_destruction::part::{DamageKind, Layer, Material, Part, PartEvent, SeamSeverity};
use tork_destruction::{
    Building, CollateralTarget, CoverRating, DebrisEvent, DebrisPool, RubbleField, Vec3,
};

fn wall(id: u32, y: f32) -> Part {
    Part::wall(id, Vec3::new(0.0, y, 0.0), Vec3::new(4.0, 3.0, 0.3), Material::Brick)
}

/// Two-storey house around a core spine: ground walls 1,2 grounded,
/// floor 3 on the walls, upper wall 4 on the floor, core 100.
fn house() -> Building {
    let mut b = Building::new();
    b.add_part(Part::core_node(100, Vec3::new(0.0, 3.0, 2.0), Vec3::new(2.0, 6.0, 2.0)));
    b.add_part(wall(1, 1.5).grounded());
    b.add_part(wall(2, 1.5).grounded());
    b.add_part(
        Part::new(
            3,
            Vec3::new(0.0, 3.1, 0.0),
            Vec3::new(4.0, 0.25, 4.0),
            vec![Layer::new(Material::Concrete, 400.0)],
        )
        .with_supports(&[1, 2]),
    );
    b.add_part(wall(4, 4.6).with_supports(&[3]));
    b
}

#[test]
fn plaster_strips_before_structure_and_wall_still_bears_load() {
    let mut p = wall(1, 1.5);
    // 30 raw bullet damage: plaster resistance 0.5 -> 60 effective,
    // plaster has 40, so it strips; overkill carries at 0.35.
    let out = p.apply_damage(30.0, DamageKind::Bullet);
    assert!(out.events.iter().any(|e| matches!(
        e,
        PartEvent::LayerStripped { layer: 0, material: Material::Plaster, .. }
    )));
    assert!(!p.layers[0].intact());
    assert!(p.layers[1].intact(), "structural layer survives");
    assert!(p.is_load_bearing(), "stripped wall still carries load");
    assert!(!p.is_destroyed());
}

#[test]
fn explosive_penetrates_layers_bullet_does_not() {
    let mut a = wall(1, 1.5);
    let mut b = wall(1, 1.5);
    a.apply_damage(60.0, DamageKind::Bullet);
    b.apply_damage(60.0, DamageKind::Explosive);
    assert!(
        b.layers[1].health < a.layers[1].health,
        "explosive overkill drives into structure harder"
    );
}

#[test]
fn core_is_immune_to_any_damage() {
    let mut core = Part::core_node(100, Vec3::ZERO, Vec3::new(2.0, 6.0, 2.0));
    let out = core.apply_damage(1_000_000.0, DamageKind::Explosive);
    assert_eq!(out.applied, 0.0);
    assert_eq!(out.events, vec![PartEvent::CoreImmune { part: 100 }]);
    assert_eq!(core.health_fraction(), 1.0);
    assert!(!core.is_destroyed());
    assert!(core.is_load_bearing());
}

#[test]
fn seam_warnings_fire_once_per_threshold() {
    let mut p = Part::new(
        1,
        Vec3::ZERO,
        Vec3::new(1.0, 1.0, 1.0),
        vec![Layer::new(Material::Wood, 100.0)],
    );
    let out = p.apply_damage(40.0, DamageKind::Melee); // 100 -> 60
    assert!(out.events.iter().any(|e| matches!(
        e,
        PartEvent::SeamWarning { severity: SeamSeverity::Hairline, .. }
    )));
    let out = p.apply_damage(5.0, DamageKind::Melee); // 60 -> 55, no new crossing
    assert!(!out
        .events
        .iter()
        .any(|e| matches!(e, PartEvent::SeamWarning { .. })));
    let out = p.apply_damage(30.0, DamageKind::Melee); // 55 -> 25
    assert!(out.events.iter().any(|e| matches!(
        e,
        PartEvent::SeamWarning { severity: SeamSeverity::Critical, .. }
    )));
}

#[test]
fn intact_house_does_not_collapse() {
    let mut b = house();
    let report = b.collapse();
    assert!(!report.anything_fell());
    assert_eq!(report.standing, vec![1, 2, 3, 4, 100]);
    assert_eq!(report.core_standing, vec![100]);
    assert_eq!(b.integrity(), 1.0);
}

#[test]
fn losing_one_wall_keeps_floor_on_the_other() {
    let mut b = house();
    let (_, report) = b.damage_and_collapse(1, 10_000.0, DamageKind::Explosive);
    assert!(b.part(1).unwrap().is_destroyed());
    assert!(!report.collapsed.contains(&3), "floor still on wall 2");
    assert!(!report.collapsed.contains(&4));
}

#[test]
fn losing_both_walls_cascades_floor_and_upper_wall() {
    let mut b = house();
    b.apply_damage(1, 10_000.0, DamageKind::Explosive);
    let (_, report) = b.damage_and_collapse(2, 10_000.0, DamageKind::Explosive);
    assert_eq!(report.collapsed, vec![3, 4], "cascade in one evaluation");
    assert_eq!(report.core_standing, vec![100]);
}

#[test]
fn apple_core_survives_total_stripping() {
    let mut b = house();
    for id in [1, 2, 3, 4, 100] {
        b.apply_damage(id, 1_000_000.0, DamageKind::Explosive);
    }
    let report = b.collapse();
    assert_eq!(report.standing, vec![100], "only the core remains");
    assert_eq!(report.core_standing, vec![100]);
    assert_eq!(b.integrity(), 0.0);
    // And it still bears load for anything rebuilt/resting on it.
    b.add_part(wall(5, 1.5).with_supports(&[100]));
    let report = b.collapse();
    assert!(report.standing.contains(&5));
}

#[test]
fn structural_loss_collapses_even_with_plaster_intact() {
    // A part whose structural layer is dead cannot stand, even if
    // a cosmetic layer remains (constructed directly here).
    let mut b = Building::new();
    let mut p = wall(1, 1.5).grounded();
    p.layers[1].health = 0.0;
    b.add_part(p);
    let report = b.collapse();
    assert_eq!(report.collapsed, vec![1]);
}

#[test]
fn collapse_is_deterministic() {
    let run = || {
        let mut b = house();
        b.apply_damage(1, 10_000.0, DamageKind::Explosive);
        b.damage_and_collapse(2, 10_000.0, DamageKind::Explosive).1
    };
    assert_eq!(run(), run());
}

#[test]
fn rubble_pile_gives_cover_and_merges() {
    let fallen = wall(1, 1.5);
    let mut field = RubbleField::new();
    let id = field.add_collapse(&[&fallen], 0.0).expect("pile");
    let pile = field.piles()[0];
    assert_eq!(pile.id, id);
    assert!(pile.height > 0.4, "wall rubble is at least low cover: {}", pile.height);
    assert!(field.cover_at(pile.center) >= CoverRating::Low);
    assert_eq!(field.cover_at(Vec3::new(100.0, 0.0, 100.0)), CoverRating::None);

    // A second collapse on the same spot merges, taller not wider-only.
    let fallen2 = wall(2, 1.5);
    let merged_id = field.add_collapse(&[&fallen2], 0.0).expect("pile");
    assert_eq!(merged_id, id);
    assert_eq!(field.piles().len(), 1);
    assert!(field.piles()[0].height > pile.height);
}

#[test]
fn rubble_from_no_parts_is_none() {
    let mut field = RubbleField::new();
    assert_eq!(field.add_collapse(&[], 0.0), None);
    assert!(field.piles().is_empty());
}

#[test]
fn debris_falls_settles_and_large_merges_static() {
    let mut pool = DebrisPool::new(64);
    let (id, _) = pool.spawn(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO, 80.0, 0.5);
    let mut merged = false;
    for _ in 0..600 {
        let events = pool.tick(1.0 / 60.0, Vec3::ZERO, 0.0, &[]);
        if events
            .iter()
            .any(|e| matches!(e, DebrisEvent::MergedStatic { debris, .. } if *debris == id))
        {
            merged = true;
            break;
        }
    }
    assert!(merged, "large settled debris merges to static");
    assert_eq!(pool.live_count(), 0);
    assert_eq!(pool.static_count(), 1);
}

#[test]
fn small_debris_expires() {
    let mut pool = DebrisPool::new(64);
    pool.spawn(Vec3::new(0.0, 0.1, 0.0), Vec3::ZERO, 0.5, 0.05);
    let mut expired = false;
    for _ in 0..600 {
        let events = pool.tick(1.0 / 60.0, Vec3::ZERO, 0.0, &[]);
        if events.iter().any(|e| matches!(e, DebrisEvent::Expired { .. })) {
            expired = true;
            break;
        }
    }
    assert!(expired);
    assert_eq!(pool.live_count(), 0);
    assert_eq!(pool.static_count(), 0);
}

#[test]
fn debris_collateral_hurts_target_below() {
    let mut pool = DebrisPool::new(64);
    pool.spawn(Vec3::new(0.0, 8.0, 0.0), Vec3::ZERO, 120.0, 0.4);
    let target = CollateralTarget {
        id: 7,
        position: Vec3::new(0.3, 0.9, 0.0),
        radius: 0.4,
    };
    let mut damage = 0.0;
    for _ in 0..300 {
        for e in pool.tick(1.0 / 60.0, Vec3::ZERO, 0.0, &[target]) {
            if let DebrisEvent::Collateral { target: 7, damage: d, .. } = e {
                damage += d;
            }
        }
    }
    assert!(damage > 5.0, "falling chunk hurts: {damage}");
}

#[test]
fn budget_evicts_smallest_first() {
    let mut pool = DebrisPool::new(3);
    pool.spawn(Vec3::ZERO, Vec3::ZERO, 10.0, 0.4);
    pool.spawn(Vec3::ZERO, Vec3::ZERO, 10.0, 0.3);
    pool.spawn(Vec3::ZERO, Vec3::ZERO, 10.0, 0.2);
    let (_, events) = pool.spawn(Vec3::ZERO, Vec3::ZERO, 10.0, 0.1);
    assert_eq!(pool.live_count(), 3);
    assert!(
        events.iter().any(|e| matches!(e, DebrisEvent::Expired { .. })),
        "the new smallest piece is evicted, large ones stay"
    );
    assert!(pool.static_pieces().is_empty());
}

#[test]
fn burst_is_deterministic_and_budgeted() {
    let run = || {
        let mut pool = DebrisPool::new(50);
        pool.spawn_burst(Vec3::new(0.0, 3.0, 0.0), 200, 12.0, 42);
        let mut snapshot: Vec<(u64, i32, i32)> = (1..=200)
            .filter_map(|id| pool.get(id))
            .map(|d| (d.id, (d.velocity.x * 1000.0) as i32, (d.radius * 1000.0) as i32))
            .collect();
        snapshot.sort();
        (pool.live_count(), snapshot)
    };
    let (count_a, snap_a) = run();
    let (count_b, snap_b) = run();
    assert_eq!(count_a, 50, "budget holds under a 200-chunk burst");
    assert_eq!(count_b, 50);
    assert_eq!(snap_a, snap_b);
}

#[test]
fn far_debris_is_culled_not_simulated() {
    let mut pool = DebrisPool::new(64);
    let (id, _) = pool.spawn(Vec3::new(500.0, 20.0, 0.0), Vec3::ZERO, 10.0, 0.2);
    pool.tick(1.0 / 60.0, Vec3::ZERO, 0.0, &[]);
    let piece = pool.get(id).expect("still pooled");
    assert_eq!(piece.lod, tork_destruction::LodTier::Culled);
    assert!((piece.position.y - 0.2).abs() < 0.001, "snapped to rest");
}
