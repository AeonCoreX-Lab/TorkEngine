use tork_fluid::{BoundaryBox, Emitter, Fluid, FluidSettings, Kernel, SpatialHash, Vec3};

fn tank(cells: usize) -> Fluid {
    let s = FluidSettings::default().spacing;
    let side = cells as f32 * s;
    let mut fluid = Fluid::new(FluidSettings::default());
    fluid.set_boundary(Some(BoundaryBox::new(
        Vec3::ZERO,
        Vec3::new(side, side, side),
    )));
    fluid.add_block(
        Vec3::new(s * 0.5, s * 0.5, s * 0.5),
        Vec3::new(side - s * 0.5, side - s * 0.5, side - s * 0.5),
    );
    fluid
}

#[test]
fn kernel_support_and_rest_density() {
    let k = Kernel::new(0.1);
    assert!(k.weight(0.0) > k.weight(0.05));
    assert_eq!(k.weight(0.1), 0.0);
    assert_eq!(k.weight(0.2), 0.0);
    assert_eq!(k.grad(Vec3::ZERO), Vec3::ZERO);
    assert!(k.grad(Vec3::new(0.05, 0.0, 0.0)).x < 0.0);
    // Lattice rest density is near the continuum value mass/spacing^3.
    let rho0 = k.lattice_rest_density(0.05, 0.125);
    let continuum = 0.125 / 0.05f32.powi(3);
    assert!(
        (rho0 / continuum - 1.0).abs() < 0.25,
        "rho0={rho0} continuum={continuum}"
    );
}

#[test]
fn spatial_hash_matches_brute_force() {
    // Deterministic pseudo-random cloud.
    let mut rng = tork_fluid::Rng::new(42);
    let positions: Vec<Vec3> = (0..500)
        .map(|_| {
            Vec3::new(
                rng.next_signed() * 0.5 + 0.5,
                rng.next_signed() * 0.5 + 0.5,
                rng.next_signed() * 0.5 + 0.5,
            )
        })
        .collect();
    let radius = 0.1;
    let mut hash = SpatialHash::new(radius);
    hash.rebuild(&positions);
    for i in 0..positions.len() {
        let mut got = Vec::new();
        hash.neighbours(&positions, i, radius, &mut got);
        got.sort_unstable();
        let mut want: Vec<u32> = (0..positions.len() as u32)
            .filter(|&j| {
                j as usize != i
                    && (positions[i] - positions[j as usize]).length_sq() < radius * radius
            })
            .collect();
        want.sort_unstable();
        assert_eq!(got, want, "particle {i}");
    }
}

#[test]
fn settled_block_is_stable_and_contained() {
    let mut fluid = tank(10); // 1000 particles filling the tank
    let n = fluid.particle_count();
    assert_eq!(n, 1000);
    fluid.step_batch(240, 1.0 / 60.0); // 4 simulated seconds
    let st = fluid.stats();
    assert_eq!(st.particles, n, "particle count must be conserved");
    for p in fluid.positions() {
        assert!(p.is_finite(), "non-finite position {p:?}");
        assert!(
            p.x >= 0.0 && p.x <= 0.5 && p.y >= 0.0 && p.y <= 0.5 && p.z >= 0.0 && p.z <= 0.5,
            "escaped tank: {p:?}"
        );
    }
    assert!(st.max_speed < 0.5, "settled fluid still fast: {}", st.max_speed);
    assert!(
        st.mean_density_error < 0.15,
        "mean density error {}",
        st.mean_density_error
    );
}

#[test]
fn dam_break_conserves_volume_ish_and_settles() {
    // Block occupying the left half of a wider tank collapses and
    // spreads; particle count is exact and mean density stays near
    // rest (volume conservation-ish), height drops, energy decays.
    let s = FluidSettings::default().spacing;
    let mut fluid = Fluid::new(FluidSettings::default());
    fluid.set_boundary(Some(BoundaryBox::new(
        Vec3::ZERO,
        Vec3::new(1.0, 0.6, 0.4),
    )));
    fluid.add_block(
        Vec3::new(s * 0.5, s * 0.5, s * 0.5),
        Vec3::new(0.4 - s * 0.5, 0.4 - s * 0.5, 0.4 - s * 0.5),
    );
    let n = fluid.particle_count();
    let height = |f: &Fluid| {
        f.positions().iter().map(|p| p.y).fold(0.0f32, f32::max)
    };
    let h0 = height(&fluid);
    fluid.step_batch(30, 1.0 / 60.0);
    let ke_mid = fluid.stats().kinetic_energy;
    assert!(ke_mid > 0.0, "dam break should be moving at 0.5s");
    fluid.step_batch(330, 1.0 / 60.0); // to 6s total
    let st = fluid.stats();
    assert_eq!(st.particles, n);
    assert!(height(&fluid) < h0 * 0.75, "height {} vs initial {h0}", height(&fluid));
    // Spread along the tank floor.
    let max_x = fluid.positions().iter().map(|p| p.x).fold(0.0f32, f32::max);
    assert!(max_x > 0.7, "fluid did not spread: max_x={max_x}");
    assert!(
        st.mean_density_error < 0.2,
        "mean density error {}",
        st.mean_density_error
    );
    assert!(
        st.kinetic_energy < ke_mid * 0.25,
        "energy did not decay: {} vs mid {ke_mid}",
        st.kinetic_energy
    );
    for p in fluid.positions() {
        assert!(p.is_finite());
        assert!(p.x >= 0.0 && p.x <= 1.0 && p.y >= 0.0 && p.y <= 0.6 && p.z >= 0.0 && p.z <= 0.4);
    }
}

#[test]
fn deterministic_bitwise() {
    let run = || {
        let mut fluid = tank(8);
        fluid.add_emitter(Emitter::new(
            Vec3::new(0.2, 0.39, 0.2),
            Vec3::new(0.3, -0.5, 0.0),
            0.03,
            120.0,
            7,
        ));
        fluid.step_batch(120, 1.0 / 60.0);
        fluid
            .positions()
            .iter()
            .map(|p| (p.x.to_bits(), p.y.to_bits(), p.z.to_bits()))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn emitter_rate_and_cap() {
    let settings = FluidSettings {
        max_particles: 300,
        gravity: Vec3::ZERO,
        ..FluidSettings::default()
    };
    let mut fluid = Fluid::new(settings);
    fluid.set_boundary(Some(BoundaryBox::new(
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(1.0, 1.0, 1.0),
    )));
    fluid.add_emitter(Emitter::new(
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        0.02,
        600.0,
        3,
    ));
    fluid.step_batch(30, 1.0 / 60.0); // 0.5s at 600/s = 300, hits cap
    assert_eq!(fluid.particle_count(), 300);
    fluid.step_batch(30, 1.0 / 60.0);
    assert_eq!(fluid.particle_count(), 300, "cap must hold");
}

#[test]
fn viscosity_damps_relative_motion() {
    // Two interleaved streams moving against each other in zero
    // gravity: higher XSPH viscosity must remove more kinetic energy.
    let run = |viscosity: f32| {
        let settings = FluidSettings {
            gravity: Vec3::ZERO,
            viscosity,
            ..FluidSettings::default()
        };
        let mut fluid = Fluid::new(settings);
        fluid.set_boundary(Some(BoundaryBox::new(
            Vec3::new(-0.5, -0.5, -0.5),
            Vec3::new(0.5, 0.5, 0.5),
        )));
        let s = FluidSettings::default().spacing;
        let mut i = 0;
        for ix in 0..8 {
            for iy in 0..8 {
                for iz in 0..8 {
                    let p = Vec3::new(
                        -0.175 + ix as f32 * s,
                        -0.175 + iy as f32 * s,
                        -0.175 + iz as f32 * s,
                    );
                    let v = if i % 2 == 0 {
                        Vec3::new(0.5, 0.0, 0.0)
                    } else {
                        Vec3::new(-0.5, 0.0, 0.0)
                    };
                    fluid.add_particle(p, v);
                    i += 1;
                }
            }
        }
        fluid.step_batch(60, 1.0 / 60.0);
        fluid.stats().kinetic_energy
    };
    let inviscid = run(0.0);
    let viscous = run(0.3);
    assert!(
        viscous < inviscid * 0.8,
        "viscous KE {viscous} vs inviscid {inviscid}"
    );
}

#[test]
fn free_fall_without_boundary() {
    let mut fluid = Fluid::new(FluidSettings::default());
    fluid.add_particle(Vec3::ZERO, Vec3::ZERO);
    fluid.step_batch(60, 1.0 / 60.0); // 1 s
    let p = fluid.positions()[0];
    // y ~ -0.5 g t^2 = -4.905 (semi-implicit Euler: slightly less).
    assert!(p.y < -4.5 && p.y > -5.2, "y={}", p.y);
    assert_eq!(p.x, 0.0);
}
