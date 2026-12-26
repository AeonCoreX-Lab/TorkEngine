use tork_ecology::deform::{
    blend_dual_quats, normalize_weights, skin_vertex_dlb, tendon_tension, wrinkle_displacement,
    wrinkle_factor, DualQuat, Muscle, Quat, SkinInfluence,
};
use tork_ecology::foodchain::{Ecosystem, PopulationStatus, PredationLink, Species};
use tork_ecology::migration::{Herd, MigrationSystem, Season};
use tork_ecology::timeline::{SettlementStage, SettlementTimeline, TimelineInputs};
use tork_ecology::weathering::{CharacterWeathering, ClothState, WeatheringEnvironment};

fn deer_wolf() -> Ecosystem {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "deer", 400.0, 0.02, 200.0));
    eco.add_species(Species::predator(2, "wolf", 60.0, 0.0, 20.0, 0.01));
    eco.add_link(PredationLink::new(2, 1, 0.001, 0.05, 0.25));
    eco
}

// ---- food chain ----

#[test]
fn prey_grows_toward_carrying_capacity() {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "deer", 400.0, 0.02, 100.0));
    eco.step(365.0);
    let pop = eco.population(1);
    assert!(pop > 300.0 && pop <= 400.0, "pop={pop}");
    assert_eq!(eco.status(1), PopulationStatus::Thriving);
}

#[test]
fn predation_kills_prey_and_feeds_predators() {
    let mut eco = deer_wolf();
    let report = eco.step(30.0);
    assert!(report.predation_deaths > 0.0);
    assert!(eco.population(1) > 0.0);
    // Wolves convert kills; they should not instantly starve out.
    assert!(eco.population(2) > 5.0);
}

#[test]
fn predators_starve_without_prey() {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::predator(2, "wolf", 60.0, 0.0, 20.0, 0.02));
    eco.step(365.0);
    assert!(eco.population(2) < 1.0);
}

#[test]
fn overhunting_depletes_then_extincts() {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "bison", 500.0, 0.01, 400.0));
    eco.set_harvest_rate(1, 0.05); // 5%/day >> growth
    let mut saw_depleted = false;
    for _ in 0..24 {
        let report = eco.step(30.0);
        if report.depleted.contains(&1) {
            saw_depleted = true;
        }
        if eco.status(1) == PopulationStatus::Extinct {
            break;
        }
    }
    assert!(saw_depleted, "should pass through depleted state");
    assert_eq!(eco.status(1), PopulationStatus::Extinct);
    assert_eq!(eco.population(1), 0.0);
}

#[test]
fn extinct_stays_extinct_until_reintroduced() {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "bison", 500.0, 0.02, 10.0));
    eco.harvest_individuals(1, 10.0);
    assert_eq!(eco.status(1), PopulationStatus::Extinct);
    eco.step(365.0);
    assert_eq!(eco.population(1), 0.0, "no spontaneous respawn");
    eco.reintroduce(1, 50.0);
    assert_eq!(eco.population(1), 50.0);
    eco.step(90.0);
    assert!(eco.population(1) > 50.0);
}

#[test]
fn allee_effect_blocks_recovery_below_threshold() {
    // 4% of capacity is below the 10% Allee threshold: even unhunted
    // and unpredated, the population declines.
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "elk", 1000.0, 0.02, 40.0));
    assert_eq!(eco.status(1), PopulationStatus::Critical);
    eco.step(90.0);
    assert!(eco.population(1) < 40.0);
}

#[test]
fn sustainable_harvest_keeps_population() {
    let mut eco = Ecosystem::new();
    eco.add_species(Species::prey(1, "deer", 400.0, 0.02, 300.0));
    eco.set_harvest_rate(1, 0.002); // well under growth
    eco.step(365.0);
    assert!(eco.population(1) > 200.0);
    assert_ne!(eco.status(1), PopulationStatus::Extinct);
}

#[test]
fn harvest_individuals_clamps_and_reports() {
    let mut eco = deer_wolf();
    assert_eq!(eco.harvest_individuals(1, 3.0), 3.0);
    assert_eq!(eco.population(1), 197.0);
    assert_eq!(eco.harvest_individuals(99, 3.0), 0.0);
    assert_eq!(eco.spawn_count(1, 0.1), 19);
}

#[test]
fn ecosystem_is_deterministic_and_dt_safe() {
    let mut a = deer_wolf();
    let mut b = deer_wolf();
    a.step(180.0);
    b.step(180.0);
    assert_eq!(a.population(1), b.population(1));
    assert_eq!(a.population(2), b.population(2));
    let before = a.population(1);
    a.step(-5.0);
    a.step(f64::NAN);
    assert_eq!(a.population(1), before);
}

// ---- migration ----

fn herd(id: u32, delay: f64) -> Herd {
    Herd::new(
        id,
        1,
        40,
        [0.0, 0.0, 0.0],
        [
            [0.0, 0.0, 0.0],     // spring
            [100.0, 0.0, 0.0],   // summer
            [100.0, 0.0, 100.0], // autumn
            [0.0, 0.0, 100.0],   // winter
        ],
        20.0,
    )
    .with_delay(delay)
}

#[test]
fn season_from_day_quarters() {
    assert_eq!(Season::from_day(0.0, 360.0), Season::Spring);
    assert_eq!(Season::from_day(89.0, 360.0), Season::Spring);
    assert_eq!(Season::from_day(90.0, 360.0), Season::Summer);
    assert_eq!(Season::from_day(200.0, 360.0), Season::Autumn);
    assert_eq!(Season::from_day(359.0, 360.0), Season::Winter);
    assert_eq!(Season::from_day(360.0, 360.0), Season::Spring);
    assert_eq!(Season::Winter.next(), Season::Spring);
}

#[test]
fn herd_migrates_to_summer_waypoint_and_arrives() {
    let mut sys = MigrationSystem::new(360.0);
    sys.add_herd(herd(1, 0.0));
    sys.step(90.0); // spring passes, summer begins
    assert_eq!(sys.season(), Season::Summer);
    let arrived = sys.step(10.0); // 100 units at 20/day = 5 days
    assert!(arrived.contains(&1));
    let h = sys.herd(1).unwrap();
    assert_eq!(h.position, [100.0, 0.0, 0.0]);
    assert!(!h.in_transit);
    assert_eq!(sys.settled_fraction(), 1.0);
}

#[test]
fn herd_in_transit_mid_journey() {
    let mut sys = MigrationSystem::new(360.0);
    sys.add_herd(herd(1, 0.0));
    sys.step(92.0); // summer starts day 90: 3 travel days = 60 units
    let h = sys.herd(1).unwrap();
    assert!(h.in_transit);
    assert!((h.position[0] - 60.0).abs() < 0.01, "x={}", h.position[0]);
    assert!((h.eta_days(Season::Summer) - 2.0).abs() < 0.01);
    assert_eq!(sys.herds_in_transit(), 1);
}

#[test]
fn departure_delay_staggers_herds() {
    let mut sys = MigrationSystem::new(360.0);
    sys.add_herd(herd(1, 0.0));
    sys.add_herd(herd(2, 20.0));
    sys.step(95.0); // 5 days into summer
    assert!(sys.herd(1).unwrap().position[0] > 0.0);
    assert_eq!(sys.herd(2).unwrap().position, [0.0, 0.0, 0.0]);
}

#[test]
fn migration_wraps_year_and_centroid() {
    let mut sys = MigrationSystem::new(360.0);
    sys.add_herd(herd(1, 0.0));
    sys.step(400.0);
    assert_eq!(sys.years_elapsed, 1);
    assert!((sys.day_of_year - 40.0).abs() < 0.01);
    let c = sys.centroid(1).unwrap();
    assert!(c[0].is_finite());
    assert!(sys.centroid(99).is_none());
}

// ---- timeline ----

fn inputs(pop: u32, buildings: u32, food: f64, safety: f64) -> TimelineInputs {
    TimelineInputs {
        population: pop,
        buildings,
        food_surplus_per_day: food,
        safety,
    }
}

#[test]
fn camp_grows_to_town_over_game_time() {
    let mut t = SettlementTimeline::new();
    assert_eq!(t.stage(), SettlementStage::Camp);
    // Hamlet needs 12 pop / 5 buildings / +2 food sustained 7 days.
    assert!(t.advance(6.0, inputs(20, 6, 3.0, 0.8)).is_none());
    let tr = t.advance(1.0, inputs(20, 6, 3.0, 0.8)).unwrap();
    assert_eq!(tr.to, SettlementStage::Hamlet);
    // Village: 60 / 20 / +10 for 14 days.
    assert!(t.advance(14.0, inputs(80, 25, 12.0, 0.8)).is_some());
    assert_eq!(t.stage(), SettlementStage::Village);
    // Town: 300 / 80 / +50 for 30 days.
    assert!(t.advance(30.0, inputs(400, 100, 60.0, 0.9)).is_some());
    assert_eq!(t.stage(), SettlementStage::Town);
    assert_eq!(t.history().len(), 3);
    assert_eq!(t.progress_to_next(), 1.0);
    assert!(t.days_until_promotion().is_none());
}

#[test]
fn spike_does_not_found_a_town() {
    let mut t = SettlementTimeline::new();
    t.advance(6.0, inputs(20, 6, 3.0, 0.8));
    // Requirements lapse: sustain clock restarts.
    t.advance(1.0, inputs(5, 6, 3.0, 0.8));
    assert!(t.advance(6.0, inputs(20, 6, 3.0, 0.8)).is_none());
    assert_eq!(t.stage(), SettlementStage::Camp);
}

#[test]
fn low_safety_stalls_promotion() {
    let mut t = SettlementTimeline::new();
    assert!(t.advance(30.0, inputs(50, 10, 5.0, 0.1)).is_none());
    assert_eq!(t.stage(), SettlementStage::Camp);
    assert!(t.days_until_promotion().is_none());
}

#[test]
fn collapsed_settlement_regresses() {
    let mut t = SettlementTimeline::at_stage(SettlementStage::Village);
    // Village floor is 60; 10 people is below 40% of it.
    assert!(t.advance(13.0, inputs(10, 20, 0.0, 0.8)).is_none());
    let tr = t.advance(1.0, inputs(10, 20, 0.0, 0.8)).unwrap();
    assert_eq!(tr.from, SettlementStage::Village);
    assert_eq!(tr.to, SettlementStage::Hamlet);
}

#[test]
fn progress_to_next_uses_weakest_ratio() {
    let mut t = SettlementTimeline::new();
    t.advance(1.0, inputs(6, 5, 2.0, 0.8)); // half the hamlet pop
    assert!((t.progress_to_next() - 0.5).abs() < 1e-9);
}

// ---- deform ----

#[test]
fn dual_quat_rigid_transform_round_trip() {
    let rot = Quat::from_axis_angle([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2);
    let dq = DualQuat::from_rotation_translation(rot, [10.0, 0.0, 0.0]);
    let p = dq.transform_point([1.0, 0.0, 0.0]);
    assert!((p[0] - 10.0).abs() < 1e-5 && (p[1] - 1.0).abs() < 1e-5, "{p:?}");
    let t = dq.translation();
    assert!((t[0] - 10.0).abs() < 1e-5);
}

#[test]
fn dlb_halfway_blend_preserves_rigidity() {
    // Two joints 180 degrees apart around Z: linear blend would
    // collapse the vertex to the origin; DLB keeps its radius.
    let a = DualQuat::IDENTITY;
    let b = DualQuat::from_rotation_translation(
        Quat::from_axis_angle([0.0, 0.0, 1.0], std::f32::consts::PI),
        [0.0; 3],
    );
    let influences = [
        SkinInfluence { joint: 0, weight: 0.5 },
        SkinInfluence { joint: 1, weight: 0.5 },
    ];
    let p = skin_vertex_dlb([1.0, 0.0, 0.0], &influences, &[a, b]);
    let radius = (p[0] * p[0] + p[1] * p[1]).sqrt();
    assert!((radius - 1.0).abs() < 1e-4, "radius={radius} p={p:?}");
    assert!(p[1].abs() > 0.99, "halfway should point +Y: {p:?}");
}

#[test]
fn dlb_sign_flip_avoids_long_way_round() {
    // Same rotation expressed with negated quaternion must blend to
    // itself, not cancel out.
    let rot = Quat::from_axis_angle([0.0, 1.0, 0.0], 0.7);
    let a = DualQuat::from_rotation_translation(rot, [1.0, 2.0, 3.0]);
    let neg = DualQuat {
        real: rot.scale(-1.0),
        dual: a.dual.scale(-1.0),
    };
    let influences = [
        SkinInfluence { joint: 0, weight: 0.5 },
        SkinInfluence { joint: 1, weight: 0.5 },
    ];
    let blended = blend_dual_quats(&influences, &[a, neg]);
    let p = blended.transform_point([1.0, 0.0, 0.0]);
    let q = a.transform_point([1.0, 0.0, 0.0]);
    for i in 0..3 {
        assert!((p[i] - q[i]).abs() < 1e-4, "axis {i}: {p:?} vs {q:?}");
    }
}

#[test]
fn muscle_bulge_and_weight_pull() {
    let mut m = Muscle::new("biceps", 3, 0.2);
    assert_eq!(m.bulge_factor(), 1.0);
    m.set_activation(1.0);
    assert!((m.bulge_factor() - 1.2).abs() < 1e-6);
    m.set_activation(5.0); // clamps
    assert_eq!(m.activation, 1.0);

    let mut influences = vec![
        SkinInfluence { joint: 2, weight: 0.5 },
        SkinInfluence { joint: 3, weight: 0.5 },
    ];
    m.adjust_weights(&mut influences);
    let w3 = influences.iter().find(|i| i.joint == 3).unwrap().weight;
    assert!(w3 > 0.5, "weight pulled toward muscle joint: {w3}");
    let sum: f32 = influences.iter().map(|i| i.weight).sum();
    assert!((sum - 1.0).abs() < 1e-6);

    let p = m.apply_bulge([0.0; 3], [1.0, 0.0, 0.0], 1.0, 0.1);
    assert!((p[0] - 0.02).abs() < 1e-6);
}

#[test]
fn normalize_weights_handles_degenerate_input() {
    let mut w = vec![
        SkinInfluence { joint: 1, weight: 2.0 },
        SkinInfluence { joint: 2, weight: 2.0 },
    ];
    normalize_weights(&mut w);
    assert!((w[0].weight - 0.5).abs() < 1e-6);
    let mut empty: Vec<SkinInfluence> = Vec::new();
    normalize_weights(&mut empty);
    assert_eq!(empty.len(), 1);
    assert_eq!(empty[0].weight, 1.0);
}

#[test]
fn wrinkle_factor_and_tendon() {
    assert_eq!(wrinkle_factor(0.1, 0.2, 2.0), 0.0); // under rest
    assert_eq!(wrinkle_factor(2.0, 0.2, 2.0), 1.0); // full bend
    let mid = wrinkle_factor(1.1, 0.2, 2.0);
    assert!(mid > 0.4 && mid < 0.6);
    assert_eq!(wrinkle_displacement(0.0, 1.0, 10.0, 0.01), 0.0);
    assert!(wrinkle_displacement(1.0, 0.157, 10.0, 0.01).abs() > 0.0);

    assert!(tendon_tension(1.0, 0.2, 10.0) > tendon_tension(0.0, 0.0, 10.0));
    assert_eq!(tendon_tension(0.0, -0.5, 10.0), 0.0);
    assert!(tendon_tension(1.0, 1.0, 100.0) <= 2.0);
}

// ---- weathering ----

#[test]
fn dirt_blood_sweat_accumulate_and_wash_off() {
    let mut w = CharacterWeathering::new();
    let env = WeatheringEnvironment {
        dirt_exposure: 1.0,
        blood_exposure: 1.0,
        exertion: 1.0,
        ..Default::default()
    };
    w.step(4.0, &env);
    assert!(w.dirt > 0.2 && w.blood > 0.5 && w.sweat > 0.5, "{w:?}");
    assert!(w.grime() > 0.3);
    w.wash(1.0);
    assert!(w.dirt < 0.05 && w.blood < 0.05 && w.sweat < 0.01);
    assert_eq!(w.days_since_wash, 0.0);
}

#[test]
fn rain_soaks_cloth_and_wet_cloth_is_heavier_for_xpbd() {
    let mut w = CharacterWeathering::new();
    let dry_factor = w.cloth.xpbd_inverse_mass_factor();
    assert_eq!(dry_factor, 1.0);
    w.step(
        3.0,
        &WeatheringEnvironment {
            rain: 1.0,
            ..Default::default()
        },
    );
    assert!(w.cloth.wetness > 0.8);
    assert!(w.cloth.weight_factor() > 1.6);
    assert!(w.cloth.xpbd_inverse_mass_factor() < 0.65);
    assert!(w.cloth.mass_kg(2.0) > 3.2);
    assert!(w.cloth.stiffness_factor() < 1.0, "wet cloth clings");
    // Drying in dry air.
    w.step(24.0, &WeatheringEnvironment::default());
    assert!(w.cloth.wetness < 0.2);
}

#[test]
fn swimming_washes_and_soaks() {
    let mut w = CharacterWeathering::new();
    w.dirt = 0.9;
    w.blood = 0.9;
    w.step(
        1.0,
        &WeatheringEnvironment {
            swimming: true,
            ..Default::default()
        },
    );
    assert!(w.dirt < 0.3 && w.blood < 0.3);
    assert_eq!(w.cloth.wetness, 1.0);
}

#[test]
fn hair_and_beard_grow_over_game_days() {
    let mut w = CharacterWeathering::new();
    w.shave();
    let hair0 = w.hair_length_mm;
    w.step(24.0 * 30.0, &WeatheringEnvironment::default());
    assert!((w.hair_length_mm - hair0 - 0.35 * 30.0).abs() < 1e-6);
    assert!((w.beard_length_mm - 0.30 * 30.0).abs() < 1e-6);
    assert_eq!(w.beard_stage(), 2); // 9mm = short
    w.trim_beard(2.0);
    assert_eq!(w.beard_stage(), 1);
    w.shave();
    assert_eq!(w.beard_stage(), 0);
    w.cut_hair(10.0);
    assert_eq!(w.hair_length_mm, 10.0);
    w.cut_hair(9999.0); // cutting never grows
    assert_eq!(w.hair_length_mm, 10.0);
}

#[test]
fn weathering_clamps_and_sweat_dries_when_idle() {
    let mut w = CharacterWeathering::new();
    w.sweat = 1.0;
    w.step(10.0, &WeatheringEnvironment::default());
    assert!(w.sweat < 0.6);
    let cloth = ClothState {
        wetness: 5.0,
        dirt: -1.0,
    };
    assert!((cloth.weight_factor() - 1.8).abs() < 1e-9);
    w.step(f64::NAN, &WeatheringEnvironment::default());
    assert!(w.dirt.is_finite());
}
