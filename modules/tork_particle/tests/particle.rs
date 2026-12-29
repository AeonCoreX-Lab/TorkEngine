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
    assert_eq!(desc.dispatch_groups(), 157); // ceil(10000/64)
    assert_eq!(desc.buffers.len(), 4); // 3 SoA + colliders
    assert_eq!(desc.staging_buffer_bytes(), 3 * 16 * 10_000);
    assert_eq!(
        desc.total_buffer_bytes(),
        3 * 16 * 10_000 + MAX_GPU_COLLIDERS * 48
    );
    assert_eq!(desc.uniform_bytes, UNIFORM_BYTES);
    assert!(!desc.uniform_layout().is_empty());
}

// ---- collision / sorting / GPU packing ---------------------------

fn single_particle(pos: [f32; 3], vel: [f32; 3]) -> ParticleSystem {
    let emitter = Emitter {
        rate_per_second: 0.0,
        lifetime: 100.0,
        lifetime_jitter: 0.0,
        start_size: 0.2, // collision radius 0.1 at default scale
        ..Emitter::default()
    };
    let forces = Forces { gravity: [0.0; 3], drag: 0.0, ..Forces::default() };
    let mut ps = ParticleSystem::new(16, emitter, forces, 7);
    ps.burst(1);
    ps.pos[0] = pos;
    ps.vel[0] = vel;
    ps
}

#[test]
fn plane_bounce_restitution_and_coulomb_friction() {
    let mut ps = single_particle([0.0, 0.11, 0.0], [2.0, -4.0, 0.0]);
    ps.colliders.push(Collider::ground(0.0, 0.5, 0.25));
    ps.update(0.01);
    // Contact at y = radius, a quarter into the step.
    assert!((ps.pos[0][1] - 0.1).abs() < 1e-6, "y {}", ps.pos[0][1]);
    assert!((ps.pos[0][0] - 0.005).abs() < 1e-6, "x {}", ps.pos[0][0]);
    // vy: -4 mirrored at e=0.5. vx: Coulomb reduction
    // min(2, mu(1+e)|vn|) = min(2, 0.25*1.5*4) = 1.5.
    assert!((ps.vel[0][1] - 2.0).abs() < 1e-6, "vy {}", ps.vel[0][1]);
    assert!((ps.vel[0][0] - 0.5).abs() < 1e-6, "vx {}", ps.vel[0][0]);
}

#[test]
fn resting_contact_does_not_jitter_or_sink() {
    let mut ps = single_particle([0.0, 0.5, 0.0], [0.0; 3]);
    ps.forces.gravity = [0.0, -9.8, 0.0];
    ps.colliders.push(Collider::ground(0.0, 0.3, 0.5));
    for _ in 0..180 {
        ps.update(1.0 / 60.0);
    }
    assert!((ps.pos[0][1] - 0.1).abs() < 1e-4, "resting y {}", ps.pos[0][1]);
    assert!(ps.vel[0][1].abs() < 1e-6, "resting vy {}", ps.vel[0][1]);
}

#[test]
fn sphere_bounce_and_containment() {
    let bounce = CollisionResponse::Bounce {
        restitution: 1.0,
        friction: 0.0,
        rest_speed: 0.0,
    };
    let mut ps = single_particle([1.13, 0.0, 0.0], [-4.0, 0.0, 0.0]);
    ps.colliders.push(Collider::sphere([0.0; 3], 1.0, bounce));
    ps.update(0.01);
    assert!((ps.pos[0][0] - 1.1).abs() < 1e-6, "x {}", ps.pos[0][0]);
    assert!((ps.vel[0][0] - 4.0).abs() < 1e-6, "elastic vx {}", ps.vel[0][0]);

    // Container: kept inside r - particle_radius, reflected.
    let mut ps = single_particle([0.85, 0.0, 0.0], [4.0, 0.0, 0.0]);
    ps.colliders.push(Collider::sphere_container(
        [0.0; 3],
        1.0,
        CollisionResponse::Bounce { restitution: 0.5, friction: 0.0, rest_speed: 0.0 },
    ));
    ps.update(0.02);
    assert!((ps.pos[0][0] - 0.9).abs() < 1e-6, "contained x {}", ps.pos[0][0]);
    assert!((ps.vel[0][0] + 2.0).abs() < 1e-6, "contained vx {}", ps.vel[0][0]);
}

#[test]
fn continuous_collision_prevents_tunnelling() {
    // 100 m/s through the ground plane in one 50 ms step.
    let mut ps = single_particle([0.0, 1.0, 0.0], [0.0, -100.0, 0.0]);
    ps.colliders.push(Collider::ground(0.0, 0.5, 0.0));
    ps.update(0.05);
    assert!((ps.pos[0][1] - 0.1).abs() < 1e-5, "y {}", ps.pos[0][1]);
    assert!((ps.vel[0][1] - 50.0).abs() < 1e-4, "vy {}", ps.vel[0][1]);

    // 100 m/s straight through a sphere: segment test catches it.
    let mut ps = single_particle([2.0, 0.0, 0.0], [-100.0, 0.0, 0.0]);
    ps.colliders.push(Collider::sphere(
        [0.0; 3],
        1.0,
        CollisionResponse::Bounce { restitution: 0.5, friction: 0.0, rest_speed: 0.0 },
    ));
    ps.update(0.05);
    assert!((ps.pos[0][0] - 1.1).abs() < 1e-5, "x {}", ps.pos[0][0]);
    assert!((ps.vel[0][0] - 50.0).abs() < 1e-4, "vx {}", ps.vel[0][0]);

    // Same speed, offset path misses the sphere entirely.
    let mut ps = single_particle([2.0, 2.0, 0.0], [-100.0, 0.0, 0.0]);
    ps.colliders.push(Collider::sphere(
        [0.0; 3],
        1.0,
        CollisionResponse::Bounce { restitution: 0.5, friction: 0.0, rest_speed: 0.0 },
    ));
    ps.update(0.05);
    assert!((ps.pos[0][0] + 3.0).abs() < 1e-5, "missed x {}", ps.pos[0][0]);
    assert!((ps.vel[0][0] + 100.0).abs() < 1e-4);
}

#[test]
fn kill_and_stick_responses() {
    let mut ps = single_particle([0.0, 0.11, 0.0], [0.0, -4.0, 0.0]);
    ps.colliders.push(Collider::plane(
        [0.0, 1.0, 0.0],
        [0.0; 3],
        CollisionResponse::Kill,
    ));
    ps.update(0.01);
    assert_eq!(ps.alive(), 0, "kill plane removes the particle");

    let mut ps = single_particle([0.0, 0.11, 0.0], [1.0, -4.0, 0.0]);
    ps.colliders.push(Collider::plane(
        [0.0, 1.0, 0.0],
        [0.0; 3],
        CollisionResponse::Stick,
    ));
    ps.update(0.01);
    assert_eq!(ps.alive(), 1);
    assert_eq!(ps.vel[0], [0.0; 3]);
    assert!((ps.pos[0][1] - 0.1).abs() < 1e-6);
}

#[test]
fn depth_sorting_back_to_front() {
    let emitter = Emitter { rate_per_second: 0.0, lifetime: 100.0, ..Emitter::default() };
    let mut ps = ParticleSystem::new(16, emitter, Forces::default(), 3);
    ps.burst(5);
    for (i, x) in [0.0f32, 5.0, 2.0, 5.0, -3.0].iter().enumerate() {
        ps.pos[i] = [*x, 0.0, 0.0];
        ps.age[i] = i as f32; // tag to verify SoA consistency
    }
    let mut order = vec![999u32; 3]; // reused buffer, junk cleared
    ps.sorted_indices([0.0; 3], &mut order);
    // Farthest first; the two at distance 5 tie-break by index.
    assert_eq!(order, vec![1, 3, 4, 2, 0]);
    // Simulation order untouched by index sorting.
    assert_eq!(ps.pos[0][0], 0.0);

    ps.sort_back_to_front([0.0; 3]);
    let xs: Vec<f32> = ps.pos.iter().map(|p| p[0]).collect();
    assert_eq!(xs, vec![5.0, 5.0, -3.0, 2.0, 0.0]);
    assert_eq!(ps.age, vec![1.0, 3.0, 4.0, 2.0, 0.0], "all SoA arrays permuted together");
}

fn decode_f32(bytes: &[u8], float_index: usize) -> f32 {
    let offset = float_index * 4;
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn gpu_buffer_packing_contract() {
    let emitter = Emitter { rate_per_second: 0.0, lifetime: 100.0, ..Emitter::default() };
    let mut ps = ParticleSystem::new(4, emitter, Forces::default(), 11);
    ps.burst(2);
    ps.pos[0] = [1.0, 2.0, 3.0];
    ps.size[0] = 0.5;
    ps.vel[0] = [4.0, 5.0, 6.0];
    ps.age[0] = 0.25;
    ps.lifetime[0] = 2.0;
    ps.alpha[0] = 0.75;
    ps.seed[0] = 0.125;
    ps.pos[1] = [7.0, 8.0, 9.0];

    let desc = ComputeDescriptor::for_system(4, &emitter, &Forces::default());
    assert_eq!(desc.staging_buffer_bytes(), 3 * 16 * 4);
    let mut staging = vec![0u8; desc.staging_buffer_bytes()];
    assert_eq!(pack_all(&desc, &ps, None, &mut staging), 2);
    // PositionSize region (binding 0): slot 0 then slot 1.
    assert_eq!(decode_f32(&staging, 0), 1.0);
    assert_eq!(decode_f32(&staging, 3), 0.5);
    assert_eq!(decode_f32(&staging, 4), 7.0);
    // VelocityAge region starts at capacity*16 = 64 bytes = float 16.
    assert_eq!(desc.staging_offset(BufferKind::VelocityAge), 64);
    assert_eq!(decode_f32(&staging, 16), 4.0);
    assert_eq!(decode_f32(&staging, 19), 0.25);
    // Meta region: lifetime, alpha, seed, pad.
    assert_eq!(desc.staging_offset(BufferKind::Meta), 128);
    assert_eq!(decode_f32(&staging, 32), 2.0);
    assert_eq!(decode_f32(&staging, 33), 0.75);
    assert_eq!(decode_f32(&staging, 34), 0.125);
    assert_eq!(decode_f32(&staging, 35), 0.0);

    // Sorted order packs farthest first; short buffer truncates.
    let mut order = Vec::new();
    ps.sorted_indices([0.0; 3], &mut order);
    let mut one = [0u8; 16];
    assert_eq!(
        pack_buffer(BufferKind::PositionSize, &ps, Some(&order), &mut one),
        1
    );
    assert_eq!(decode_f32(&one, 0), 7.0, "farthest particle packed first");
}

#[test]
fn gpu_uniform_packing_contract() {
    let emitter = Emitter {
        pos: [1.0, 2.0, 3.0],
        direction: [0.0, 1.0, 0.0],
        speed: 3.0,
        spread: 0.3,
        rate_per_second: 10.0,
        lifetime: 2.0,
        lifetime_jitter: 0.5,
        start_size: 0.2,
    };
    let forces = Forces {
        gravity: [0.0, -9.8, 0.0],
        drag: 0.1,
        wind: [1.0, 0.0, 0.0],
        curl_strength: 2.0,
        curl_scale: 0.5,
        attractor: Some(([4.0, 5.0, 6.0], 7.0)),
    };
    let params = UniformParams {
        dt: 0.016,
        time: 1.5,
        seed: 0x123_4567,
        capacity: 1000,
        size_curve: Curve::constant(1.0),
        alpha_curve: Curve::fade_in_out(),
        collision_radius_scale: 0.5,
        collider_count: 3,
        respawn: true,
        sway: 2.0,
    };
    let bytes = pack_uniforms(&emitter, &forces, &params);
    assert_eq!(bytes.len(), UNIFORM_BYTES);
    assert_eq!(decode_f32(&bytes, 0), 1.0); // emitter pos x
    assert_eq!(decode_f32(&bytes, 3), 10.0); // rate
    assert_eq!(decode_f32(&bytes, 7), 3.0); // speed
    assert_eq!(decode_f32(&bytes, 11), 0.1); // drag
    assert_eq!(decode_f32(&bytes, 15), 2.0); // curl strength
    assert_eq!(decode_f32(&bytes, 19), 7.0); // attractor strength
    assert_eq!(decode_f32(&bytes, 23), 0.3); // spread
    assert_eq!(decode_f32(&bytes, 24), 0.016); // dt
    assert_eq!(decode_f32(&bytes, 26), (0x23_4567) as f32); // seed low 24 bits
    assert_eq!(decode_f32(&bytes, 27), 1000.0); // capacity
    assert_eq!(decode_f32(&bytes, 28), 0.5); // curl scale
    assert_eq!(decode_f32(&bytes, 29), 1.0); // attractor on
    assert_eq!(decode_f32(&bytes, 30), (0x4567) as f32); // seed lo16
    assert_eq!(decode_f32(&bytes, 31), (0x123) as f32); // seed hi16
    // Curves: size constant 1 (t then v), alpha fade keys.
    assert_eq!(decode_f32(&bytes, 32), 0.0);
    assert_eq!(decode_f32(&bytes, 36), 1.0);
    assert_eq!(decode_f32(&bytes, 41), 0.2); // alpha t1
    assert_eq!(decode_f32(&bytes, 45), 1.0); // alpha v1
    // Misc: radius scale, collider count, respawn, sway.
    assert_eq!(decode_f32(&bytes, 48), 0.5);
    assert_eq!(decode_f32(&bytes, 49), 3.0);
    assert_eq!(decode_f32(&bytes, 50), 1.0);
    assert_eq!(decode_f32(&bytes, 51), 2.0);

    let no_attractor = Forces { attractor: None, ..forces };
    let bytes = pack_uniforms(&emitter, &no_attractor, &params);
    assert_eq!(decode_f32(&bytes, 16), 0.0);
    assert_eq!(decode_f32(&bytes, 29), 0.0, "attractor flag off");
}

#[test]
fn collision_sim_is_deterministic_and_grounded() {
    let run = || {
        let forces = Forces { curl_strength: 3.0, ..Forces::default() };
        let mut ps = ParticleSystem::new(500, Emitter::default(), forces, 99);
        ps.colliders.push(Collider::ground(0.0, 0.4, 0.3));
        ps.colliders.push(Collider::sphere(
            [0.5, 0.5, 0.0],
            0.4,
            CollisionResponse::Bounce { restitution: 0.6, friction: 0.2, rest_speed: 0.5 },
        ));
        for _ in 0..120 {
            ps.update(1.0 / 60.0);
        }
        ps
    };
    let a = run();
    let b = run();
    assert!(a.alive() > 0);
    let bits = |ps: &ParticleSystem| {
        ps.pos.iter().flat_map(|p| p.iter().map(|v| v.to_bits())).collect::<Vec<_>>()
    };
    assert_eq!(bits(&a), bits(&b));
    // Nobody ends a step below the ground contact surface.
    assert!(
        a.pos.iter().all(|p| p[1] >= 0.09),
        "min y {:?}",
        a.pos.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min)
    );
}
