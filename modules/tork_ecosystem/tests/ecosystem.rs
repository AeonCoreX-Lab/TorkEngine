use tork_ecosystem::*;

#[test]
fn rng_is_deterministic_and_bounded() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    for _ in 0..1000 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    let mut c = Rng::new(7);
    for _ in 0..1000 {
        let v = c.next_f32();
        assert!((0.0..1.0).contains(&v));
        assert!(c.below(5) < 5);
    }
    assert_ne!(Rng::new(1).next_u64(), Rng::new(2).next_u64());
}

#[test]
fn utility_picks_hungry_eat_over_sleep() {
    // inputs: [hunger_need, tiredness]
    let eat = Behaviour::new("eat", vec![Consideration::new(0, Curve::Power(2.0), 1.0)]);
    let sleep = Behaviour::new("sleep", vec![Consideration::new(1, Curve::Linear, 1.0)]);
    let behaviours = vec![eat, sleep];
    assert_eq!(choose(&behaviours, &[0.95, 0.2], None, 0.0), Some(0));
    assert_eq!(choose(&behaviours, &[0.1, 0.9], None, 0.0), Some(1));
    // Inertia keeps the current behaviour on a near tie.
    assert_eq!(choose(&behaviours, &[0.7, 0.52], Some(0), 0.1), Some(0));
    // A zero consideration vetoes.
    let veto = Behaviour::new("x", vec![
        Consideration::new(0, Curve::Linear, 1.0),
        Consideration::new(1, Curve::Linear, 1.0),
    ]);
    assert_eq!(veto.score(&[1.0, 0.0]), 0.0);
}

#[test]
fn goap_finds_cheapest_plan() {
    // facts: 0 has_axe, 1 tree_down, 2 has_wood, 3 fire_lit
    let actions = vec![
        Action::new("get_axe", 2.0).sets(0, true),
        Action::new("chop", 3.0).requires(0, true).sets(1, true).sets(2, true),
        Action::new("buy_wood", 10.0).sets(2, true),
        Action::new("light", 1.0).requires(2, true).sets(3, true),
    ];
    let goal_mask = 1u64 << 3;
    let p = plan(State::new(), goal_mask, goal_mask, &actions, 10_000).unwrap();
    let names: Vec<_> = p.actions.iter().map(|&i| actions[i].name).collect();
    assert_eq!(names, vec!["get_axe", "chop", "light"]);
    assert_eq!(p.total_cost, 6.0);
    // Already satisfied -> empty plan.
    let mut s = State::new();
    s.set(3, true);
    assert!(plan(s, goal_mask, goal_mask, &actions, 100).unwrap().actions.is_empty());
    // Impossible goal -> None.
    assert!(plan(State::new(), 1 << 9, 1 << 9, &actions, 1000).is_none());
}

#[test]
fn routine_wraps_midnight_and_jitter_shifts() {
    let r = Routine::new(vec![
        RoutineBlock::new(22.0, 6.0, Activity::Sleep, 1),
        RoutineBlock::new(6.0, 8.0, Activity::Eat, 2),
        RoutineBlock::new(8.0, 17.0, Activity::Work, 3),
    ]);
    assert_eq!(r.activity_at(23.0 * 60.0), Activity::Sleep);
    assert_eq!(r.activity_at(3.0 * 60.0), Activity::Sleep);
    assert_eq!(r.activity_at(7.0 * 60.0), Activity::Eat);
    assert_eq!(r.activity_at(12.0 * 60.0), Activity::Work);
    assert_eq!(r.activity_at(19.0 * 60.0), Activity::Idle);
    assert_eq!(r.minutes_until_change(12.0 * 60.0), 300.0);
    let mut late = r.clone();
    late.jitter_minutes = 60.0;
    assert_eq!(late.activity_at(6.5 * 60.0), Activity::Sleep);
    assert_eq!(r.activity_at(6.5 * 60.0), Activity::Eat);
}

#[test]
fn clock_advances_and_daylight_peaks_at_noon() {
    let mut clock = WorldClock::new(6.0, 1.0); // 1 game minute / real second
    clock.advance(60.0);
    assert!((clock.hour() - 7.0).abs() < 0.01);
    let noon = WorldClock::new(12.0, 1.0);
    assert!(noon.daylight() > 0.99);
    assert_eq!(WorldClock::new(0.0, 1.0).daylight(), 0.0);
}

#[test]
fn abstract_sim_promotes_demotes_with_hysteresis() {
    let routine = Routine::new(vec![RoutineBlock::new(0.0, 0.0, Activity::Patrol, 0)]);
    let mut eco = Ecosystem::new(SimSettings::default());
    eco.add(Agent::new(1, [10.0, 0.0, 0.0], routine.clone(), 99));
    eco.add(Agent::new(2, [500.0, 0.0, 0.0], routine, 99));
    let ev = eco.tick([0.0, 0.0, 0.0], 600.0, 5.0);
    assert_eq!(ev.promoted, 1);
    assert_eq!(eco.full_count(), 1);
    // Move player to 100m from agent 1: inside demote radius, stays full.
    eco.agents[0].pos = [0.0, 0.0, 0.0];
    let ev = eco.tick([100.0, 0.0, 0.0], 605.0, 5.0);
    assert_eq!(ev.demoted, 0);
    assert_eq!(eco.full_count(), 1);
    // Beyond demote radius -> demoted; needs kept ticking meanwhile.
    let hunger_before = eco.agents[0].hunger;
    let ev = eco.tick([500.0, 0.0, 0.0], 610.0, 60.0);
    assert_eq!(ev.demoted, 1);
    assert!(eco.agents[0].hunger < hunger_before);
}

#[test]
fn abstract_sim_is_deterministic() {
    let run = || {
        let routine = Routine::new(vec![RoutineBlock::new(0.0, 0.0, Activity::Patrol, 0)]);
        let mut eco = Ecosystem::new(SimSettings::default());
        for i in 0..20 {
            eco.add(Agent::new(i, [i as f32 * 30.0, 0.0, 0.0], routine.clone(), 1234));
        }
        for t in 0..50 {
            eco.tick([0.0, 0.0, 0.0], 600.0 + t as f32 * 5.0, 5.0);
        }
        eco.agents.iter().map(|a| (a.pos[0].to_bits(), a.hunger.to_bits())).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}
