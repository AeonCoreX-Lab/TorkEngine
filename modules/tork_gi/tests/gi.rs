use tork_gi::{
    ambient_occlusion_default, sphere_trace, BrickGrid, CascadeOccluder, CascadeSettings,
    Occluder, RadianceCascades, Scene2D, Vec2, Vec3,
};

fn sphere_grid() -> BrickGrid {
    // Sphere radius 1 at origin inside a 4x4x4 m region, 6.25 cm voxels.
    let occ = vec![Occluder::sphere(Vec3::ZERO, 1.0)
        .with_albedo(Vec3::new(0.8, 0.2, 0.2))
        .with_emissive(Vec3::new(0.1, 0.0, 0.0))];
    BrickGrid::build(&occ, Vec3::splat(-2.0), 0.0625, [8, 8, 8], 0.0)
}

#[test]
fn sdf_sign_and_distance() {
    let grid = sphere_grid();
    // Inside the sphere: negative, roughly -(1 - |p|).
    let inside = grid.sample_sdf(Vec3::ZERO);
    assert!(inside < -0.8, "centre sdf {inside}");
    // On the surface: near zero.
    let surface = grid.sample_sdf(Vec3::new(1.0, 0.0, 0.0));
    assert!(surface.abs() < 0.1, "surface sdf {surface}");
    // Outside: positive and close to the analytic distance.
    let outside = grid.sample_sdf(Vec3::new(1.5, 0.0, 0.0));
    assert!((outside - 0.5).abs() < 0.1, "outside sdf {outside}");
    // Monotonic along a ray away from the centre.
    let d1 = grid.sample_sdf(Vec3::new(1.2, 0.0, 0.0));
    let d2 = grid.sample_sdf(Vec3::new(1.6, 0.0, 0.0));
    assert!(d2 > d1);
}

#[test]
fn box_sdf_and_material() {
    let occ = vec![Occluder::box_min_max(
        Vec3::new(-1.0, -0.5, -1.0),
        Vec3::new(1.0, 0.5, 1.0),
    )
    .with_emissive(Vec3::new(2.0, 1.0, 0.5))];
    // Analytic check first.
    assert!((occ[0].sdf(Vec3::new(0.0, 1.5, 0.0)) - 1.0).abs() < 1e-6);
    assert!(occ[0].sdf(Vec3::ZERO) < 0.0);
    let grid = BrickGrid::build(&occ, Vec3::splat(-2.0), 0.0625, [8, 8, 8], 0.0);
    assert!(grid.sample_sdf(Vec3::ZERO) < 0.0);
    assert!(grid.sample_sdf(Vec3::new(0.0, 1.5, 0.0)) > 0.5);
    let (_, emissive) = grid.sample_material(Vec3::ZERO);
    assert!(emissive.x > 1.0, "emissive {emissive:?}");
}

#[test]
fn bricks_are_sparse() {
    let grid = sphere_grid();
    assert!(grid.allocated_bricks() > 0);
    assert!(
        grid.allocated_bricks() < grid.total_bricks(),
        "allocated {} of {}",
        grid.allocated_bricks(),
        grid.total_bricks()
    );
    // Far corner is unallocated space: reports the narrow band.
    let far = grid.sample_sdf(Vec3::new(-1.9, -1.9, -1.9));
    assert!((far - grid.narrow_band()).abs() < 1e-6, "far {far}");
}

#[test]
fn ray_hit_and_miss() {
    let grid = sphere_grid();
    // Straight at the sphere from x = -1.9: surface at x = -1.
    let hit = sphere_trace(&grid, Vec3::new(-1.9, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 10.0)
        .expect("ray should hit the sphere");
    assert!((hit.distance - 0.9).abs() < 0.15, "dist {}", hit.distance);
    assert!(hit.normal.x < -0.8, "normal {:?}", hit.normal);
    assert!(hit.albedo.x > hit.albedo.y, "red albedo {:?}", hit.albedo);
    // Parallel ray offset above the sphere misses.
    let miss = sphere_trace(&grid, Vec3::new(-1.9, 1.8, 0.0), Vec3::new(1.0, 0.0, 0.0), 10.0);
    assert!(miss.is_none());
    // Ray pointing away misses; max_distance cuts off a real hit.
    assert!(sphere_trace(&grid, Vec3::new(-1.9, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), 10.0)
        .is_none());
    assert!(sphere_trace(&grid, Vec3::new(-1.9, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 0.3)
        .is_none());
}

#[test]
fn occlusion_darker_near_wall() {
    // Floor slab top at y = 0, plus a wall slab at x in [0.5, 1.5].
    let occ = vec![
        Occluder::box_min_max(Vec3::new(-2.0, -1.0, -2.0), Vec3::new(2.0, 0.0, 2.0)),
        Occluder::box_min_max(Vec3::new(0.5, 0.0, -2.0), Vec3::new(1.5, 2.0, 2.0)),
    ];
    let grid = BrickGrid::build(&occ, Vec3::splat(-2.0), 0.0625, [8, 8, 8], 0.0);
    let up = Vec3::new(0.0, 1.0, 0.0);
    // Open floor far from the wall.
    let open = ambient_occlusion_default(&grid, Vec3::new(-1.5, 0.05, 0.0), up);
    // Tucked into the floor/wall corner.
    let corner = ambient_occlusion_default(&grid, Vec3::new(0.4, 0.05, 0.0), up);
    assert!((0.0..=1.0).contains(&open) && (0.0..=1.0).contains(&corner));
    assert!(corner < open, "corner {corner} vs open {open}");
    // Pointing away from all geometry is fully open.
    let sky = ambient_occlusion_default(&grid, Vec3::new(-1.5, 1.9, 0.0), up);
    assert!(sky > 0.95, "sky {sky}");
}

fn cascade_scene(with_wall: bool) -> RadianceCascades {
    let mut scene = Scene2D::new();
    scene.add(CascadeOccluder::circle(
        Vec2::new(6.0, 4.0),
        0.75,
        Vec3::splat(3.0),
    ));
    if with_wall {
        scene.add(CascadeOccluder::segment(
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 8.0),
            Vec3::ZERO,
        ));
    }
    RadianceCascades::build(
        &scene,
        CascadeSettings {
            levels: 5,
            base_spacing: 0.5,
            base_directions: 8,
            base_interval: 0.25,
            ..CascadeSettings::default()
        },
    )
}

#[test]
fn cascade_structure() {
    let rc = cascade_scene(false);
    assert_eq!(rc.levels().len(), 5);
    // Spacing and directions double; intervals tile without gaps.
    for (l, level) in rc.levels().iter().enumerate() {
        assert_eq!(level.directions, 8 << l);
        assert!((level.spacing - 0.5 * (1 << l) as f32).abs() < 1e-6);
        if l > 0 {
            assert!((level.interval.0 - rc.levels()[l - 1].interval.1).abs() < 1e-6);
        }
    }
    assert!(rc.max_reach() > 7.0);
    assert!(rc.total_rays() > 0);
}

#[test]
fn cascade_brighter_near_emissive() {
    let rc = cascade_scene(false);
    let near = rc.sample_irradiance(Vec2::new(5.0, 4.0)).luminance();
    let far = rc.sample_irradiance(Vec2::new(1.0, 4.0)).luminance();
    assert!(near > far * 1.5, "near {near} far {far}");
    // Directional: looking at the emitter beats looking away.
    let towards = rc
        .sample_radiance(Vec2::new(3.0, 4.0), Vec2::new(1.0, 0.0))
        .luminance();
    let away = rc
        .sample_radiance(Vec2::new(3.0, 4.0), Vec2::new(-1.0, 0.0))
        .luminance();
    assert!(towards > away + 0.5, "towards {towards} away {away}");
}

#[test]
fn cascade_wall_occludes() {
    let open = cascade_scene(false)
        .sample_irradiance(Vec2::new(2.0, 4.0))
        .luminance();
    let walled = cascade_scene(true)
        .sample_irradiance(Vec2::new(2.0, 4.0))
        .luminance();
    assert!(walled < open, "walled {walled} open {open}");
}

#[test]
fn cascade_background_shows_through() {
    let scene = Scene2D::new();
    let rc = RadianceCascades::build(
        &scene,
        CascadeSettings {
            background: Vec3::new(0.2, 0.3, 0.4),
            ..CascadeSettings::default()
        },
    );
    let irr = rc.sample_irradiance(Vec2::new(4.0, 4.0));
    assert!((irr.x - 0.2).abs() < 1e-5 && (irr.z - 0.4).abs() < 1e-5, "{irr:?}");
}

#[test]
fn build_is_deterministic() {
    let a = sphere_grid();
    let b = sphere_grid();
    assert_eq!(a.allocated_bricks(), b.allocated_bricks());
    for p in [
        Vec3::ZERO,
        Vec3::new(1.3, 0.2, -0.4),
        Vec3::new(-1.9, 1.0, 1.0),
    ] {
        assert_eq!(a.sample_sdf(p).to_bits(), b.sample_sdf(p).to_bits());
    }
    let rc1 = cascade_scene(true).sample_irradiance(Vec2::new(2.0, 4.0));
    let rc2 = cascade_scene(true).sample_irradiance(Vec2::new(2.0, 4.0));
    assert_eq!(rc1.x.to_bits(), rc2.x.to_bits());
}
