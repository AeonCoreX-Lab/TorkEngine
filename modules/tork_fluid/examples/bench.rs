//! Bench: particle count vs ms per frame step (dt = 1/60,
//! default settings: 2 substeps x 3 iterations), dam-break block
//! settling in a box. Run: cargo run --release --example bench

use std::time::Instant;
use tork_fluid::{BoundaryBox, Fluid, FluidSettings, Vec3};

fn bench(cells: usize) {
    let s = FluidSettings::default().spacing;
    let side = cells as f32 * s;
    let mut fluid = Fluid::new(FluidSettings::default());
    fluid.set_boundary(Some(BoundaryBox::new(
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(side * 2.0, side * 2.0, side),
    )));
    fluid.add_block(
        Vec3::new(s * 0.5, s * 0.5, s * 0.5),
        Vec3::new(side - s * 0.5, side - s * 0.5, side - s * 0.5),
    );
    let n = fluid.particle_count();
    fluid.step_batch(10, 1.0 / 60.0); // warm-up / settle start
    let frames = 60;
    let start = Instant::now();
    fluid.step_batch(frames, 1.0 / 60.0);
    let ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let st = fluid.stats();
    println!(
        "BENCH fluid_particles={n} per_frame_ms={ms:.3} avg_neighbours={:.1} mean_density_err={:.4}",
        st.avg_neighbours, st.mean_density_error
    );
}

fn main() {
    for cells in [10usize, 16, 20, 25] {
        bench(cells);
    }
    println!("BENCH_OK");
}
