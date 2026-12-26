//! Quick CPU cost check: brick bake, sphere traces, cascade bake.
//! Run: `cargo run --release --example bench`

use std::time::Instant;
use tork_gi::{
    sphere_trace, BrickGrid, CascadeOccluder, CascadeSettings, Occluder, RadianceCascades,
    Scene2D, Vec2, Vec3,
};

fn main() {
    let occ = vec![
        Occluder::sphere(Vec3::new(0.0, 0.5, 0.0), 1.0),
        Occluder::box_min_max(Vec3::new(-3.0, -1.0, -3.0), Vec3::new(3.0, 0.0, 3.0)),
        Occluder::box_min_max(Vec3::new(1.5, 0.0, -0.5), Vec3::new(2.5, 2.0, 0.5))
            .with_emissive(Vec3::splat(2.0)),
    ];
    let t = Instant::now();
    let grid = BrickGrid::build(&occ, Vec3::splat(-4.0), 0.0625, [16, 16, 16], 0.0);
    println!(
        "brick bake: {:?} ({} of {} bricks, {} KiB)",
        t.elapsed(),
        grid.allocated_bricks(),
        grid.total_bricks(),
        grid.memory_bytes() / 1024
    );

    let t = Instant::now();
    let mut hits = 0;
    let n = 64;
    for iy in 0..n {
        for ix in 0..n {
            let origin = Vec3::new(-3.9, -2.0 + 4.0 * iy as f32 / n as f32, -2.0 + 4.0 * ix as f32 / n as f32);
            if sphere_trace(&grid, origin, Vec3::new(1.0, 0.1, 0.0), 12.0).is_some() {
                hits += 1;
            }
        }
    }
    println!("{} sphere traces: {:?} ({} hits)", n * n, t.elapsed(), hits);

    let mut scene = Scene2D::new();
    scene.add(CascadeOccluder::circle(Vec2::new(6.0, 4.0), 0.75, Vec3::splat(3.0)));
    scene.add(CascadeOccluder::segment(Vec2::new(4.0, 1.0), Vec2::new(4.0, 6.0), Vec3::ZERO));
    let t = Instant::now();
    let rc = RadianceCascades::build(
        &scene,
        CascadeSettings {
            levels: 5,
            ..CascadeSettings::default()
        },
    );
    println!(
        "cascade bake (5 levels): {:?} ({} probe rays, reach {:.2})",
        t.elapsed(),
        rc.total_rays(),
        rc.max_reach()
    );
    println!(
        "irradiance near emitter {:.3}, far {:.3}",
        rc.sample_irradiance(Vec2::new(5.0, 4.0)).luminance(),
        rc.sample_irradiance(Vec2::new(1.0, 4.0)).luminance()
    );
}
