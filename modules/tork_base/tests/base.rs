use std::collections::BTreeMap;
use tork_base::breeding::{breed, BreedingConfig, Parent, Trait};
use tork_base::capture::{
    attempt_capture, capture_probability, expected_attempts, CaptureParams, StatusEffect,
};
use tork_base::jobboard::{
    plan_haulage, BaseResources, Creature, HaulTask, Job, JobBoard, WorkKind,
};
use tork_base::offscreen::{simulate_offline, Facility};
use tork_base::replication::{decode_ops, DecodeError, DeltaOp, ReplicationState, Value};

fn creature(id: u32, kind: WorkKind, level: u8) -> Creature {
    Creature::new(id, "critter").with_suitability(kind, level)
}

// ---- job board ----

#[test]
fn best_suitability_wins_the_job() {
    let mut board = JobBoard::new(BaseResources {
        food_units: 10.0,
        beds: 2,
    });
    board.add_creature(creature(1, WorkKind::Mining, 2));
    board.add_creature(creature(2, WorkKind::Mining, 5));
    board.add_creature(creature(3, WorkKind::Watering, 5));
    board.add_job(Job::new(10, WorkKind::Mining, 5, 100.0));
    let report = board.assign();
    assert_eq!(report.assignments, vec![(10, 2)]);
    assert!(report.unfilled_jobs.is_empty());
}

#[test]
fn priority_order_and_unfilled_jobs() {
    let mut board = JobBoard::new(BaseResources::default());
    board.add_creature(creature(1, WorkKind::Mining, 3));
    board.add_job(Job::new(10, WorkKind::Mining, 1, 100.0)); // low
    board.add_job(Job::new(11, WorkKind::Mining, 9, 100.0)); // high
    board.add_job(Job::new(12, WorkKind::Cooking, 9, 100.0)); // nobody can
    let report = board.assign();
    assert_eq!(report.assignments, vec![(11, 1)]);
    assert!(report.unfilled_jobs.contains(&10));
    assert!(report.unfilled_jobs.contains(&12));
}

#[test]
fn required_level_is_enforced() {
    let mut board = JobBoard::new(BaseResources::default());
    board.add_creature(creature(1, WorkKind::Medicine, 2));
    let mut job = Job::new(10, WorkKind::Medicine, 5, 50.0);
    job.required_level = 4;
    board.add_job(job);
    let report = board.assign();
    assert!(report.assignments.is_empty());
    assert_eq!(report.unfilled_jobs, vec![10]);
}

#[test]
fn hungry_creature_eats_instead_of_working() {
    let mut board = JobBoard::new(BaseResources {
        food_units: 1.0,
        beds: 0,
    });
    let mut hungry = creature(1, WorkKind::Mining, 5);
    hungry.satiety = 0.1;
    board.add_creature(hungry);
    board.add_job(Job::new(10, WorkKind::Mining, 5, 100.0));
    let report = board.assign();
    assert_eq!(report.eating, vec![1]);
    assert!(report.assignments.is_empty());
    assert_eq!(board.resources.food_units, 0.0);
    assert_eq!(board.creature(1).unwrap().satiety, 1.0);
    // Next pass the fed creature can work.
    let report2 = board.assign();
    assert_eq!(report2.assignments, vec![(10, 1)]);
}

#[test]
fn exhausted_creature_sleeps_and_beds_are_limited() {
    let mut board = JobBoard::new(BaseResources {
        food_units: 0.0,
        beds: 1,
    });
    for id in [1, 2] {
        let mut c = creature(id, WorkKind::Mining, 3);
        c.energy = 0.05;
        board.add_creature(c);
    }
    board.add_job(Job::new(10, WorkKind::Mining, 5, 100.0));
    let report = board.assign();
    assert_eq!(report.sleeping.len(), 1);
    assert_eq!(report.unmet.len(), 1, "second creature has no bed");
    assert!(report.assignments.is_empty());
}

#[test]
fn no_food_means_unmet_need_not_work() {
    let mut board = JobBoard::new(BaseResources::default());
    let mut hungry = creature(1, WorkKind::Mining, 5);
    hungry.satiety = 0.0;
    board.add_creature(hungry);
    board.add_job(Job::new(10, WorkKind::Mining, 5, 100.0));
    let report = board.assign();
    assert_eq!(report.unmet, vec![1]);
    assert!(report.assignments.is_empty());
}

#[test]
fn work_progresses_and_completes() {
    let mut board = JobBoard::new(BaseResources {
        food_units: 10.0,
        beds: 1,
    });
    board.add_creature(creature(1, WorkKind::Mining, 5)); // 50 units/hr
    board.add_job(Job::new(10, WorkKind::Mining, 5, 100.0));
    board.assign();
    assert!(board.step(1.0).is_empty());
    assert_eq!(board.job(10).unwrap().work_remaining, 50.0);
    let done = board.step(1.0);
    assert_eq!(done, vec![10]);
    assert_eq!(board.job_count(), 0);
    // Working burned needs.
    assert!(board.creature(1).unwrap().satiety < 1.0);
    assert!(board.creature(1).unwrap().energy < 1.0);
}

#[test]
fn haulage_splits_loads_by_capacity() {
    let mut carrier = creature(1, WorkKind::Hauling, 3);
    carrier.carry_capacity_kg = 30.0;
    let task = HaulTask {
        id: 7,
        item_id: 42,
        kg: 100.0,
        from: [0.0, 0.0, 0.0],
        to: [300.0, 0.0, 400.0], // 500 units away
        priority: 5,
    };
    let plan = plan_haulage(&[carrier], &[task]);
    assert_eq!(plan.assignments.len(), 1);
    let a = &plan.assignments[0];
    assert_eq!(a.trips, 4); // ceil(100/30)
    assert_eq!(a.last_load_kg, 10.0);
    assert_eq!(a.round_trip_distance, 1000.0);
    assert!(a.eta_hours > 0.0);
    assert_eq!(plan.total_trips, 4);
    assert_eq!(plan.makespan_hours, a.eta_hours);
}

#[test]
fn haulage_picks_fastest_and_reports_unassigned() {
    let mut slow = creature(1, WorkKind::Hauling, 1);
    slow.carry_capacity_kg = 10.0;
    let mut fast = creature(2, WorkKind::Hauling, 5);
    fast.carry_capacity_kg = 100.0;
    fast.speed = 2.0;
    let no_skill = creature(3, WorkKind::Mining, 5);
    let tasks = vec![
        HaulTask {
            id: 1,
            item_id: 1,
            kg: 50.0,
            from: [0.0; 3],
            to: [100.0, 0.0, 0.0],
            priority: 5,
        },
        HaulTask {
            id: 2,
            item_id: 1,
            kg: 50.0,
            from: [0.0; 3],
            to: [100.0, 0.0, 0.0],
            priority: 1,
        },
        HaulTask {
            id: 3,
            item_id: 1,
            kg: 50.0,
            from: [0.0; 3],
            to: [100.0, 0.0, 0.0],
            priority: 1,
        },
    ];
    let plan = plan_haulage(&[slow, fast, no_skill], &tasks);
    // Highest priority task goes to the fast carrier.
    let first = plan.assignments.iter().find(|a| a.task_id == 1).unwrap();
    assert_eq!(first.creature_id, 2);
    assert_eq!(plan.assignments.len(), 2);
    assert_eq!(plan.unassigned_tasks.len(), 1);
}

// ---- capture ----

#[test]
fn capture_probability_rewards_weakening_and_status() {
    let base = CaptureParams {
        base_rate: 0.2,
        ..CaptureParams::default()
    };
    let full = capture_probability(&base);
    let weakened = capture_probability(&CaptureParams {
        health_fraction: 0.1,
        ..base
    });
    let asleep = capture_probability(&CaptureParams {
        health_fraction: 0.1,
        status: StatusEffect::Asleep,
        ..base
    });
    assert!(weakened > full);
    assert!(asleep > weakened);
    assert!(asleep <= 0.95);
}

#[test]
fn capture_probability_is_clamped() {
    let easy = CaptureParams {
        base_rate: 1.0,
        health_fraction: 0.0,
        status: StatusEffect::Frozen,
        device_multiplier: 4.0,
        unaware: true,
        level_difference: -20,
    };
    assert_eq!(capture_probability(&easy), 0.95);
    let hard = CaptureParams {
        base_rate: 0.0,
        ..CaptureParams::default()
    };
    assert_eq!(capture_probability(&hard), 0.01);
    assert!(expected_attempts(&hard) > 50.0);
}

#[test]
fn capture_attempt_is_seeded_and_shakes_bounded() {
    let params = CaptureParams {
        health_fraction: 0.2,
        status: StatusEffect::Paralyzed,
        ..CaptureParams::default()
    };
    let a = attempt_capture(&params, 12345);
    let b = attempt_capture(&params, 12345);
    assert_eq!(a, b, "same seed, same outcome");
    assert!(a.shakes <= 4);
    assert_eq!(a.captured, a.shakes == 4);
    // Over many seeds the success rate tracks p.
    let p = capture_probability(&params);
    let trials = 4000;
    let wins = (0..trials)
        .filter(|s| attempt_capture(&params, *s).captured)
        .count();
    let rate = wins as f64 / trials as f64;
    assert!((rate - p).abs() < 0.04, "rate={rate} p={p}");
}

// ---- breeding ----

fn parents() -> (Parent, Parent) {
    (
        Parent::new(
            7,
            vec![Trait::new(1, 2), Trait::new(2, 1), Trait::new(3, -1)],
            [20, 25, 10, 15],
        ),
        Parent::new(
            7,
            vec![Trait::new(2, 3), Trait::new(4, 1)],
            [22, 18, 28, 12],
        ),
    )
}

#[test]
fn breeding_is_deterministic_from_seed() {
    let (a, b) = parents();
    let config = BreedingConfig {
        mutation_pool: vec![90, 91],
        ..Default::default()
    };
    let x = breed(&a, &b, &config, 777);
    let y = breed(&a, &b, &config, 777);
    assert_eq!(x, y);
    assert_eq!(x.seed, 777);
    assert_eq!(x.species_id, 7);
    assert!(!x.hybrid);
    assert!(x.traits.len() <= 4);
    // No duplicate trait ids.
    let mut ids: Vec<u32> = x.traits.iter().map(|t| t.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), x.traits.len());
    assert!(x.stats.iter().all(|s| *s <= 31));
}

#[test]
fn breeding_varies_with_seed_and_inherits_parent_traits() {
    let (a, b) = parents();
    let config = BreedingConfig {
        mutation_chance: 0.0,
        ..Default::default()
    };
    let mut outcomes = std::collections::BTreeSet::new();
    for seed in 0..50 {
        let child = breed(&a, &b, &config, seed);
        assert!(!child.mutated);
        for t in &child.traits {
            assert!([1, 2, 3, 4].contains(&t.id), "only parental traits");
        }
        // Shared trait 2 keeps the higher tier.
        if let Some(t) = child.traits.iter().find(|t| t.id == 2) {
            assert_eq!(t.tier, 3);
        }
        outcomes.insert(format!("{:?}", child.traits));
    }
    assert!(outcomes.len() > 3, "seeds should vary inheritance");
}

#[test]
fn breeding_mutation_and_hybrid() {
    let (a, _) = parents();
    let other = Parent::new(9, vec![Trait::new(5, 1)], [10, 10, 10, 10]);
    let config = BreedingConfig {
        max_traits: 5,
        mutation_chance: 1.0,
        mutation_pool: vec![90],
        trait_inherit_chance: 1.0,
        ..Default::default()
    };
    let child = breed(&a, &other, &config, 42);
    assert!(child.hybrid);
    assert_eq!(child.species_id, 7); // lower id
    assert!(child.mutated);
    assert!(child.traits.iter().any(|t| t.id == 90));
}

// ---- off-screen production ----

#[test]
fn offline_production_consumes_and_produces() {
    // Smelter: 2 ore/hr -> 1 ingot/hr, fully staffed.
    let facilities = vec![Facility::new(1, "smelter", Some((10, 2.0)), (11, 1.0), 1)];
    let mut inv: BTreeMap<u32, f64> = [(10, 100.0)].into_iter().collect();
    let report = simulate_offline(&facilities, &mut inv, 10.0, 72.0, 0.0, None, 0.0);
    assert_eq!(report.credited_hours, 10.0);
    assert!(!report.capped);
    assert_eq!(inv[&10], 80.0);
    assert_eq!(inv[&11], 10.0);
    assert_eq!(report.produced[&11], 10.0);
    assert_eq!(report.utilisation[&1], 1.0);
}

#[test]
fn offline_cap_and_input_starvation() {
    let facilities = vec![Facility::new(1, "smelter", Some((10, 2.0)), (11, 1.0), 1)];
    let mut inv: BTreeMap<u32, f64> = [(10, 10.0)].into_iter().collect();
    // A month offline, capped at 72h; ore runs out after 5h.
    let report = simulate_offline(&facilities, &mut inv, 24.0 * 30.0, 72.0, 0.0, None, 0.0);
    assert!(report.capped);
    assert_eq!(report.credited_hours, 72.0);
    assert_eq!(inv[&10], 0.0);
    assert!((inv[&11] - 5.0).abs() < 0.01, "ingots={}", inv[&11]);
    assert_eq!(report.starved_facilities, vec![1]);
    assert!(report.utilisation[&1] < 0.2);
}

#[test]
fn offline_power_shortage_and_staffing_scale_output() {
    let mut mill = Facility::new(1, "mill", None, (20, 10.0), 2);
    mill.workers_assigned = 1; // half staffed
    mill.power_required = 100.0;
    let mut inv: BTreeMap<u32, f64> = BTreeMap::new();
    // Half staffing x half power = quarter rate: 2.5/hr x 4h = 10.
    let report = simulate_offline(&[mill], &mut inv, 4.0, 72.0, 25.0, None, 0.0);
    assert!((inv[&20] - 10.0).abs() < 0.01, "out={}", inv[&20]);
    assert_eq!(report.power_limited_facilities, vec![1]);
}

#[test]
fn offline_worker_food_upkeep_and_hunger() {
    let facilities = vec![Facility::new(1, "farm", None, (30, 5.0), 2)];
    // 2 workers x 0.5 food/hr = 1/hr; only 2 food for a 10h absence.
    let mut inv: BTreeMap<u32, f64> = [(99, 2.0)].into_iter().collect();
    let report = simulate_offline(&facilities, &mut inv, 10.0, 72.0, 0.0, Some(99), 0.5);
    assert_eq!(inv[&99], 0.0);
    assert_eq!(report.consumed[&99], 2.0);
    // 2h full rate (10) + 8h half rate (20) = 30.
    assert!((inv[&30] - 30.0).abs() < 0.01, "crop={}", inv[&30]);
}

#[test]
fn offline_chained_facilities_feed_each_other() {
    let facilities = vec![
        Facility::new(1, "mine", None, (10, 2.0), 1),          // ore
        Facility::new(2, "smelter", Some((10, 2.0)), (11, 1.0), 1), // ingot
    ];
    let mut inv: BTreeMap<u32, f64> = BTreeMap::new();
    simulate_offline(&facilities, &mut inv, 10.0, 72.0, 0.0, None, 0.0);
    assert!(inv[&11] > 8.0, "ingots={}", inv[&11]);
    assert!(inv.get(&10).copied().unwrap_or(0.0) >= 0.0);
}

// ---- replication ----

#[test]
fn delta_contains_only_changed_fields() {
    let mut server = ReplicationState::new();
    server.set_field(1, 0, Value::Int(100));
    server.set_field(1, 1, Value::Text("alpha".into()));
    server.set_field(2, 0, Value::Int(7));
    let full = server.encode_full();
    let mut client = ReplicationState::new();
    client.apply_delta(&full).unwrap();
    assert!(server.content_eq(&client));

    // Drain the initial dirty flags, then change one field.
    server.encode_delta();
    assert!(!server.is_dirty());
    assert!(server.set_field(1, 0, Value::Int(90)));
    assert!(!server.set_field(1, 0, Value::Int(90)), "no-op set is not dirty");
    assert_eq!(server.dirty_count(), 1);
    let delta = server.encode_delta();
    assert!(!server.is_dirty());
    let ops = decode_ops(&delta).unwrap();
    assert_eq!(
        ops,
        vec![DeltaOp::Upsert {
            id: 1,
            fields: vec![(0, Value::Int(90))]
        }]
    );
    assert!(delta.len() < full.len());
    client.apply_delta(&delta).unwrap();
    assert!(server.content_eq(&client));
    assert_eq!(client.get(1, 0), Some(&Value::Int(90)));
}

#[test]
fn unchanged_world_encodes_to_empty_delta() {
    let mut state = ReplicationState::new();
    state.set_field(1, 0, Value::Bool(true));
    state.encode_delta();
    let delta = state.encode_delta();
    assert_eq!(decode_ops(&delta).unwrap().len(), 0);
    // Header + count + checksum only.
    assert_eq!(delta.len(), 4 + 1 + 4);
}

#[test]
fn removal_tombstone_replicates() {
    let mut server = ReplicationState::new();
    server.set_field(1, 0, Value::Int(1));
    server.set_field(2, 0, Value::Int(2));
    let mut client = ReplicationState::new();
    client.apply_delta(&server.encode_full()).unwrap();
    server.encode_delta();
    assert!(server.remove_entry(1));
    assert!(!server.remove_entry(99));
    let delta = server.encode_delta();
    assert_eq!(decode_ops(&delta).unwrap(), vec![DeltaOp::Remove { id: 1 }]);
    client.apply_delta(&delta).unwrap();
    assert!(!client.contains(1));
    assert!(client.contains(2));
    assert!(server.content_eq(&client));
}

#[test]
fn all_value_types_round_trip() {
    let mut server = ReplicationState::new();
    server.set_field(5, 0, Value::Int(-123456789));
    server.set_field(5, 1, Value::Float(3.25));
    server.set_field(5, 2, Value::Bool(true));
    server.set_field(5, 3, Value::Text("হ্যালো base".into()));
    server.set_field(5, 4, Value::Vec3([1.0, -2.5, 0.0]));
    let mut client = ReplicationState::new();
    client.apply_delta(&server.encode_delta()).unwrap();
    assert!(server.content_eq(&client));
    assert_eq!(client.get(5, 3), Some(&Value::Text("হ্যালো base".into())));
}

#[test]
fn corrupt_delta_is_rejected_not_panicked() {
    let mut state = ReplicationState::new();
    state.set_field(1, 0, Value::Int(42));
    let mut packet = state.encode_delta();
    assert_eq!(
        ReplicationState::new().apply_delta(&[]),
        Err(DecodeError::Truncated)
    );
    assert_eq!(
        ReplicationState::new().apply_delta(b"XXXX12345678"),
        Err(DecodeError::BadMagic)
    );
    let last = packet.len() - 5;
    packet[last] ^= 0xFF; // flip a body byte: checksum must catch it
    assert_eq!(
        ReplicationState::new().apply_delta(&packet),
        Err(DecodeError::BadChecksum)
    );
}

#[test]
fn replica_does_not_echo_applied_state() {
    let mut server = ReplicationState::new();
    server.set_field(1, 0, Value::Int(1));
    let mut client = ReplicationState::new();
    client.apply_delta(&server.encode_delta()).unwrap();
    assert!(!client.is_dirty());
    assert_eq!(decode_ops(&client.encode_delta()).unwrap().len(), 0);
}
