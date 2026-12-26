use tork_persist::*;

#[test]
fn corpse_decays_through_stages_and_attracts_scavengers() {
    let body = PersistentBody::corpse(1, [0.0; 3], 0.0, 3, vec![10, 11]);
    assert_eq!(body.stage(1.0), DecayStage::Fresh);
    assert_eq!(body.stage(24.0), DecayStage::Rotting);
    assert_eq!(body.stage(200.0), DecayStage::Skeletal);
    assert_eq!(body.stage(1000.0), DecayStage::Dust);
    assert!(body.attraction(24.0) > body.attraction(200.0));
    assert_eq!(body.attraction(1000.0), 0.0);
    let pressure = scavenger_pressure(&[body.clone()], [5.0, 0.0, 0.0], 24.0, 50.0);
    assert!(pressure > 0.5);
    assert_eq!(scavenger_pressure(&[body], [500.0, 0.0, 0.0], 24.0, 50.0), 0.0);
}

#[test]
fn looting_once_and_dust_unlootable() {
    let mut body = PersistentBody::corpse(1, [0.0; 3], 0.0, 0, vec![7, 8]);
    assert_eq!(body.loot(2.0), vec![7, 8]);
    assert!(body.loot(2.0).is_empty(), "second loot is empty");
    let mut old = PersistentBody::corpse(2, [0.0; 3], 0.0, 0, vec![9]);
    assert!(old.loot(5000.0).is_empty(), "dust cannot be looted");
}

#[test]
fn sector_store_keys_nearby_and_purge() {
    let mut store = SectorStore::new(100.0);
    assert_eq!(store.key_for([150.0, 0.0, -50.0]), SectorKey { x: 1, z: -1 });
    for i in 0..5 {
        let id = store.alloc_id();
        store.insert(PersistentBody::corpse(id, [i as f32 * 10.0, 0.0, 0.0], 0.0, 0, vec![]));
    }
    let id = store.alloc_id();
    store.insert(PersistentBody::dropped_item(id, [1000.0, 0.0, 1000.0], 0.0, 42));
    assert_eq!(store.total_bodies(), 6);
    assert_eq!(store.nearby([0.0; 3], 25.0).len(), 3);
    assert_eq!(store.nearby([1000.0, 0.0, 1000.0], 10.0).len(), 1);
    // After 1000 hours corpses are dust and purged; the item too.
    let removed = store.purge_dust(1000.0);
    assert_eq!(removed, 6);
    assert_eq!(store.total_bodies(), 0);
    assert_eq!(store.sector_count(), 0);
}

#[test]
fn reputation_bands_deeds_and_decay() {
    let mut rep = Reputation::new();
    assert_eq!(rep.band(), HonorBand::Neutral);
    rep.deed(70.0, Some(1), 60.0);
    assert_eq!(rep.band(), HonorBand::Hero);
    assert_eq!(rep.faction_standing(1), 60.0);
    rep.deed(-200.0, Some(1), -200.0);
    assert_eq!(rep.honor, -100.0);
    assert_eq!(rep.band(), HonorBand::Villain);
    assert!(rep.is_hostile(1));
    let before = rep.honor;
    rep.decay(30.0, 0.02);
    assert!(rep.honor > before && rep.honor < 0.0, "drifts toward neutral");
}

fn ctx(honor: f32, appearance: Appearance, weapon: bool) -> EncounterContext {
    EncounterContext {
        honor,
        appearance,
        weapon_drawn: weapon,
        faction_standing: 0.0,
        scavenger_pressure: 0.0,
        group_size: 2,
    }
}

#[test]
fn encounter_weights_follow_context() {
    let hero = reaction_weights(&ctx(80.0, Appearance::Clean, false));
    assert_eq!(hero.most_likely(), Reaction::Greet);
    let villain = reaction_weights(&ctx(-80.0, Appearance::Bloodied, true));
    assert!(villain.normalised().fear > villain.normalised().greet);
    assert_ne!(villain.most_likely(), Reaction::Greet);
    // Hostile faction attacks regardless of honor.
    let mut hostile = ctx(50.0, Appearance::Clean, false);
    hostile.faction_standing = -80.0;
    assert_eq!(reaction_weights(&hostile).most_likely(), Reaction::Attack);
    // Roll respects the distribution ends.
    assert_eq!(hero.roll(0.0), Reaction::Greet);
    let w = reaction_weights(&ctx(0.0, Appearance::Clean, false)).normalised();
    assert!((w.total() - 1.0).abs() < 1e-5);
}

#[test]
fn ambient_table_shifts_with_pressure_and_honor() {
    // Count outcomes over a fine roll sweep.
    let count = |c: &EncounterContext, kind: AmbientKind| {
        (0..1000).filter(|&i| pick_ambient(c, i as f32 / 1000.0) == kind).count()
    };
    let calm = ctx(0.0, Appearance::Clean, false);
    let mut corpse_field = calm;
    corpse_field.scavenger_pressure = 2.0;
    assert!(count(&corpse_field, AmbientKind::Scavengers) > count(&calm, AmbientKind::Scavengers) * 3);
    let villain = ctx(-90.0, Appearance::Clean, false);
    assert!(count(&villain, AmbientKind::Ambush) > count(&calm, AmbientKind::Ambush));
    assert!(count(&calm, AmbientKind::None) > 300, "mostly nothing spawns");
}

#[test]
fn limb_damage_wounds_bleeding_and_crippling() {
    let mut body = Body::new();
    assert_eq!(body.state(), BodyState::Healthy);
    // Through-and-through leg shot.
    let w = body.hit(Limb::LegLeft, [0.1, 0.5, 0.0], [0.0, 0.0, 1.0], 60.0, 0.9, 10.0);
    assert!(w.through_and_through());
    assert!(w.exit.unwrap()[2] > 0.0);
    assert!(body.limb_health[Limb::LegLeft.index()] < 60.0);
    // Lodged round: no exit.
    let w2 = body.hit(Limb::ArmRight, [0.3, 1.4, 0.0], [1.0, 0.0, 0.0], 20.0, 0.3, 10.0);
    assert!(!w2.through_and_through());
    assert_eq!(body.wounds.len(), 2);
    assert!(body.total_bleeding() > 0.0);
    let blood_before = body.blood;
    body.tick(1.0);
    assert!(body.blood < blood_before, "bleeding drains blood");
    assert!(body.bandage());
    assert!(body.bandage());
    assert_eq!(body.total_bleeding(), 0.0);
    // Cripple both legs -> slow movement.
    body.hit(Limb::LegLeft, [0.0; 3], [0.0, 0.0, 1.0], 200.0, 0.5, 11.0);
    body.hit(Limb::LegRight, [0.0; 3], [0.0, 0.0, 1.0], 200.0, 0.5, 11.0);
    assert_eq!(body.crippled_limbs().len(), 2);
    assert!(body.move_factor() < 0.3);
}

#[test]
fn fatal_bleeding_kills() {
    let mut body = Body::new();
    body.hit(Limb::Torso, [0.0, 1.2, 0.0], [0.0, 0.0, 1.0], 80.0, 0.9, 0.0);
    for _ in 0..48 {
        body.tick(1.0);
        if body.state() == BodyState::Dead {
            break;
        }
    }
    assert_eq!(body.state(), BodyState::Dead);
}
