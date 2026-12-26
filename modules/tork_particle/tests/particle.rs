use tork_particle::*;

fn quiet_emitter() -> Emitter {
    Emitter { rate_per_second: 0.0, ..Emitter::default() }
}

#[test]
fn emitter_rate_burst_and_capacity() {
    let mut ps = ParticleSystem::new(100, Emitter::default(), Forces::default(), 42);
    ps.update(1.0); // 50/s
    assert!(ps.alive() >= 45 && ps.alive() <= 50, "alive {}", ps.alive());
    let mut ps2 = ParticleSystem::new(10, quiet_emitter(), Forces::default(), 1);
    assert_eq!(ps2.burst(25), 10, "burst capped by capacity");
    assert_eq!(ps2.alive(), 10);
}

#[test]
fn particles_die_after_lifetime() {
    let emitter = Emitter { lifetime: 0.5, lifetime_jitter: 0.0, ..quiet_emitter() };
    let mut ps = ParticleSystem::new(100, emitter, Forces::default(), 3);
    ps.burst(20);
    ps.update(0.3);
    assert_eq!(ps.alive(), 20);
    ps.update(0.3);
    assert_eq!(ps.alive(), 0);
}

#[test]
fn gravity_pulls_down_drag_slows() {
    let emitter = Emitter {
        direction: [1.0, 0.0, 0.0],
        speed: 10.0,
        spread: 0.0,
        lifetime: 10.0,
        lifetime_jitter: 0.0,
        ..quiet_emitter()
    };
    let forces = Forces { drag: 0.0, ..Forces::default() };
    let mut ps = ParticleSystem::new(10, emitter, forces, 9);
    ps.burst(1);
    for _ in 0..60 {
        ps.update(1.0 / 60.0);
    }
    assert!(ps.pos[0][1] < -3.0, "fell under gravity: {}", ps.pos[0][1]);
    assert!(ps.pos[0][0] > 5.0, "travelled forward");
    // With heavy drag, horizontal travel is much less.
    let forces_drag = Forces { drag: 2.0, ..Forces::default() };
    let mut ps2 = ParticleSystem::new(10, emitter, forces_drag, 9);
    ps2.burst(1);
    for _ in 0..60 {
        ps2.update(1.0 / 60.0);
    }
    assert!(ps2.pos[0][0] < ps.pos[0][0] * 0.6);
}

#[test]
fn lifetime_curves_shape_size_and_alpha() {
    let c = Curve::fade_in_out();
    assert_eq!(c.eval(0.0), 0.0);
    assert_eq!(c.eval(0.5), 1.0);
    assert_eq!(c.eval(1.0), 0.0);
    let emitter = Emitter { lifetime: 1.0, lifetime_jitter: 0.0, start_size: 2.0, ..quiet_emitter() };
    let mut ps = ParticleSystem::new(10, emitter, Forces::default(), 5);
    ps.size_curve = Curve { keys: [(0.0, 0.5), (0.5, 1.0), (1.0, 2.0), (1.0, 2.0)] };
    ps.burst(1);
    ps.update(0.5);
    assert!((ps.size[0] - 2.0).abs() < 0.01, "size at mid-life {}", ps.size[0]);
    assert!(ps.alpha[0] > 0.9);
}

#[test]
fn particle_sim_is_deterministic_with_curl() {
    let run = || {
        let forces = Forces { curl_strength: 5.0, ..Forces::default() };
        let mut ps = ParticleSystem::new(500, Emitter::default(), forces, 777);
        for _ in 0..120 {
            ps.update(1.0 / 60.0);
        }
        ps.pos.iter().map(|p| p[0].to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn noise_bounded_and_curl_nonzero() {
    for i in 0..100 {
        let v = value_noise([i as f32 * 0.37, i as f32 * 0.11, 0.5], 42);
        assert!((-1.0..=1.0).contains(&v));
    }
    let c = curl_flow([0.3, 0.7, 1.1], 0.5, 42);
    let mag = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    assert!(mag > 0.01, "curl flow moves particles: {mag}");
    // Same input, same output.
    assert_eq!(c, curl_flow([0.3, 0.7, 1.1], 0.5, 42));
}

#[test]
fn ribbon_builds_tapered_strip_and_ages_out() {
    let mut ribbon = Ribbon::new(32, 0.5, 0.4);
    for i in 0..10 {
        ribbon.push([i as f32 * 0.2, 0.0, 0.0]);
    }
    assert_eq!(ribbon.points.len(), 10);
    let verts = ribbon.build_vertices([1.0, 5.0, 5.0]);
    assert_eq!(verts.len(), 20);
    assert!(verts[0].alpha > verts[18].alpha, "alpha tapers to tail");
    let head_width = (verts[0].pos[1] - verts[1].pos[1]).abs()
        + (verts[0].pos[2] - verts[1].pos[2]).abs();
    let tail_width = (verts[18].pos[1] - verts[19].pos[1]).abs()
        + (verts[18].pos[2] - verts[19].pos[2]).abs();
    assert!(head_width > tail_width, "width tapers");
    assert_eq!(Ribbon::strip_indices(10).len(), 9 * 6);
    ribbon.update(0.6);
    assert!(ribbon.points.is_empty(), "points aged out");
    // Too-close points are skipped.
    let mut r2 = Ribbon::new(8, 1.0, 0.2);
    r2.push([0.0, 0.0, 0.0]);
    r2.push([0.01, 0.0, 0.0]);
    assert_eq!(r2.points.len(), 1);
}

#[test]
fn skeletal2d_bind_pose_identity_and_rotation_deforms() {
    // Root at origin, child bone offset +x.
    let mut skel = Skeleton2d::new(vec![
        Bone2d::new("root", None, Affine2::identity()),
        Bone2d::new("arm", Some(0), Affine2::translation(1.0, 0.0)),
    ]);
    let verts = vec![
        Vertex2d { pos: [0.0, 0.0], uv: [0.0, 0.0], influences: [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)] },
        Vertex2d { pos: [2.0, 0.0], uv: [1.0, 0.0], influences: [(1, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)] },
        Vertex2d { pos: [1.5, 0.0], uv: [0.5, 0.0], influences: [(0, 0.5), (1, 0.5), (0, 0.0), (0, 0.0)] },
    ];
    let bound = skel.skin(&verts);
    assert!((bound[1][0] - 2.0).abs() < 1e-5 && bound[1][1].abs() < 1e-5, "bind pose unchanged");
    // Rotate the arm 90 degrees about its origin (at x=1).
    skel.bones[1].local = Affine2::translation(1.0, 0.0).compose(Affine2::rotation(std::f32::consts::FRAC_PI_2));
    let posed = skel.skin(&verts);
    assert!(posed[0][0].abs() < 1e-5, "root vertex stays");
    assert!((posed[1][0] - 1.0).abs() < 1e-4 && (posed[1][1] - 1.0).abs() < 1e-4,
        "tip rotated to (1,1): {:?}", posed[1]);
    // Blended vertex lands between the two influences.
    assert!((posed[2][0] - 1.25).abs() < 1e-4 && (posed[2][1] - 0.25).abs() < 1e-4, "blend midpoint: {:?}", posed[2]);
}

#[test]
fn affine_inverse_and_grid_mesh() {
    let m = Affine2::translation(3.0, -2.0)
        .compose(Affine2::rotation(0.7))
        .compose(Affine2::scale(2.0, 0.5));
    let p = [1.3, -0.6];
    let back = m.inverse().unwrap().apply(m.apply(p));
    assert!((back[0] - p[0]).abs() < 1e-5 && (back[1] - p[1]).abs() < 1e-5);
    let (verts, idx) = grid_mesh(4, 3, 2.0, 1.0);
    assert_eq!(verts.len(), 12);
    assert_eq!(idx.len(), 3 * 2 * 6);
    assert!(idx.iter().all(|&i| (i as usize) < verts.len()));
}

#[test]
fn compute_descriptor_contract() {
    let desc = ComputeDescriptor::for_system(10_000, &Emitter::default(), &Forces::default());
    assert_eq!(desc.dispatch_groups(), 40); // ceil(10000/256)
    assert_eq!(desc.buffers.len(), 3);
    assert_eq!(desc.total_buffer_bytes(), 3 * 16 * 10_000);
    assert!(!desc.uniform_layout().is_empty());
}
