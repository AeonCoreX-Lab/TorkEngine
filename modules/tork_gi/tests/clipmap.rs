use tork_gi::{AmbientCube, ClipmapGi, ClipmapSettings, Vec3};

fn small() -> ClipmapGi {
    let mut gi = ClipmapGi::new(
        ClipmapSettings { levels: 3, cells: 16, finest_cell: 1.0, rays_per_cell: 64, inject_alpha: 1.0 },
        Vec3::splat(0.2),
    );
    gi.move_to(Vec3::ZERO);
    gi
}

#[test]
fn ambient_cube_constant_resolves_constant() {
    let c = AmbientCube::constant(Vec3::new(1.0, 0.5, 0.25));
    for n in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.3, 0.8, -0.5), Vec3::new(0.0, -1.0, 0.0)] {
        let s = c.sample(n);
        assert!((s.x - 1.0).abs() < 1e-5 && (s.y - 0.5).abs() < 1e-5, "{s:?}");
    }
}

#[test]
fn sky_only_scene_gives_sky_irradiance() {
    let mut gi = small();
    gi.update(usize::MAX);
    let e = gi.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert!((e.x - 0.2).abs() < 0.02, "{e:?}");
}

#[test]
fn red_wall_bleeds_colour() {
    let mut gi = small();
    // Opaque red wall at x = +3..4, spanning the view.
    for y in -6..6 {
        for z in -6..6 {
            gi.inject_surface(
                Vec3::new(3.5, y as f32 + 0.5, z as f32 + 0.5),
                Vec3::new(2.0, 0.05, 0.05),
                1.0,
            );
        }
    }
    gi.update(usize::MAX);
    let facing = gi.sample_irradiance(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
    let away = gi.sample_irradiance(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0));
    assert!(facing.x > away.x + 0.1, "facing {facing:?} away {away:?}");
    assert!(facing.x > facing.y, "red bleed expected {facing:?}");
}

#[test]
fn toroidal_move_fills_only_entering_slab() {
    let mut gi = small();
    gi.update(usize::MAX);
    let before = gi.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    // Move one finest cell: only a slab per level is new, far less
    // than the whole 3 * 16^3 storage.
    let filled = gi.move_to(Vec3::new(1.0, 0.0, 0.0));
    assert!(filled > 0 && filled < 3 * 16 * 16 * 2, "filled {filled}");
    let after = gi.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert!((before.x - after.x).abs() < 0.05, "{before:?} vs {after:?}");
    // No move, no fill.
    assert_eq!(gi.move_to(Vec3::new(1.0, 0.0, 0.0)), 0);
}

#[test]
fn budget_is_respected_and_never_updated_first() {
    let mut gi = small();
    let stats = gi.update(100);
    assert_eq!(stats.cells_refreshed, 100);
    let stats = gi.update(50);
    assert_eq!(stats.cells_refreshed, 50);
}

#[test]
fn foliage_opacity_partially_transmits() {
    let mut opaque = small();
    let mut foliage = small();
    for (gi, opacity) in [(&mut opaque, 1.0f32), (&mut foliage, 0.3f32)] {
        for y in -6..6 {
            for z in -6..6 {
                gi.inject_surface(
                    Vec3::new(3.5, y as f32 + 0.5, z as f32 + 0.5),
                    Vec3::new(0.0, 0.4, 0.0),
                    opacity,
                );
            }
        }
        gi.update(usize::MAX);
    }
    let o = opaque.sample_irradiance(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
    let f = foliage.sample_irradiance(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
    // Semi-transparent foliage lets more sky through than opaque.
    assert!(f.x > o.x, "foliage {f:?} opaque {o:?}");
    assert!(f.y > 0.2, "foliage still tints {f:?}");
}

#[test]
fn invalidation_clears_scene() {
    let mut gi = small();
    gi.inject_surface(Vec3::new(3.5, 0.5, 0.5), Vec3::splat(5.0), 1.0);
    let cleared = gi.invalidate_box(Vec3::new(3.0, 0.0, 0.0), Vec3::new(4.0, 1.0, 1.0));
    assert!(cleared >= 1);
    gi.update(usize::MAX);
    let e = gi.sample_irradiance(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
    assert!(e.x < 0.3, "cleared wall must not light {e:?}");
}

#[test]
fn feedback_iteration_adds_bounce_energy() {
    // Floor lit only by bounce: inject floor radiance derived from
    // current irradiance each round (the G-buffer feedback loop);
    // total irradiance must grow beyond the first round.
    let mut gi = small();
    let mut first = 0.0f32;
    for round in 0..4 {
        for x in -6..6 {
            for z in -6..6 {
                let pos = Vec3::new(x as f32 + 0.5, -2.5, z as f32 + 0.5);
                let e = gi.sample_irradiance(pos, Vec3::new(0.0, 1.0, 0.0));
                let lit = Vec3::splat(0.6) + e * 0.5; // direct + bounce
                gi.inject_surface(pos, lit, 1.0);
            }
        }
        gi.update(usize::MAX);
        let e = gi.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0)).x;
        if round == 0 {
            first = e;
        } else if round == 3 {
            assert!(e > first + 0.01, "bounce must accumulate {first} -> {e}");
        }
    }
}

#[test]
fn extent_and_memory_scale_with_levels_not_world() {
    let gi = small();
    assert_eq!(gi.world_extent(), 64.0); // 1m * 4 * 16 cells
    assert!(gi.memory_bytes() < 4 * 1024 * 1024, "{}", gi.memory_bytes());
}
