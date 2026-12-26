use tork_crowd::{Agent, Bounds, CrowdSettings, CrowdWorld, Obstacle, Vec2};

const DT: f32 = 1.0 / 60.0;

fn run(world: &mut CrowdWorld, steps: usize) -> f32 {
    // Returns the worst (smallest) pairwise gap seen during the run.
    let mut worst = f32::INFINITY;
    for _ in 0..steps {
        world.step(DT);
        worst = worst.min(world.min_pair_gap());
    }
    worst
}

#[test]
fn head_on_swap() {
    // Two agents swap places through each other, exactly head-on
    // (the symmetric case that deadlocks naive avoidance).
    let mut w = CrowdWorld::new(CrowdSettings::default());
    w.add_agent(Agent::new(Vec2::new(-4.0, 0.0), Vec2::new(4.0, 0.0), 0.3, 1.5));
    w.add_agent(Agent::new(Vec2::new(4.0, 0.0), Vec2::new(-4.0, 0.0), 0.3, 1.5));
    let worst_gap = run(&mut w, 60 * 12);
    assert_eq!(w.arrived_count(), 2, "both agents should reach their goals");
    assert!(worst_gap >= -0.01, "discs overlapped: worst gap {worst_gap}");
}

#[test]
fn corridor_counterflow() {
    // Narrow corridor (2.4 m wide), five agents each way. They must
    // form lanes / squeeze past without leaving the walls or
    // overlapping.
    let mut w = CrowdWorld::new(CrowdSettings::default());
    w.bounds = Some(Bounds::new(Vec2::new(-12.0, -1.2), Vec2::new(12.0, 1.2)));
    for i in 0..5 {
        let x = -8.0 + i as f32 * 1.0;
        let y = if i % 2 == 0 { -0.5 } else { 0.5 };
        // Distinct goals (staggered like the starts): agents sharing
        // one goal point can never all settle on it.
        w.add_agent(Agent::new(Vec2::new(x, y), Vec2::new(8.0 + i as f32, y), 0.3, 1.4));
        w.add_agent(Agent::new(Vec2::new(-x, -y), Vec2::new(-8.0 - i as f32, -y), 0.3, 1.4));
    }
    let worst_gap = run(&mut w, 60 * 30);
    for a in &w.agents {
        assert!(a.pos.y.abs() <= 1.2 - a.radius + 0.01, "agent escaped corridor: {:?}", a.pos);
    }
    assert!(worst_gap >= -0.02, "discs overlapped: worst gap {worst_gap}");
    assert!(w.arrived_count() >= 8, "most agents should arrive, got {}", w.arrived_count());
}

#[test]
fn crowd_convergence_circle() {
    // Classic antipodal circle: 40 agents on a ring, each heading to
    // the opposite side — everyone crosses the centre at once.
    let n = 40;
    let mut w = CrowdWorld::new(CrowdSettings {
        neighbour_dist: 10.0,
        max_neighbours: 20,
        ..CrowdSettings::default()
    });
    for i in 0..n {
        let a = i as f32 * std::f32::consts::TAU / n as f32;
        let pos = Vec2::new(a.cos(), a.sin()) * 9.0;
        w.add_agent(Agent::new(pos, -pos, 0.3, 1.5));
    }
    let worst_gap = run(&mut w, 60 * 40);
    assert!(worst_gap >= -0.02, "discs overlapped: worst gap {worst_gap}");
    assert!(
        w.arrived_count() >= 38,
        "nearly all agents should arrive, got {}/{n}",
        w.arrived_count()
    );
}

#[test]
fn no_overlap_invariant_dense_flow() {
    // Two dense blocks walk through each other; check the invariant
    // every single step, not just at the end.
    let mut w = CrowdWorld::new(CrowdSettings {
        max_neighbours: 16,
        ..CrowdSettings::default()
    });
    for row in 0..4 {
        for col in 0..6 {
            let y = -1.5 + row as f32;
            w.add_agent(Agent::new(
                Vec2::new(-6.0 - col as f32, y),
                Vec2::new(6.0 + col as f32, y),
                0.3,
                1.3,
            ));
            w.add_agent(Agent::new(
                Vec2::new(6.0 + col as f32, y + 0.5),
                Vec2::new(-6.0 - col as f32, y + 0.5),
                0.3,
                1.3,
            ));
        }
    }
    for step in 0..60 * 45 {
        w.step(DT);
        let gap = w.min_pair_gap();
        assert!(gap >= -0.02, "overlap at step {step}: gap {gap}");
    }
    assert!(w.arrived_count() >= 44, "got {}/48 arrived", w.arrived_count());
}

#[test]
fn obstacle_avoidance() {
    // One agent, one big static obstacle dead ahead: it must go
    // around, never through, and still arrive.
    let mut w = CrowdWorld::new(CrowdSettings::default());
    w.add_obstacle(Obstacle::new(Vec2::ZERO, 1.0));
    w.add_agent(Agent::new(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0), 0.3, 1.5));
    let mut worst_clearance = f32::INFINITY;
    for _ in 0..60 * 20 {
        w.step(DT);
        let a = &w.agents[0];
        worst_clearance = worst_clearance.min(a.pos.length() - 1.0 - a.radius);
    }
    assert!(worst_clearance >= -0.01, "agent clipped obstacle: {worst_clearance}");
    assert_eq!(w.arrived_count(), 1);
}

#[test]
fn deterministic_and_parallel_identical() {
    let build = || {
        let mut w = CrowdWorld::new(CrowdSettings::default());
        // Deterministic pseudo-random scatter (LCG, fixed seed).
        let mut seed = 0x1234_5678u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        for _ in 0..200 {
            let pos = Vec2::new(rand() * 40.0 - 20.0, rand() * 40.0 - 20.0);
            let goal = Vec2::new(rand() * 40.0 - 20.0, rand() * 40.0 - 20.0);
            w.add_agent(Agent::new(pos, goal, 0.3, 1.5));
        }
        w
    };
    let mut a = build();
    let mut b = build();
    let mut c = build();
    for _ in 0..300 {
        a.step(DT);
        b.step(DT);
        c.step_parallel(DT, 4);
    }
    for i in 0..200 {
        assert_eq!(a.agents[i].pos, b.agents[i].pos, "run-to-run divergence at {i}");
        assert_eq!(a.agents[i].pos, c.agents[i].pos, "parallel divergence at {i}");
        assert_eq!(a.agents[i].vel, c.agents[i].vel, "parallel vel divergence at {i}");
    }
}

#[test]
fn speed_limit_respected() {
    let mut w = CrowdWorld::new(CrowdSettings::default());
    for i in 0..20 {
        let a = i as f32 * std::f32::consts::TAU / 20.0;
        let pos = Vec2::new(a.cos(), a.sin()) * 5.0;
        w.add_agent(Agent::new(pos, -pos, 0.3, 1.2));
    }
    for _ in 0..600 {
        w.step(DT);
        for agent in &w.agents {
            assert!(agent.vel.length() <= agent.max_speed + 1e-4);
        }
    }
}
