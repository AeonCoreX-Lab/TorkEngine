//! Brixelizer-style two-level radiance-cache GI tests: SH
//! identities, cache injection/sparsity/temporal behaviour,
//! screen-probe fill against emissive geometry and injected
//! radiance, occlusion, solver update/resolve/specular,
//! dynamic-brick sync, GPU plan contract, determinism.

use tork_gi::{
    fill_screen_probes, pack_caches, BrickGrid, BrixelGi, BrixelGiSettings, BrixelGpuPlan,
    IrradianceCache, Occluder, RadianceCache, RadianceSample, ScreenProbeSettings, ShCoeffs, Vec3,
    CACHE_TEXELS, SH_COEFFS,
};

const PI: f32 = std::f32::consts::PI;

/// Room-ish scene: red floor slab, emissive block, blue block.
/// 8x4x8 m at 12.5 cm voxels (1 m bricks).
fn room_grid() -> BrickGrid {
    let occ = vec![
        Occluder::box_min_max(Vec3::new(-4.0, -2.0, -4.0), Vec3::new(4.0, -1.0, 4.0))
            .with_albedo(Vec3::new(0.8, 0.25, 0.2)),
        Occluder::box_min_max(Vec3::new(1.5, 0.5, -0.5), Vec3::new(2.5, 1.5, 0.5))
            .with_albedo(Vec3::ZERO)
            .with_emissive(Vec3::new(4.0, 3.6, 3.0)),
        Occluder::box_min_max(Vec3::new(-3.0, -1.0, -1.0), Vec3::new(-2.0, 1.0, 1.0))
            .with_albedo(Vec3::new(0.25, 0.5, 0.8)),
    ];
    BrickGrid::build(&occ, Vec3::new(-4.0, -2.0, -4.0), 0.125, [8, 4, 8], 0.0)
}

fn settings() -> BrixelGiSettings {
    BrixelGiSettings {
        probe: ScreenProbeSettings {
            background: Vec3::splat(0.02),
            max_distance: 16.0,
            ..ScreenProbeSettings::default()
        },
        ..BrixelGiSettings::default()
    }
}

#[test]
fn sh_constant_field_is_exact() {
    let l = Vec3::new(0.7, 0.4, 0.2);
    // Analytic constant record.
    let sh = ShCoeffs::constant(l);
    for dir in [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.3, -0.5, 0.8),
    ] {
        let rad = sh.evaluate_radiance(dir);
        assert!((rad.x - l.x).abs() < 1e-5, "radiance {rad:?}");
        let irr = sh.evaluate_irradiance(dir);
        assert!((irr.x - PI * l.x).abs() < 1e-5, "irradiance {irr:?}");
    }
    // Octahedral projection of a constant grid is the same
    // record (weights sum to 4*pi by construction).
    let projected = ShCoeffs::project_octa(&vec![l; 64], 8);
    assert!((projected.coeffs[0].x - sh.coeffs[0].x).abs() < 1e-4);
    for coeff in &projected.coeffs[1..] {
        assert!(coeff.length() < 0.02, "non-DC leakage {coeff:?}");
    }
    let irr = projected.evaluate_irradiance(Vec3::new(0.0, 1.0, 0.0));
    assert!(
        (irr.x - PI * l.x).abs() < 0.05,
        "projected irradiance {irr:?}"
    );
    assert!((projected.mean_radiance().x - l.x).abs() < 1e-4);
}

#[test]
fn sh_directional_lobe_faces_the_light() {
    // Bright texels only in the +Y octahedral region: irradiance
    // facing up must beat irradiance facing down by a wide
    // margin (L2 ringing is clamped, not negative).
    let mut grid = vec![Vec3::ZERO; 64];
    for j in 0..8 {
        for i in 0..8 {
            let dir = tork_gi::octa_direction(i, j, 8);
            if dir.y > 0.5 {
                grid[j * 8 + i] = Vec3::splat(3.0);
            }
        }
    }
    let sh = ShCoeffs::project_octa(&grid, 8);
    let up = sh.evaluate_irradiance(Vec3::new(0.0, 1.0, 0.0)).x;
    let down = sh.evaluate_irradiance(Vec3::new(0.0, -1.0, 0.0)).x;
    assert!(up > 1.0, "up irradiance {up}");
    assert!(up > down * 3.0 + 0.5, "up {up} down {down}");
    assert!(
        sh.evaluate_radiance(Vec3::new(0.0, 1.0, 0.0)).x
            > sh.evaluate_radiance(Vec3::new(0.0, -1.0, 0.0)).x
    );
}

#[test]
fn radiance_cache_inject_sample_and_sparsity() {
    let grid = room_grid();
    let mut cache = RadianceCache::from_grid(&grid);
    // Sparsity: only allocated bricks own texels.
    assert_eq!(
        cache.pack_vec4s().len(),
        grid.allocated_bricks() * CACHE_TEXELS
    );
    assert!(grid.allocated_bricks() < grid.total_bricks());
    // Nothing cached yet.
    assert!(cache.sample(Vec3::new(0.0, -0.9, 0.0)).is_none());
    let stats = cache.inject(
        &[
            // On the floor surface: accepted.
            RadianceSample {
                position: Vec3::new(0.0, -1.0, 0.0),
                radiance: Vec3::new(2.0, 0.5, 0.25),
            },
            // Outside the grid.
            RadianceSample {
                position: Vec3::new(100.0, 0.0, 0.0),
                radiance: Vec3::ONE,
            },
            // Non-finite.
            RadianceSample {
                position: Vec3::new(f32::NAN, 0.0, 0.0),
                radiance: Vec3::ONE,
            },
        ],
        1.0,
    );
    assert_eq!(stats.accepted, 1);
    assert_eq!(stats.rejected_outside, 1);
    assert_eq!(stats.rejected_invalid, 1);
    let (radiance, confidence) = cache
        .sample_with_confidence(Vec3::new(0.0, -1.0, 0.0))
        .expect("injected texel must sample");
    assert!(radiance.x > radiance.y && radiance.x > 0.5, "{radiance:?}");
    assert!(confidence > 0.0 && confidence <= 1.0);
    assert!(cache.valid_texels(0.05) >= 1);
}

#[test]
fn radiance_cache_temporal_blend_decay_and_clear() {
    let grid = room_grid();
    let mut cache = RadianceCache::from_grid(&grid);
    let at = Vec3::new(0.0, -1.0, 0.0);
    let inject = |cache: &mut RadianceCache, l: Vec3, blend: f32| {
        cache.inject(
            &[RadianceSample {
                position: at,
                radiance: l,
            }],
            blend,
        );
    };
    inject(&mut cache, Vec3::splat(1.0), 1.0);
    let first = cache.sample(at).unwrap().x;
    // Blend halfway toward 3: lands strictly between.
    inject(&mut cache, Vec3::splat(3.0), 0.5);
    let second = cache.sample(at).unwrap().x;
    assert!(second > first && second < 3.0, "{first} -> {second}");
    // Decay fades confidence, not the stored radiance direction.
    let (_, conf_before) = cache.sample_with_confidence(at).unwrap();
    cache.decay(0.5);
    let (_, conf_after) = cache.sample_with_confidence(at).unwrap();
    assert!(conf_after < conf_before, "{conf_before} -> {conf_after}");
    // Clearing the brick removes the light entirely.
    let coord = cache.map().brick_coord_of(at).unwrap();
    cache.clear_bricks(&[coord]);
    assert!(cache.sample(at).is_none() || cache.mean_validity() < conf_after);
    cache.clear_all();
    assert_eq!(cache.valid_texels(0.0), 0);
    assert!(cache.sample(at).is_none());
}

#[test]
fn irradiance_cache_emit_propagate_and_sample() {
    let grid = room_grid();
    let mut cache = IrradianceCache::from_grid(&grid);
    let background = Vec3::splat(0.02);
    // Uncached: sky irradiance pi * background.
    let sky = cache.sample_irradiance(
        Vec3::new(0.0, -0.9, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        background,
    );
    assert!((sky.x - PI * 0.02).abs() < 1e-5, "sky {sky:?}");
    // Emit a bright constant field at the floor.
    let stats = cache.emit(
        &[(
            Vec3::new(0.0, -0.9, 0.0),
            ShCoeffs::constant(Vec3::splat(1.0)),
        )],
        0.0,
    );
    assert_eq!(stats.accepted, 1);
    assert_eq!(stats.bricks_touched, 1);
    let lit = cache.sample_irradiance(
        Vec3::new(0.0, -0.9, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        background,
    );
    assert!(lit.x > PI * 0.5, "lit {lit:?}");
    // Propagation fills a neighbouring allocated brick that no
    // probe touched, at discounted validity.
    let before = cache.valid_bricks(0.05);
    cache.propagate(1.0, 0.0);
    assert!(
        cache.valid_bricks(0.05) > before,
        "propagation must fill neighbours"
    );
    // Packing shape.
    assert_eq!(
        cache.pack_vec4s().len(),
        grid.allocated_bricks() * SH_COEFFS
    );
}

#[test]
fn screen_probe_sees_emissive_block() {
    let grid = room_grid();
    let radiance = RadianceCache::from_grid(&grid);
    let seeds = [(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0))];
    let (probes, stats) = fill_screen_probes(&seeds, &grid, &radiance, None, &settings().probe);
    assert_eq!(stats.valid_probes, 1);
    assert_eq!(stats.rays, 64);
    assert!(stats.hits > 0 && stats.misses > 0, "{stats:?}");
    // Empty radiance cache: hits shade by material fallback, so
    // the emissive block still lights the probe well above sky.
    assert_eq!(stats.cache_shaded, 0);
    assert!(stats.material_shaded > 0);
    let irradiance = probes[0].irradiance();
    assert!(
        irradiance.luminance() > PI * 0.02 * 3.0,
        "probe irradiance {irradiance:?}"
    );
    // Directional: some texel is bright (toward the block).
    let peak = probes[0]
        .radiance
        .iter()
        .map(|l| l.luminance())
        .fold(0.0f32, f32::max);
    assert!(peak > 1.0, "peak texel {peak}");
}

#[test]
fn injected_radiance_drives_probe_shading() {
    // No emissive geometry at all: a plain floor. Only injected
    // radiance can light the probe, proving level 1 feeds the
    // screen probes (the GI-1.0 cache path, not the fallback).
    let occ = vec![
        Occluder::box_min_max(Vec3::new(-4.0, -2.0, -4.0), Vec3::new(4.0, -1.0, 4.0))
            .with_albedo(Vec3::splat(0.5)),
    ];
    let grid = BrickGrid::build(&occ, Vec3::new(-4.0, -2.0, -4.0), 0.125, [8, 4, 8], 0.0);
    let mut radiance = RadianceCache::from_grid(&grid);
    // Inject strong red outgoing radiance across the floor.
    let mut samples = Vec::new();
    for x in -6..=6 {
        for z in -6..=6 {
            samples.push(RadianceSample {
                position: Vec3::new(x as f32 * 0.5, -1.0, z as f32 * 0.5),
                radiance: Vec3::new(3.0, 0.2, 0.1),
            });
        }
    }
    let inject = radiance.inject(&samples, 1.0);
    assert!(inject.accepted > 100, "{inject:?}");
    // Probe just above the floor looking at it (normal down):
    // its irradiance must be red-dominated from the cache.
    let seeds = [(Vec3::new(0.0, -0.5, 0.0), Vec3::new(0.0, -1.0, 0.0))];
    let (probes, stats) = fill_screen_probes(&seeds, &grid, &radiance, None, &settings().probe);
    assert!(stats.cache_shaded > 0, "{stats:?}");
    let irradiance = probes[0].irradiance();
    assert!(
        irradiance.x > irradiance.y * 3.0,
        "red bounce {irradiance:?}"
    );
    assert!(irradiance.x > 0.5, "cache-lit irradiance {irradiance:?}");
}

#[test]
fn wall_occludes_screen_probe() {
    // Emissive block behind a tall wall from the probe: the
    // probe must be much darker than with line of sight. This
    // is the screen-probe leak defence in action.
    let floor = Occluder::box_min_max(Vec3::new(-4.0, -2.0, -4.0), Vec3::new(4.0, -1.0, 4.0))
        .with_albedo(Vec3::splat(0.5));
    let emitter = Occluder::box_min_max(Vec3::new(2.0, 0.0, -0.5), Vec3::new(3.0, 2.0, 0.5))
        .with_albedo(Vec3::ZERO)
        .with_emissive(Vec3::splat(6.0));
    let wall = Occluder::box_min_max(Vec3::new(0.5, -1.0, -4.0), Vec3::new(1.0, 3.0, 4.0))
        .with_albedo(Vec3::splat(0.1));
    let open = BrickGrid::build(
        &[floor, emitter],
        Vec3::new(-4.0, -2.0, -4.0),
        0.125,
        [8, 4, 8],
        0.0,
    );
    let walled = BrickGrid::build(
        &[floor, emitter, wall],
        Vec3::new(-4.0, -2.0, -4.0),
        0.125,
        [8, 4, 8],
        0.0,
    );
    let seed = [(Vec3::new(-1.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0))];
    let probe_irradiance = |grid: &BrickGrid| {
        let radiance = RadianceCache::from_grid(grid);
        let (probes, _) = fill_screen_probes(&seed, grid, &radiance, None, &settings().probe);
        probes[0].irradiance().luminance()
    };
    let open_l = probe_irradiance(&open);
    let walled_l = probe_irradiance(&walled);
    assert!(open_l > 0.2, "open {open_l}");
    assert!(walled_l < open_l * 0.5, "open {open_l} walled {walled_l}");
}

#[test]
fn solver_update_resolve_and_temporal_convergence() {
    let grid = room_grid();
    let mut gi = BrixelGi::new(&grid, settings()).unwrap();
    let seeds: Vec<(Vec3, Vec3)> = (-3..=3)
        .flat_map(|x| {
            (-3..=3).map(move |z| {
                (
                    Vec3::new(x as f32, -0.99, z as f32),
                    Vec3::new(0.0, 1.0, 0.0),
                )
            })
        })
        .collect();
    // Previous-frame lit output injected on floor + emitter.
    let injections = vec![
        RadianceSample {
            position: Vec3::new(2.0, 1.0, 0.0),
            radiance: Vec3::new(4.0, 3.6, 3.0),
        },
        RadianceSample {
            position: Vec3::new(0.0, -1.0, 0.0),
            radiance: Vec3::new(0.4, 0.12, 0.1),
        },
    ];
    let first = gi.update(&grid, &injections, &seeds);
    assert_eq!(first.frame, 1);
    assert!(first.fill.valid_probes == seeds.len());
    assert!(first.emit.accepted > 0);
    assert!(first.mean_probe_irradiance > PI * 0.02, "{first:?}");
    assert!(first.irradiance_valid_bricks > 0);
    // Resolve at the floor centre: lit well above background,
    // in E/pi convention.
    let resolved = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
    assert!(resolved.luminance() > 0.02 * 2.0, "resolved {resolved:?}");
    // Repeated identical frames converge: frame-to-frame change
    // shrinks as hysteresis + cache feedback settle.
    let mut previous = resolved;
    let mut deltas = Vec::new();
    for _ in 0..6 {
        gi.update(&grid, &injections, &seeds);
        let now = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
        deltas.push((now - previous).length());
        previous = now;
    }
    assert!(
        deltas[deltas.len() - 1] < deltas[0],
        "must converge, deltas {deltas:?}"
    );
    // Reset drops back to sky.
    gi.reset();
    let sky = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
    assert!((sky.x - 0.02).abs() < 1e-5, "sky resolve {sky:?}");
}

#[test]
fn specular_trace_hits_emissive_and_attenuates() {
    let grid = room_grid();
    let mut gi = BrixelGi::new(&grid, settings()).unwrap();
    gi.update(
        &grid,
        &[],
        &[(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0))],
    );
    // Floor point, camera above-left so the mirror ray goes
    // up-right toward the emissive block at x 1.5..2.5.
    let point = Vec3::new(0.0, -0.99, 0.0);
    let normal = Vec3::new(0.0, 1.0, 0.0);
    let view = Vec3::new(-0.7, 0.7, 0.0).normalized();
    let sharp = gi.trace_specular(&grid, point, normal, view, 0.0);
    let rough = gi.trace_specular(&grid, point, normal, view, 0.9);
    assert!(sharp.luminance() > 0.1, "specular {sharp:?}");
    assert!(
        rough.luminance() < sharp.luminance() * 0.1,
        "rough {rough:?}"
    );
    // Mirror ray into empty sky returns background.
    let sky = gi.trace_specular(
        &grid,
        Vec3::new(-3.5, -0.99, 3.5),
        normal,
        Vec3::new(0.0, 1.0, 0.0),
        0.0,
    );
    assert!(sky.luminance() <= 0.02 + 1e-5, "sky specular {sky:?}");
}

#[test]
fn sync_to_grid_preserves_surviving_bricks() {
    let grid = room_grid();
    let mut gi = BrixelGi::new(&grid, settings()).unwrap();
    let seeds = [(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0))];
    gi.update(&grid, &[], &seeds);
    let before = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
    // Same scene rebuilt (identical allocation): cache survives.
    let rebuilt = room_grid();
    gi.sync_to_grid(&rebuilt);
    let after = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
    assert!((before - after).length() < 1e-6, "{before:?} vs {after:?}");
    // Empty scene: every brick drops, resolve falls back to sky.
    let empty = BrickGrid::build(&[], Vec3::new(-4.0, -2.0, -4.0), 0.125, [8, 4, 8], 0.0);
    gi.sync_to_grid(&empty);
    assert_eq!(gi.irradiance_cache().map().allocated_bricks(), 0);
    let sky = gi.resolve_diffuse(Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0), 1.0);
    assert!((sky.x - 0.02).abs() < 1e-5);
}

#[test]
fn settings_validation_rejects_bad_values() {
    let grid = room_grid();
    let mut bad = settings();
    bad.probe.octa_res = 64;
    assert!(BrixelGi::new(&grid, bad).is_err());
    let mut bad = settings();
    bad.irradiance_hysteresis = 1.5;
    assert!(BrixelGi::new(&grid, bad).is_err());
    let mut bad = settings();
    bad.probe.background = Vec3::new(-1.0, 0.0, 0.0);
    assert!(BrixelGi::new(&grid, bad).is_err());
    assert!(BrixelGi::new(&grid, settings()).is_ok());
}

#[test]
fn gpu_plan_contract_matches_cpu_structure() {
    let grid = room_grid();
    let gi = BrixelGi::new(&grid, settings()).unwrap();
    let plan = BrixelGpuPlan::new(
        settings(),
        grid.origin(),
        grid.voxel_size(),
        grid.brick_dims(),
        grid.narrow_band(),
        grid.allocated_bricks(),
        [1920, 1080],
        16,
    )
    .unwrap();
    // Probe grid: ceil(1920/16) x ceil(1080/16) = 120 x 68.
    assert_eq!(plan.probe_dims, [120, 68]);
    assert_eq!(plan.probe_count(), 120 * 68);
    assert_eq!(plan.probe_ray_count(), 120 * 68 * 64);
    // Buffer sizes agree with the CPU packs of the same caches.
    let (radiance_pack, sh_pack) = pack_caches(gi.radiance_cache(), gi.irradiance_cache());
    assert_eq!(plan.radiance_cache_bytes(), radiance_pack.len() * 16);
    assert_eq!(plan.sh_cache_bytes(), sh_pack.len() * 16);
    assert!(plan.total_bytes() > plan.radiance_cache_bytes());
    // Dispatch groups cover their item counts.
    assert!(plan.cache_update_groups() as usize * 64 >= grid.allocated_bricks() * CACHE_TEXELS);
    assert!(plan.probe_fill_groups() as usize * 64 >= plan.probe_ray_count());
    assert!(plan.irradiance_update_groups() as usize * 64 >= grid.allocated_bricks());
    // Config carries the geometry the shaders need.
    let config = plan.config_vec4s(0.5, 1.0);
    assert_eq!(config[0][3], grid.voxel_size());
    assert_eq!(config[3][0], 8.0); // octa res
    assert_eq!(config[3][1], 120.0);
    assert_eq!(config[5][3], grid.allocated_bricks() as f32);
    // Caps reject oversized plans instead of allocating.
    assert!(BrixelGpuPlan::new(
        settings(),
        grid.origin(),
        grid.voxel_size(),
        grid.brick_dims(),
        grid.narrow_band(),
        grid.allocated_bricks(),
        [7680, 4320],
        4,
    )
    .is_err());
    assert!(BrixelGpuPlan::new(
        settings(),
        grid.origin(),
        grid.voxel_size(),
        [64, 64, 64],
        grid.narrow_band(),
        10,
        [1920, 1080],
        16,
    )
    .is_err());
}

#[test]
fn solver_is_deterministic() {
    let grid = room_grid();
    let seeds = [
        (Vec3::new(0.0, -0.99, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(-2.5, 1.01, 0.0), Vec3::new(0.0, 1.0, 0.0)),
    ];
    let run = || {
        let mut gi = BrixelGi::new(&grid, settings()).unwrap();
        let stats = gi.update(&grid, &[], &seeds);
        let resolved = gi.resolve_diffuse(seeds[0].0, seeds[0].1, 1.0);
        (stats, resolved, gi.probes()[0].radiance.clone())
    };
    let (stats_a, resolved_a, radiance_a) = run();
    let (stats_b, resolved_b, radiance_b) = run();
    assert_eq!(stats_a, stats_b);
    assert_eq!(resolved_a, resolved_b);
    assert_eq!(radiance_a, radiance_b);
}
