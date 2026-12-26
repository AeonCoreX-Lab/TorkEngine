use std::time::Instant;
use tork_physics::{BodyDesc, PhysicsWorld, RapierWorld, Shape, Vec3};
fn main() {
    let mut w = RapierWorld::earth();
    w.add_body(BodyDesc::fixed(
        Shape::Box { half_extents: Vec3(100.0, 0.5, 100.0) }, Vec3(0.0, -0.5, 0.0)));
    // 1000 balls in a grid stack.
    for i in 0..1000 {
        let x = (i % 20) as f32 * 1.1 - 11.0;
        let z = ((i / 20) % 20) as f32 * 1.1 - 11.0;
        let y = 1.0 + (i / 400) as f32 * 1.1;
        w.add_body(BodyDesc::dynamic(Shape::Ball { radius: 0.5 }, Vec3(x, y, z)));
    }
    let start = Instant::now();
    for _ in 0..120 { w.step(1.0 / 60.0); }
    let total_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("BENCH bodies={} steps=120 total_ms={:.2} per_step_ms={:.3}",
        w.body_count(), total_ms, total_ms / 120.0);
    println!("BENCH_OK");
}
