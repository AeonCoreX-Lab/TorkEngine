//! Quick CPU cost check: brick bake, sphere traces, 2D cascade
//! bake, 3D cascade solver (plain vs trilinear fix), temporal
//! updates and convergence. Run: `cargo run --release --example bench`

use std::time::Instant;
use tork_gi::{
    sphere_trace, BrickGrid, BrixelGi, BrixelGiSettings, Cascade3Settings, CascadeOccluder,
    CascadeSettings, GiSolver3D, MergeMode, Occluder, RadianceCascades, RadianceCascades3D,
    RadianceSample, Scene2D, Scene3D, TemporalSettings, Vec2, Vec3,
};

/// Room-ish scene: red floor, white wall block, emissive sphere.
fn scene3(with_wall: bool) -> Scene3D {
    let mut scene = Scene3D::new(Vec3::splat(0.02));
    scene.add_diffuse_box(
        Vec3::new(-4.0, -2.0, -4.0),
        Vec3::new(4.0, -1.0, 4.0),
        Vec3::new(0.8, 0.25, 0.2),
    );
    scene.add_diffuse_box(
        Vec3::new(-4.0, -1.0, -4.0),
        Vec3::new(-3.0, 3.0, 4.0),
        Vec3::splat(0.7),
    );
    if with_wall {
        scene.add(
            Occluder::box_min_max(Vec3::new(-0.1, -1.0, -4.0), Vec3::new(0.1, 3.0, 4.0))
                .with_albedo(Vec3::ZERO),
        );
    }
    scene.add_emissive_sphere(Vec3::new(2.0, 1.5, 0.0), 0.5, Vec3::splat(4.0));
    scene
}

fn settings3(mode: MergeMode) -> Cascade3Settings {
    Cascade3Settings {
        bounds_min: Vec3::splat(-3.0),
        bounds_max: Vec3::splat(3.0),
        levels: 4,
        base_spacing: 0.5,
        base_octa_res: 4,
        base_interval: 0.5,
        background: Vec3::splat(0.02),
        merge_mode: mode,
        ..Cascade3Settings::default()
    }
}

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
        "2D cascade bake (5 levels): {:?} ({} probe rays, reach {:.2})",
        t.elapsed(),
        rc.total_rays(),
        rc.max_reach()
    );
    println!(
        "2D irradiance near emitter {:.3}, far {:.3}",
        rc.sample_irradiance(Vec2::new(5.0, 4.0)).luminance(),
        rc.sample_irradiance(Vec2::new(1.0, 4.0)).luminance()
    );

    // --- 3D solver ---
    let scene = scene3(false);
    for mode in [MergeMode::Plain, MergeMode::TrilinearFix] {
        let t = Instant::now();
        let field = RadianceCascades3D::build(&scene, settings3(mode), None);
        let elapsed = t.elapsed();
        let per_level: Vec<String> = field
            .levels()
            .iter()
            .map(|l| format!("{}p/{}r", l.probe_count(), l.ray_count()))
            .collect();
        println!(
            "3D cascade build {:?}: {:?} ({} rays, {} KiB, reach {:.2}, levels {})",
            mode,
            elapsed,
            field.total_rays(),
            field.memory_bytes() / 1024,
            field.max_reach(),
            per_level.join(" ")
        );
        println!(
            "  mean radiance near emitter {:.4}, far {:.4}; irradiance up at origin {:.4}",
            field.sample_mean_radiance(Vec3::new(1.0, 1.5, 0.0)).luminance(),
            field.sample_mean_radiance(Vec3::new(-2.0, 1.5, 0.0)).luminance(),
            field
                .sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0))
                .luminance()
        );
    }

    // Wall leak: emitter behind a black wall, sample in shadow.
    for mode in [MergeMode::Plain, MergeMode::TrilinearFix] {
        let open = RadianceCascades3D::build(&scene3(false), settings3(mode), None);
        let walled = RadianceCascades3D::build(&scene3(true), settings3(mode), None);
        let p = Vec3::new(-1.5, 1.5, 0.0);
        println!(
            "wall leak {:?}: open {:.4}, behind wall {:.4} (ratio {:.3})",
            mode,
            open.sample_mean_radiance(p).luminance(),
            walled.sample_mean_radiance(p).luminance(),
            walled.sample_mean_radiance(p).luminance()
                / open.sample_mean_radiance(p).luminance().max(1e-9)
        );
    }

    // Brick-grid backend feeding the same solver.
    let brick_grid = BrickGrid::build(&scene.occluders, Vec3::splat(-4.0), 0.125, [8, 8, 8], 0.0);
    let t = Instant::now();
    let brick_field = RadianceCascades3D::build(&brick_grid, settings3(MergeMode::Plain), None);
    println!(
        "3D build on brick grid ({} bricks): {:?}, mean radiance near emitter {:.4}",
        brick_grid.allocated_bricks(),
        t.elapsed(),
        brick_field
            .sample_mean_radiance(Vec3::new(1.0, 1.5, 0.0))
            .luminance()
    );

    // Temporal updates + convergence with bounce feedback.
    let mut solver = GiSolver3D::new(
        settings3(MergeMode::Plain),
        TemporalSettings {
            hysteresis: 0.9,
            change_scale: 1.0,
        },
    );
    let t = Instant::now();
    let report = solver.solve(&scene, 1e-4, 80);
    println!(
        "convergence (hysteresis 0.9, bounce on): {} iterations in {:?}, converged {}, \
         mean delta {:.5} -> {:.6}, contraction ratio {:.4}",
        report.iterations,
        t.elapsed(),
        report.converged,
        report.mean_deltas.first().copied().unwrap_or(0.0),
        report.mean_deltas.last().copied().unwrap_or(0.0),
        report.contraction_ratio()
    );
    let floor_facing = solver.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
    println!(
        "converged irradiance at origin: up {:.4}, down (red floor bounce) {:?}",
        solver
            .sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0))
            .luminance(),
        floor_facing
    );

    // Brixelizer-style two-level cache GI frame: inject +
    // screen-probe fill (49 probes x 64 rays) + SH emit/
    // propagate on the brick grid, 20 frames.
    let mut brixel = BrixelGi::new(&brick_grid, BrixelGiSettings::default()).unwrap();
    let seeds: Vec<(Vec3, Vec3)> = (-3..=3)
        .flat_map(|x| {
            (-3..=3).map(move |z| {
                (
                    Vec3::new(x as f32 * 0.8, -0.99, z as f32 * 0.8),
                    Vec3::new(0.0, 1.0, 0.0),
                )
            })
        })
        .collect();
    let injections = vec![RadianceSample {
        position: Vec3::new(2.0, 1.0, 0.0),
        radiance: Vec3::splat(4.0),
    }];
    let t = Instant::now();
    let mut stats = None;
    for _ in 0..20 {
        stats = Some(brixel.update(&brick_grid, &injections, &seeds));
    }
    let stats = stats.unwrap();
    println!(
        "brixel GI frame ({} probes x 64 rays, {} bricks): {:?}/frame, \
         mean probe irradiance {:.4}, valid texels {}, valid SH bricks {}",
        seeds.len(),
        brick_grid.allocated_bricks(),
        t.elapsed() / 20,
        stats.mean_probe_irradiance,
        stats.radiance_valid_texels,
        stats.irradiance_valid_bricks
    );

    // Sampling throughput.
    let field = solver.field().expect("solved field");
    let t = Instant::now();
    let mut acc = 0.0f32;
    for i in 0..4096 {
        let p = Vec3::new(
            -2.5 + (i % 64) as f32 * 0.08,
            -0.5 + (i / 64 % 8) as f32 * 0.4,
            -2.0 + (i / 512) as f32 * 0.5,
        );
        acc += field
            .sample_irradiance(p, Vec3::new(0.0, 1.0, 0.0))
            .luminance();
    }
    println!("4096 irradiance samples: {:?} (checksum {:.3})", t.elapsed(), acc);
}
