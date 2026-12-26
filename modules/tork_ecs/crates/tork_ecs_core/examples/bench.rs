//! ECS bench: typed query iteration, serial vs parallel, 10k/50k/100k.
//! Numbers are this machine only, for regression tracking.
use std::time::Instant;
use tork_ecs_core::World;

#[derive(Clone, Copy)]
struct Position(f32, f32);
#[derive(Clone, Copy)]
struct Velocity(f32, f32);
#[derive(Clone, Copy)]
struct Hunger(f32);

fn run(count: usize) {
    let mut world = World::new();
    let t0 = Instant::now();
    for i in 0..count {
        let e = world.spawn(Position(i as f32, 0.0));
        world.insert(e, Velocity(1.0, 2.0));
        world.insert(e, Hunger(0.0));
    }
    let spawn_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t0 = Instant::now();
    for _ in 0..60 {
        world.for_each_mut::<Position, Velocity>(|_e, pos, vel| {
            pos.0 += vel.0 / 60.0;
            pos.1 += vel.1 / 60.0;
        });
    }
    let serial_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
    let t0 = Instant::now();
    for _ in 0..60 {
        world.par_for_each_mut::<Position, Velocity>(|_e, pos, vel| {
            pos.0 += vel.0 / 60.0;
            pos.1 += vel.1 / 60.0;
        });
    }
    let par_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
    println!(
        "BENCH entities={count} spawn_ms={spawn_ms:.1} serial_step_ms={serial_ms:.3} parallel_step_ms={par_ms:.3} archetypes={}",
        world.archetype_count()
    );
}

fn main() {
    run(10_000);
    run(50_000);
    run(100_000);
    println!("BENCH_OK");
}
