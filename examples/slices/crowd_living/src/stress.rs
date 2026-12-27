//! 10k-agent ORCA stress measurement (counterflow) plus a
//! sequential-vs-parallel bit-identity check. Timing is measured on
//! the machine running the slice and printed, never hard-coded.

use std::time::Instant;
use tork_crowd::{Agent, CrowdSettings, CrowdWorld, Vec2};

pub struct StressReport {
    pub agents: usize,
    pub steps: usize,
    pub ms_per_step: f64,
    pub mean_displacement_m: f32,
}

fn build(n_side: usize) -> CrowdWorld {
    let mut world = CrowdWorld::new(CrowdSettings::default());
    for i in 0..n_side {
        for j in 0..n_side {
            let x = 2.0 + i as f32 * 1.2;
            let y = 2.0 + j as f32 * 1.2;
            // Mirrored goal: every agent crosses the whole field.
            let goal = Vec2::new(2.0 + (n_side - 1 - i) as f32 * 1.2, y);
            world.add_agent(Agent::new(Vec2::new(x, y), goal, 0.3, 1.4));
        }
    }
    world
}

pub fn run() -> StressReport {
    // Parallel step must be bit-identical to sequential (1k agents).
    let mut seq = build(32);
    let mut par = build(32);
    for _ in 0..10 {
        seq.step(1.0 / 30.0);
        par.step_parallel(1.0 / 30.0, 4);
    }
    for (a, b) in seq.agents.iter().zip(&par.agents) {
        assert_eq!(a.pos.x.to_bits(), b.pos.x.to_bits(), "parallel == sequential (x)");
        assert_eq!(a.pos.y.to_bits(), b.pos.y.to_bits(), "parallel == sequential (y)");
    }

    // 10,000 agents, 30 steps at 30 Hz, 4 worker threads.
    let mut world = build(100);
    let starts: Vec<Vec2> = world.agents.iter().map(|a| a.pos).collect();
    let steps = 30;
    let t0 = Instant::now();
    for _ in 0..steps {
        world.step_parallel(1.0 / 30.0, 4);
    }
    let elapsed = t0.elapsed();
    let mean_displacement = world
        .agents
        .iter()
        .zip(&starts)
        .map(|(a, s)| a.pos.distance(*s))
        .sum::<f32>()
        / world.agents.len() as f32;
    assert!(world.agents.iter().all(|a| a.pos.x.is_finite() && a.pos.y.is_finite()));
    StressReport {
        agents: world.agents.len(),
        steps,
        ms_per_step: elapsed.as_secs_f64() * 1000.0 / steps as f64,
        mean_displacement_m: mean_displacement,
    }
}
