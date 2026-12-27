//! 3D radiance cascades solver tests: octahedral directions,
//! interval algebra, probe grid structure, emissive/occluder
//! scene, interval merging (plain + trilinear fix), probe
//! classification/relocation, diffuse bounce, temporal hysteresis
//! and fixed-point convergence.

use tork_gi::{
    octa_bilinear, octa_children, octa_decode, octa_direction, octa_encode, BrickGrid,
    Cascade3Settings, GiSolver3D, IntervalScene, MergeMode, Occluder, RadianceCascades3D,
    RayInterval, Scene3D, TemporalSettings, Vec3,
};

fn settings(mode: MergeMode) -> Cascade3Settings {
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

/// Red floor, side wall, emissive sphere; optional black wall
/// between emitter and the -x half.
fn room_scene(with_wall: bool) -> Scene3D {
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

#[test]
fn octa_roundtrip_and_children() {
    for dir in [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 0.0, -1.0),
        Vec3::new(1.0, 2.0, 3.0).normalized(),
        Vec3::new(-2.0, 0.5, -1.0).normalized(),
        Vec3::new(0.3, -0.8, 0.52).normalized(),
    ] {
        let back = octa_decode(octa_encode(dir));
        assert!(back.dot(dir) > 0.9999, "dir {dir:?} back {back:?}");
    }
    // Every texel direction is unit; children exactly tile the
    // parent cell (their octa coords lie inside it) and point
    // closer to the parent direction than to neighbouring parents.
    let res = 4;
    for j in 0..res {
        for i in 0..res {
            let parent = octa_direction(i, j, res);
            assert!((parent.length() - 1.0).abs() < 1e-6);
            let parent_e = octa_encode(parent);
            for child in octa_children(i, j, res) {
                let (ci, cj) = (child % (2 * res), child / (2 * res));
                let child_dir = octa_direction(ci, cj, 2 * res);
                let child_e = octa_encode(child_dir);
                let half_cell = 1.0 / res as f32;
                assert!((child_e.x - parent_e.x).abs() <= half_cell + 1e-6);
                assert!((child_e.y - parent_e.y).abs() <= half_cell + 1e-6);
                // Corner cells of a res-4 grid are angularly wide;
                // children still sit well inside the parent cone.
                assert!(child_dir.dot(parent) > 0.75);
            }
        }
    }
    // Bilinear weights sum to 1 and peak on the exact texel.
    let dir = octa_direction(1, 2, res);
    let weights = octa_bilinear(dir, res);
    let sum: f32 = weights.iter().map(|(_, w)| w).sum();
    assert!((sum - 1.0).abs() < 1e-6);
    let (best_idx, best_w) = weights
        .iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .copied()
        .unwrap();
    assert_eq!(best_idx, 2 * res + 1);
    assert!(best_w > 0.99, "weight {best_w}");
}

#[test]
fn interval_merge_algebra() {
    let a = RayInterval {
        radiance: Vec3::new(1.0, 0.5, 0.0),
        transmittance: 0.5,
    };
    let b = RayInterval {
        radiance: Vec3::new(0.0, 2.0, 1.0),
        transmittance: 0.25,
    };
    let c = RayInterval::background(Vec3::splat(3.0));
    // Associativity: grouping must not change the merged interval.
    let left = a.merge(b).merge(c);
    let right = a.merge(b.merge(c));
    assert!((left.radiance - right.radiance).length() < 1e-6);
    assert!((left.transmittance - right.transmittance).abs() < 1e-6);
    // Opaque near interval hides everything behind it.
    let opaque = RayInterval::opaque(Vec3::new(2.0, 0.0, 0.0)).merge(c);
    assert_eq!(opaque.radiance, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(opaque.transmittance, 0.0);
    // Empty interval is the identity.
    let id = RayInterval::EMPTY.merge(b);
    assert_eq!(id.radiance, b.radiance);
    assert_eq!(id.transmittance, b.transmittance);
}

#[test]
fn cascade3_structure() {
    let field = RadianceCascades3D::build(&room_scene(false), settings(MergeMode::Plain), None);
    assert_eq!(field.levels().len(), 4);
    for (l, level) in field.levels().iter().enumerate() {
        assert!((level.spacing - 0.5 * (1 << l) as f32).abs() < 1e-6);
        assert_eq!(level.octa_res, 4 << l);
        assert_eq!(level.directions(), (4 << l) * (4 << l));
        if l > 0 {
            // Intervals tile with no gap; rays per level shrink
            // (1/8 probes x 4x directions) despite the +1 grid edge.
            assert!((level.interval.0 - field.levels()[l - 1].interval.1).abs() < 1e-6);
            assert!(level.ray_count() < field.levels()[l - 1].ray_count());
        }
    }
    assert!((field.max_reach() - 7.5).abs() < 1e-6);
    assert!(field.total_rays() > 0 && field.memory_bytes() > 0);
    // Every merged ray is physical: non-negative radiance,
    // transmittance in [0, 1] (background makes it 0 when merged).
    for level in field.levels() {
        for probe in &level.probes {
            if !probe.active {
                continue;
            }
            for ray in &probe.rays {
                assert!(ray.radiance.x >= 0.0 && ray.radiance.y >= 0.0 && ray.radiance.z >= 0.0);
                assert!((0.0..=1.0).contains(&ray.transmittance));
            }
        }
    }
}

#[test]
fn background_field_is_exact() {
    let scene = Scene3D::new(Vec3::new(0.2, 0.3, 0.4));
    let mut s = settings(MergeMode::Plain);
    s.background = Vec3::new(0.2, 0.3, 0.4);
    let field = RadianceCascades3D::build(&scene, s, None);
    // Constant radiance L: mean = L, irradiance = pi * L for any
    // normal, directional sample = L.
    let mean = field.sample_mean_radiance(Vec3::new(0.7, -1.2, 2.0));
    assert!((mean - Vec3::new(0.2, 0.3, 0.4)).length() < 1e-5, "{mean:?}");
    let irr = field.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let expected = Vec3::new(0.2, 0.3, 0.4) * std::f32::consts::PI;
    assert!((irr - expected).length() < 1e-4, "{irr:?} vs {expected:?}");
    let dir_sample = field.sample_radiance(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
    assert!((dir_sample - Vec3::new(0.2, 0.3, 0.4)).length() < 1e-5);
}

#[test]
fn emissive_brighter_near_and_directional() {
    let field = RadianceCascades3D::build(&room_scene(false), settings(MergeMode::Plain), None);
    let near = field
        .sample_mean_radiance(Vec3::new(1.0, 1.5, 0.0))
        .luminance();
    let far = field
        .sample_mean_radiance(Vec3::new(-2.0, 1.5, 0.0))
        .luminance();
    assert!(near > far * 3.0, "near {near} far {far}");
    // Looking toward the emitter beats looking away.
    let towards = field
        .sample_radiance(Vec3::ZERO, Vec3::new(1.0, 0.75, 0.0))
        .luminance();
    let away = field
        .sample_radiance(Vec3::ZERO, Vec3::new(-1.0, -0.75, 0.0))
        .luminance();
    assert!(towards > away + 0.05, "towards {towards} away {away}");
    // Irradiance facing up (toward emitter) beats facing the floor
    // on the first bounce (no bounce source yet).
    let up = field
        .sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0))
        .luminance();
    let down = field
        .sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0))
        .luminance();
    assert!(up > down, "up {up} down {down}");
}

#[test]
fn wall_occludes_and_fix_leaks_less() {
    let p = Vec3::new(-1.5, 1.5, 0.0);
    let mut ratios = Vec::new();
    for mode in [MergeMode::Plain, MergeMode::TrilinearFix] {
        let open = RadianceCascades3D::build(&room_scene(false), settings(mode), None)
            .sample_mean_radiance(p)
            .luminance();
        let walled = RadianceCascades3D::build(&room_scene(true), settings(mode), None)
            .sample_mean_radiance(p)
            .luminance();
        assert!(walled < open * 0.6, "{mode:?} walled {walled} open {open}");
        ratios.push(walled / open);
    }
    // The trilinear fix's continuous merged rays leak measurably
    // less through the thin wall than plain merging's kinked path.
    assert!(
        ratios[1] < ratios[0] * 0.6,
        "fix ratio {} vs plain ratio {}",
        ratios[1],
        ratios[0]
    );
}

#[test]
fn interval_covering_start_still_blocks() {
    // A shape whose entry is before t_min but which covers t_min
    // must block the interval (no leak through band boundaries).
    let scene = room_scene(true);
    let hit = scene.trace_interval(Vec3::new(-2.0, 1.5, 0.0), Vec3::new(1.0, 0.0, 0.0), 1.95, 3.0);
    assert!(hit.is_some(), "wall covering t_min must hit");
    // Interval entirely beyond the wall, before the emitter: the
    // emitter is at x=2 (distance 4), so [2.5, 3.0] is empty.
    let miss = scene.trace_interval(Vec3::new(-2.0, 1.5, 0.0), Vec3::new(1.0, 0.0, 0.0), 2.5, 3.0);
    assert!(miss.is_none());
    // Exact analytic hit: emitter surface at distance 3.5 from x=-2.
    let emitter = scene
        .trace_interval(Vec3::new(-2.0, 1.5, 0.0), Vec3::new(1.0, 0.0, 0.0), 2.5, 5.0)
        .expect("emitter hit");
    assert!((emitter.distance - 3.5).abs() < 1e-5);
    assert!(emitter.emissive.x > 3.9 && emitter.normal.x < -0.99);
}

#[test]
fn probes_classified_and_relocated() {
    let mut scene = Scene3D::new(Vec3::ZERO);
    scene.add(Occluder::sphere(Vec3::ZERO, 1.2).with_albedo(Vec3::splat(0.5)));
    let mut s = settings(MergeMode::Plain);
    s.background = Vec3::ZERO;
    let field = RadianceCascades3D::build(&scene, s, None);
    let level0 = &field.levels()[0];
    let inactive = level0.probe_count() - level0.active_probes();
    let relocated = level0.probes.iter().filter(|p| p.relocated).count();
    // Deep interior probes deactivate; shallow ones relocate out.
    assert!(inactive > 0, "expected buried probes to deactivate");
    assert!(relocated > 0, "expected shallow probes to relocate");
    for probe in &level0.probes {
        if probe.active {
            assert!(
                scene.sdf(probe.position) >= -1e-4,
                "active probe inside geometry at {:?}",
                probe.position
            );
        }
    }
    // With relocation off, shallow probes deactivate instead.
    s.relocate_probes = false;
    let field = RadianceCascades3D::build(&scene, s, None);
    assert!(field.levels()[0].active_probes() < level0.active_probes());
}

#[test]
fn bounce_feedback_colours_floor_light() {
    // First build: floor is black from above (emissive only).
    // After feedback iterations the red floor returns red-tinted
    // light upward, so downward-facing irradiance grows and reddens.
    let scene = room_scene(false);
    let mut solver = GiSolver3D::new(
        settings(MergeMode::Plain),
        TemporalSettings {
            hysteresis: 0.0,
            change_scale: 0.0,
        },
    );
    solver.update(&scene);
    let first = solver.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
    for _ in 0..8 {
        solver.update(&scene);
    }
    let later = solver.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
    assert!(
        later.luminance() > first.luminance() * 1.5,
        "first {first:?} later {later:?}"
    );
    assert!(later.x > later.y * 1.8, "floor bounce should be red: {later:?}");
}

#[test]
fn convergence_contraction() {
    // Static scene, bounce on, no hysteresis: pure fixed-point
    // iteration must contract geometrically to tolerance.
    let scene = room_scene(false);
    let mut s = settings(MergeMode::Plain);
    s.bounds_min = Vec3::splat(-2.0);
    s.bounds_max = Vec3::splat(2.0);
    s.levels = 3;
    let mut solver = GiSolver3D::new(
        s,
        TemporalSettings {
            hysteresis: 0.0,
            change_scale: 0.0,
        },
    );
    let report = solver.solve(&scene, 1e-4, 60);
    assert!(report.converged, "deltas {:?}", report.mean_deltas);
    assert!(report.iterations < 60);
    assert!(
        report.contraction_ratio() < 0.01,
        "ratio {} deltas {:?}",
        report.contraction_ratio(),
        report.mean_deltas
    );
    // Deltas shrink across the run (allow the first feedback step
    // to be the largest, then monotone-ish decay).
    let d = &report.mean_deltas;
    assert!(d[d.len() - 1] < d[1] * 0.05, "deltas {d:?}");
    assert!(d[d.len() - 1] < 1e-4);
}

#[test]
fn temporal_hysteresis_lags_and_adapts() {
    let lit = room_scene(false);
    let mut dark = room_scene(false);
    dark.occluders.retain(|o| o.emissive == Vec3::ZERO);
    let p = Vec3::new(1.0, 1.5, 0.0);

    // Fixed high hysteresis: after the light goes out, one update
    // still holds most of the old field (lag), then decays.
    let mut s = settings(MergeMode::Plain);
    s.bounce_strength = 0.0; // isolate hysteresis from feedback
    let mut fixed = GiSolver3D::new(
        s,
        TemporalSettings {
            hysteresis: 0.95,
            change_scale: 0.0,
        },
    );
    for _ in 0..3 {
        fixed.update(&lit);
    }
    let before = fixed.field().unwrap().sample_mean_radiance(p).luminance();
    fixed.update(&dark);
    let after_one = fixed.field().unwrap().sample_mean_radiance(p).luminance();
    assert!(after_one < before, "must respond: {before} -> {after_one}");
    assert!(
        after_one > before * 0.7,
        "hysteresis 0.95 must lag: {before} -> {after_one}"
    );

    // Adaptive hysteresis with a small change scale responds to the
    // same switch much faster.
    let mut adaptive = GiSolver3D::new(
        s,
        TemporalSettings {
            hysteresis: 0.95,
            change_scale: 0.05,
        },
    );
    for _ in 0..3 {
        adaptive.update(&lit);
    }
    adaptive.update(&dark);
    let adaptive_after = adaptive
        .field()
        .unwrap()
        .sample_mean_radiance(p)
        .luminance();
    assert!(
        adaptive_after < after_one * 0.8,
        "adaptive {adaptive_after} vs fixed {after_one}"
    );

    // Reset drops history: next update equals a fresh build.
    fixed.reset();
    assert!(fixed.field().is_none());
    fixed.update(&dark);
    let fresh = RadianceCascades3D::build(&dark, s, None)
        .sample_mean_radiance(p)
        .luminance();
    let reset_value = fixed.field().unwrap().sample_mean_radiance(p).luminance();
    assert!((reset_value - fresh).abs() < 1e-6);
}

#[test]
fn brick_backend_feeds_solver() {
    let scene = room_scene(false);
    let grid = BrickGrid::build(&scene.occluders, Vec3::splat(-4.0), 0.125, [8, 8, 8], 0.0);
    let analytic = RadianceCascades3D::build(&scene, settings(MergeMode::Plain), None);
    let brick = RadianceCascades3D::build(&grid, settings(MergeMode::Plain), None);
    let p = Vec3::new(1.0, 1.5, 0.0);
    let a = analytic.sample_mean_radiance(p).luminance();
    let b = brick.sample_mean_radiance(p).luminance();
    // Same solver, SDF backend: same ballpark (voxel resolution),
    // and still brighter near the emitter than far away.
    assert!(b > a * 0.4 && b < a * 2.5, "analytic {a} brick {b}");
    let far = brick
        .sample_mean_radiance(Vec3::new(-2.0, 1.5, 0.0))
        .luminance();
    assert!(b > far * 2.0, "brick near {b} far {far}");
}

#[test]
fn build3_is_deterministic() {
    let a = RadianceCascades3D::build(&room_scene(true), settings(MergeMode::TrilinearFix), None);
    let b = RadianceCascades3D::build(&room_scene(true), settings(MergeMode::TrilinearFix), None);
    for p in [Vec3::ZERO, Vec3::new(-1.5, 1.5, 0.0), Vec3::new(2.5, -0.5, 1.0)] {
        let va = a.sample_irradiance(p, Vec3::new(0.0, 1.0, 0.0));
        let vb = b.sample_irradiance(p, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(va.x.to_bits(), vb.x.to_bits());
        assert_eq!(va.y.to_bits(), vb.y.to_bits());
        assert_eq!(va.z.to_bits(), vb.z.to_bits());
    }
}
