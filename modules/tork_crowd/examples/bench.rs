//! Bench: 1000 agents in antipodal flow, sequential vs parallel.
//! Run: cargo run --release --example bench

use std::time::Instant;
use tork_crowd::{Agent, CrowdSettings, CrowdWorld, Vec2};

fn build(n: usize) -> CrowdWorld {
    let mut w = CrowdWorld::new(CrowdSettings::default());
    // Grid of agents on the left walking right, interleaved with
    // agents on the right walking left (counterflow at density).
    let cols = 25;
    for i in 0..n {
        let row = (i / cols) as f32;
        let col = (i % cols) as f32;
        if i % 2 == 0 {
            let pos = Vec2::new(-30.0 + col * 1.2, -24.0 + row * 1.2);
            w.add_agent(Agent::new(pos, Vec2::new(30.0, pos.y), 0.3, 1.5));
        } else {
            let pos = Vec2::new(30.0 - col * 1.2, -23.4 + row * 1.2);
            w.add_agent(Agent::new(pos, Vec2::new(-30.0, pos.y), 0.3, 1.5));
        }
    }
    w
}

fn bench(name: &str, mut w: CrowdWorld, parallel_threads: usize) {
    let dt = 1.0 / 60.0;
    for _ in 0..60 {
        // Warm up into the dense counterflow regime.
        if parallel_threads > 1 {
            w.step_parallel(dt, parallel_threads);
        } else {
            w.step(dt);
        }
    }
    let steps = 300;
    let t = Instant::now();
    for _ in 0..steps {
        if parallel_threads > 1 {
            w.step_parallel(dt, parallel_threads);
        } else {
            w.step(dt);
        }
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    println!(
        "{name}: {} agents, {ms:.3} ms/step ({:.0} steps/s), arrived {}",
        w.agents.len(),
        1000.0 / ms,
        w.arrived_count()
    );
}

fn main() {
    bench("crowd1000 seq", build(1000), 1);
    bench("crowd1000 par4", build(1000), 4);
    bench("crowd250 seq", build(250), 1);
}
