use tork_flow::{mean_abs_divergence, Emitter, FlowGrid, FlowSettings, Vec3};

fn quiet_settings() -> FlowSettings {
    FlowSettings {
        buoyancy_temperature: 0.0,
        buoyancy_density: 0.0,
        vorticity_strength: 0.0,
        density_dissipation: 0.0,
        temperature_dissipation: 0.0,
        velocity_damping: 0.0,
        ..FlowSettings::default()
    }
}

#[test]
fn mass_roughly_conserved_without_dissipation() {
    let mut grid = FlowGrid::new([24, 24, 24], 0.1, quiet_settings());
    grid.add_blob(Vec3::new(0.8, 1.2, 1.2), 0.35, 1.0, 0.0);
    grid.set_velocity_all(Vec3::new(0.2, 0.0, 0.0));
    let before = grid.total_density();
    assert!(before > 0.0);
    grid.step_batch(60, 1.0 / 60.0);
    let after = grid.total_density();
    let ratio = after / before;
    // Semi-Lagrangian advection is diffusive but should neither
    // create mass nor lose most of it in a closed box.
    assert!(
        (0.65..=1.05).contains(&ratio),
        "mass ratio {ratio} ({before} -> {after})"
    );
    // And the blob moved downwind (less than the free-stream 0.2 m:
    // the projection builds a return flow in the closed box).
    assert!(
        grid.stats().center_of_mass.x > 0.83,
        "com {:?}",
        grid.stats().center_of_mass
    );
}

#[test]
fn mass_decays_with_dissipation() {
    let settings = FlowSettings {
        density_dissipation: 1.0,
        ..quiet_settings()
    };
    let mut grid = FlowGrid::new([16, 16, 16], 0.1, settings);
    grid.add_blob(Vec3::new(0.8, 0.8, 0.8), 0.3, 1.0, 0.0);
    let before = grid.total_density();
    grid.step_batch(60, 1.0 / 60.0); // 1 s at rate 1/s => ~e^-1 left
    let after = grid.total_density();
    assert!(after > 0.0 && after < before * 0.6, "{before} -> {after}");
}

#[test]
fn buoyancy_rises() {
    let run = |temperature: f32| -> f32 {
        let settings = FlowSettings {
            vorticity_strength: 0.0,
            ..FlowSettings::default()
        };
        let mut grid = FlowGrid::new([20, 32, 20], 0.1, settings);
        grid.add_blob(Vec3::new(1.0, 0.6, 1.0), 0.3, 0.5, temperature);
        let y0 = grid.stats().center_of_mass.y;
        grid.step_batch(90, 1.0 / 60.0);
        grid.stats().center_of_mass.y - y0
    };
    let hot_rise = run(2.0);
    let cold_rise = run(0.0);
    assert!(hot_rise > 0.15, "hot blob rose {hot_rise}");
    assert!(
        hot_rise > cold_rise + 0.15,
        "hot {hot_rise} vs cold {cold_rise}"
    );
}

#[test]
fn emitter_adds_density_and_heat() {
    let mut grid = FlowGrid::new([20, 32, 20], 0.1, FlowSettings::default());
    grid.add_emitter(
        Emitter::sphere(Vec3::new(1.0, 0.3, 1.0), 0.25, 5.0, 4.0)
            .with_velocity(Vec3::new(0.0, 0.6, 0.0)),
    );
    assert_eq!(grid.total_density(), 0.0);
    grid.step_batch(60, 1.0 / 60.0);
    let stats = grid.stats();
    assert!(stats.total_density > 0.01, "total {}", stats.total_density);
    assert!(stats.max_density > 0.2, "max {}", stats.max_density);
    assert!(stats.max_temperature > 0.2, "temp {}", stats.max_temperature);
    // Plume has risen above the emitter.
    assert!(
        stats.center_of_mass.y > 0.35,
        "com y {}",
        stats.center_of_mass.y
    );
}

#[test]
fn obstacle_blocks_flow() {
    let run = |with_wall: bool| -> f32 {
        let mut grid = FlowGrid::new([24, 16, 16], 0.1, quiet_settings());
        if with_wall {
            // One-cell-thick wall across the whole cross-section.
            grid.set_obstacle_box(
                Vec3::new(1.2, 0.0, 0.0),
                Vec3::new(1.3, 1.6, 1.6),
                true,
            );
        }
        grid.add_blob(Vec3::new(0.6, 0.8, 0.8), 0.3, 1.0, 0.0);
        // Steady wind forcing, re-applied each step (wind tunnel).
        for _ in 0..90 {
            grid.set_velocity_all(Vec3::new(0.5, 0.0, 0.0));
            grid.step(1.0 / 60.0);
        }
        // Most density found well past the wall plane.
        let mut beyond = 0.0f32;
        for z in 0..16 {
            for y in 0..16 {
                for x in 15..24 {
                    beyond = beyond.max(grid.density_at_cell(x, y, z));
                }
            }
        }
        beyond
    };
    let blocked = run(true);
    let open = run(false);
    assert!(open > 0.05, "open run should carry smoke past, got {open}");
    assert!(blocked < 0.01, "wall should block smoke, got {blocked}");
}

#[test]
fn projection_reduces_divergence() {
    let settings = FlowSettings {
        pressure_iterations: 60,
        ..quiet_settings()
    };
    let mut grid = FlowGrid::new([20, 20, 20], 0.1, settings);
    // Deterministic non-divergence-free field.
    for z in 0..20 {
        for y in 0..20 {
            for x in 0..20 {
                let p = grid.cell_center(x, y, z);
                grid.set_velocity_cell(
                    x,
                    y,
                    z,
                    Vec3::new(
                        (p.y * 3.0).sin() + p.x * 0.5,
                        (p.z * 2.0).cos() + p.y * 0.5,
                        (p.x * 2.5).sin(),
                    ),
                );
            }
        }
    }
    let before = mean_abs_divergence(&grid);
    grid.step(0.001); // tiny dt: advection barely changes anything
    let after = mean_abs_divergence(&grid);
    assert!(before > 0.1, "before {before}");
    assert!(after < before * 0.6, "divergence {before} -> {after}");
}

#[test]
fn vorticity_confinement_keeps_swirl_alive() {
    let run = |strength: f32| -> f32 {
        let settings = FlowSettings {
            vorticity_strength: strength,
            ..quiet_settings()
        };
        let mut grid = FlowGrid::new([24, 24, 12], 0.1, settings);
        grid.add_blob(Vec3::new(1.2, 1.2, 0.6), 0.5, 1.0, 0.0);
        // Solid-body-ish swirl about the centre.
        for z in 0..12 {
            for y in 0..24 {
                for x in 0..24 {
                    let p = grid.cell_center(x, y, z);
                    let r = Vec3::new(p.x - 1.2, p.y - 1.2, 0.0);
                    grid.set_velocity_cell(x, y, z, Vec3::new(-r.y, r.x, 0.0) * 1.5);
                }
            }
        }
        grid.step_batch(60, 1.0 / 60.0);
        grid.stats().max_speed
    };
    let with = run(2.0);
    let without = run(0.0);
    assert!(with.is_finite() && without.is_finite());
    assert!(
        with > without,
        "confinement max speed {with} vs plain {without}"
    );
}

#[test]
fn sampling_and_obstacle_mask() {
    let mut grid = FlowGrid::new([10, 10, 10], 0.1, FlowSettings::default());
    grid.set_density_cell(5, 5, 5, 2.0);
    let centre = grid.cell_center(5, 5, 5);
    assert!((grid.sample_density(centre) - 2.0).abs() < 1e-6);
    // Halfway to the neighbouring (empty) cell: half value.
    let halfway = centre + Vec3::new(0.05, 0.0, 0.0);
    assert!((grid.sample_density(halfway) - 1.0).abs() < 1e-5);
    // Making it solid clears it and blocks sampling.
    grid.set_obstacle_cell(5, 5, 5, true);
    assert!(grid.is_obstacle(5, 5, 5));
    assert_eq!(grid.density_at_cell(5, 5, 5), 0.0);
    assert_eq!(grid.sample_density(centre), 0.0);
    assert_eq!(grid.obstacle_count(), 1);
}

#[test]
fn deterministic_step() {
    let run = || {
        let mut grid = FlowGrid::new([16, 24, 16], 0.1, FlowSettings::default());
        grid.set_obstacle_sphere(Vec3::new(0.8, 1.2, 0.8), 0.3, true);
        grid.add_emitter(
            Emitter::box_region(
                Vec3::new(0.6, 0.1, 0.6),
                Vec3::new(1.0, 0.3, 1.0),
                4.0,
                3.0,
            )
            .with_velocity(Vec3::new(0.0, 0.5, 0.0)),
        );
        grid.step_batch(45, 1.0 / 60.0);
        grid.stats()
    };
    let a = run();
    let b = run();
    assert_eq!(a.total_density.to_bits(), b.total_density.to_bits());
    assert_eq!(a.kinetic_energy.to_bits(), b.kinetic_energy.to_bits());
    assert_eq!(a.center_of_mass.y.to_bits(), b.center_of_mass.y.to_bits());
    assert!(a.total_density > 0.0 && a.max_speed.is_finite());
}

#[test]
fn parallel_matches_serial_bitwise() {
    // Every kernel (emitters, buoyancy, vorticity confinement,
    // advection, Jacobi projection, dissipation, boundaries) is
    // slab-parallel; the full field must be bitwise identical at
    // any thread count, including uneven slab splits (nz=32 over
    // 3 threads) and auto.
    let run = |threads: usize| {
        let settings = FlowSettings {
            threads,
            ..FlowSettings::default()
        };
        let mut grid = FlowGrid::new([32, 40, 32], 0.1, settings);
        grid.set_obstacle_sphere(Vec3::new(1.6, 2.2, 1.6), 0.45, true);
        grid.add_blob(Vec3::new(1.2, 1.0, 1.6), 0.5, 1.0, 1.5);
        grid.add_emitter(
            Emitter::sphere(Vec3::new(1.6, 0.3, 1.6), 0.3, 5.0, 4.0)
                .with_velocity(Vec3::new(0.0, 0.6, 0.0)),
        );
        // Non-uniform velocity so advection/vorticity do real work.
        for z in 0..32 {
            for y in 0..40 {
                for x in 0..32 {
                    let p = grid.cell_center(x, y, z);
                    grid.set_velocity_cell(
                        x,
                        y,
                        z,
                        Vec3::new((p.y * 2.0).sin() * 0.3, 0.2, (p.x * 2.0).cos() * 0.3),
                    );
                }
            }
        }
        grid.step_batch(12, 1.0 / 60.0);
        let mut field = Vec::new();
        for z in 0..32 {
            for y in 0..40 {
                for x in 0..32 {
                    field.push(grid.density_at_cell(x, y, z).to_bits());
                    field.push(grid.temperature_at_cell(x, y, z).to_bits());
                    let v = grid.velocity_at_cell(x, y, z);
                    field.push(v.x.to_bits());
                    field.push(v.y.to_bits());
                    field.push(v.z.to_bits());
                }
            }
        }
        (grid.effective_threads(), field)
    };
    let (serial_threads, serial) = run(1);
    assert_eq!(serial_threads, 1);
    for threads in [2, 3, 4, 0] {
        let (effective, field) = run(threads);
        if threads != 0 {
            assert_eq!(effective, threads, "threads={threads}");
        }
        assert_eq!(field, serial, "threads={threads} diverged from serial");
    }
}

#[test]
fn effective_threads_caps_and_small_grid_serial() {
    // Small grid: serial however many threads are requested
    // (spawn cost would dominate).
    let small = FlowGrid::new(
        [10, 10, 10],
        0.1,
        FlowSettings {
            threads: 64,
            ..FlowSettings::default()
        },
    );
    assert_eq!(small.effective_threads(), 1);
    // Large grid: capped by z-slabs (and the hard maximum).
    let big = FlowGrid::new(
        [32, 40, 32],
        0.1,
        FlowSettings {
            threads: 1000,
            ..FlowSettings::default()
        },
    );
    assert_eq!(big.effective_threads(), 32);
    let two = FlowGrid::new(
        [32, 40, 32],
        0.1,
        FlowSettings {
            threads: 2,
            ..FlowSettings::default()
        },
    );
    assert_eq!(two.effective_threads(), 2);
}
