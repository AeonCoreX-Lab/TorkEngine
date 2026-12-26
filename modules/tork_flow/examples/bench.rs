//! Quick CPU cost check: rising plume at two grid sizes.
//! Run: `cargo run --release --example bench`

use std::time::Instant;
use tork_flow::{Emitter, FlowGrid, FlowSettings, Vec3};

fn run(dims: [usize; 3]) {
    let cell = 0.1;
    let size = Vec3::new(dims[0] as f32, dims[1] as f32, dims[2] as f32) * cell;
    let mut grid = FlowGrid::new(dims, cell, FlowSettings::default());
    grid.add_emitter(
        Emitter::sphere(
            Vec3::new(size.x * 0.5, 0.3, size.z * 0.5),
            0.25,
            5.0,
            4.0,
        )
        .with_velocity(Vec3::new(0.0, 0.6, 0.0)),
    );
    let frames = 60;
    let t = Instant::now();
    grid.step_batch(frames, 1.0 / 60.0);
    let elapsed = t.elapsed();
    let stats = grid.stats();
    println!(
        "{:?} ({} cells): {:.2} ms/frame, total density {:.4}, com y {:.2}, max speed {:.2}",
        dims,
        dims[0] * dims[1] * dims[2],
        elapsed.as_secs_f64() * 1000.0 / frames as f64,
        stats.total_density,
        stats.center_of_mass.y,
        stats.max_speed
    );
}

fn main() {
    run([24, 32, 24]);
    run([32, 48, 32]);
    run([48, 64, 48]);
}
