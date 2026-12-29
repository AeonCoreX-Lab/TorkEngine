//! CPU <-> packed-pool parity: the packed step the GPU shader
//! mirrors must track `ParticleSystem::update` particle for
//! particle, and the lavapipe fixture values asserted in
//! `gpu/tork_gpu_selftest.gd` are locked here.

use tork_particle::*;

fn fixture_colliders() -> Vec<Collider> {
    vec![
        Collider::ground(0.0, 0.5, 0.25),
        Collider::sphere(
            [0.0, 2.0, 0.0],
            1.0,
            CollisionResponse::Bounce {
                restitution: 1.0,
                friction: 0.0,
                rest_speed: 0.0,
            },
        ),
        Collider::plane([1.0, 0.0, 0.0], [-2.0, 0.0, 0.0], CollisionResponse::Kill),
    ]
}

fn fixture_packed() -> PackedParticles {
    let mut packed = PackedParticles::new(4);
    // 0: ground bounce. 1: sphere bounce. 2: free flight.
    // 3: crosses the kill plane.
    packed.position_size = vec![
        [0.0, 0.11, 0.0, 0.2],
        [1.13, 2.0, 0.0, 0.2],
        [0.3, 2.7, 1.1, 0.2],
        [-1.85, 3.0, 0.0, 0.2],
    ];
    packed.velocity_age = vec![
        [2.0, -4.0, 0.0, 0.0],
        [-4.0, 0.0, 0.0, 0.0],
        [0.5, 0.0, -0.25, 0.0],
        [-10.0, 0.0, 0.0, 0.0],
    ];
    packed.meta = vec![
        [10.0, 0.0, 0.25, 0.0],
        [10.0, 0.0, 0.5, 0.0],
        [10.0, 0.0, 0.75, 0.0],
        [10.0, 0.0, 0.125, 0.0],
    ];
    packed
}

fn fixture_params(dt: f32, forces: Forces) -> StepParams {
    StepParams {
        emitter: Emitter {
            pos: [0.0, 0.5, 0.0],
            direction: [0.0, 1.0, 0.0],
            speed: 2.2,
            spread: 0.35,
            rate_per_second: 0.0,
            lifetime: 3.5,
            lifetime_jitter: 0.4,
            start_size: 0.2,
        },
        forces,
        size_curve: Curve::constant(1.0),
        alpha_curve: Curve::fade_in_out(),
        dt,
        time: 0.0,
        seed: 42,
        collision_radius_scale: 0.5,
        respawn: false,
        sway: 0.0,
    }
}

/// The exact dispatch sequence `gpu/tork_gpu_selftest.gd` runs
/// on lavapipe: A) force-free collision step, B) full-force
/// step, C) respawn of the killed slot. Expected values below
/// are asserted in GDScript against shader readback.
#[test]
fn lavapipe_fixture_values() {
    let colliders = fixture_colliders();
    let mut packed = fixture_packed();
    let no_forces = Forces {
        gravity: [0.0; 3],
        drag: 0.0,
        wind: [0.0; 3],
        curl_strength: 0.0,
        curl_scale: 0.5,
        attractor: None,
    };
    let stats = step_packed(
        &mut packed,
        &colliders,
        None,
        &fixture_params(0.01, no_forces),
    );
    assert_eq!(stats.alive, 3);
    assert_eq!(stats.killed, 1);
    assert_eq!(stats.collisions, 3);
    // Ground bounce: contact y=radius, vy mirrored at e=0.5,
    // vx Coulomb-reduced 2 -> 0.5 (same numbers as CPU test).
    assert!((packed.position_size[0][0] - 0.005).abs() < 1e-6);
    assert!((packed.position_size[0][1] - 0.1).abs() < 1e-6);
    assert!((packed.velocity_age[0][0] - 0.5).abs() < 1e-6);
    assert!((packed.velocity_age[0][1] - 2.0).abs() < 1e-6);
    // Sphere bounce: elastic, stopped at r + particle radius.
    assert!((packed.position_size[1][0] - 1.1).abs() < 1e-6);
    assert!((packed.velocity_age[1][0] - 4.0).abs() < 1e-6);
    // Free flight + lifetime curves.
    assert!((packed.position_size[2][0] - 0.305).abs() < 1e-6);
    assert!((packed.position_size[2][2] - 1.0975).abs() < 1e-6);
    assert!(
        (packed.meta[2][1] - 0.005).abs() < 1e-6,
        "alpha {}",
        packed.meta[2][1]
    );
    // Killed slot marked dead, age pinned at lifetime.
    assert!(!packed.is_alive(3));
    assert_eq!(packed.meta[3][1], 0.0);

    // B) Full forces on the free particle.
    let forces = Forces {
        gravity: [0.0, -9.8, 0.0],
        drag: 0.1,
        wind: [1.0, 0.0, 0.5],
        curl_strength: 3.0,
        curl_scale: 0.5,
        attractor: Some(([0.0, 4.0, 0.0], 2.0)),
    };
    step_packed(
        &mut packed,
        &colliders,
        None,
        &fixture_params(1.0 / 60.0, forces),
    );
    let p2 = packed.position_size[2];
    let v2 = packed.velocity_age[2];
    assert!((p2[0] - FIXTURE_B_POS[0]).abs() < 1e-6, "B pos {p2:?}");
    assert!((p2[1] - FIXTURE_B_POS[1]).abs() < 1e-6, "B pos {p2:?}");
    assert!((p2[2] - FIXTURE_B_POS[2]).abs() < 1e-6, "B pos {p2:?}");
    assert!((v2[0] - FIXTURE_B_VEL[0]).abs() < 1e-6, "B vel {v2:?}");
    assert!((v2[1] - FIXTURE_B_VEL[1]).abs() < 1e-6, "B vel {v2:?}");
    assert!((v2[2] - FIXTURE_B_VEL[2]).abs() < 1e-6, "B vel {v2:?}");

    // C) Respawn the killed slot (emitter start_size 0.1 here
    // is start_size 0.2 * size_curve(0)=1 in this fixture).
    let mut params = fixture_params(0.016, no_forces);
    params.respawn = true;
    params.time = 1.0;
    let stats = step_packed(&mut packed, &colliders, None, &params);
    assert_eq!(stats.respawned, 1);
    assert!(packed.is_alive(3));
    assert_eq!(packed.position_size[3][..3], [0.0, 0.5, 0.0]);
    let v3 = packed.velocity_age[3];
    assert!((v3[0] - FIXTURE_C_VEL[0]).abs() < 1e-6, "C vel {v3:?}");
    assert!((v3[1] - FIXTURE_C_VEL[1]).abs() < 1e-6, "C vel {v3:?}");
    assert!((v3[2] - FIXTURE_C_VEL[2]).abs() < 1e-6, "C vel {v3:?}");
    assert!((packed.meta[3][0] - FIXTURE_C_LIFETIME).abs() < 1e-6);
    assert!((packed.meta[3][2] - FIXTURE_C_SEED).abs() < 1e-6);
}

// Locked fixture values (also in gpu/tork_gpu_selftest.gd).
const FIXTURE_B_POS: [f32; 3] = [0.3136194, 2.6965263, 1.0936271];
const FIXTURE_B_VEL: [f32; 3] = [0.51716375, -0.20841946, -0.23237064];
const FIXTURE_C_VEL: [f32; 3] = [-0.31750578, 2.4215093, -0.651888];
const FIXTURE_C_LIFETIME: f32 = 4.5770626;
const FIXTURE_C_SEED: f32 = 0.814048;

#[test]
fn packed_step_tracks_cpu_system() {
    let emitter = Emitter {
        rate_per_second: 0.0,
        lifetime: 100.0,
        lifetime_jitter: 0.0,
        start_size: 0.2,
        ..Emitter::default()
    };
    let forces = Forces {
        gravity: [0.0, -9.8, 0.0],
        drag: 0.15,
        wind: [0.7, 0.0, -0.3],
        curl_strength: 2.5,
        curl_scale: 0.6,
        attractor: Some(([0.5, 3.0, 0.0], 1.5)),
    };
    let colliders = vec![
        Collider::ground(0.0, 0.45, 0.3),
        Collider::sphere(
            [0.5, 0.6, 0.0],
            0.5,
            CollisionResponse::Bounce {
                restitution: 0.6,
                friction: 0.2,
                rest_speed: 0.5,
            },
        ),
        Collider::plane([1.0, 0.0, 0.0], [-3.0, 0.0, 0.0], CollisionResponse::Kill),
        Collider::sphere_container(
            [0.0, 2.0, 0.0],
            6.0,
            CollisionResponse::Bounce {
                restitution: 0.5,
                friction: 0.1,
                rest_speed: 0.0,
            },
        ),
    ];
    let n = 64;
    let mut cpu = ParticleSystem::new(n, emitter, forces, 1234);
    cpu.size_curve = Curve {
        keys: [(0.0, 0.5), (0.4, 1.2), (0.8, 1.0), (1.0, 0.3)],
    };
    cpu.colliders = colliders.clone();
    cpu.burst(n);
    // Deterministic hand-placed state, tagged by seed.
    let mut packed = PackedParticles::new(n);
    for i in 0..n {
        let fi = i as f32;
        cpu.pos[i] = [
            (fi % 8.0 - 3.5) * 0.4,
            0.3 + (fi % 5.0) * 0.5,
            ((fi * 7.0) % 9.0 - 4.0) * 0.3,
        ];
        cpu.vel[i] = [
            (fi % 3.0 - 1.0) * 1.7,
            1.0 - (fi % 4.0) * 0.8,
            (fi % 5.0 - 2.0) * 0.6,
        ];
        cpu.age[i] = 0.0;
        cpu.lifetime[i] = if i % 7 == 0 { 0.9 } else { 100.0 };
        cpu.size[i] = 0.2;
        cpu.alpha[i] = 0.0;
        cpu.seed[i] = fi / n as f32;
        packed.position_size[i] = [cpu.pos[i][0], cpu.pos[i][1], cpu.pos[i][2], 0.2];
        packed.velocity_age[i] = [cpu.vel[i][0], cpu.vel[i][1], cpu.vel[i][2], 0.0];
        packed.meta[i] = [cpu.lifetime[i], 0.0, cpu.seed[i], 0.0];
    }
    let params = StepParams {
        emitter,
        forces,
        size_curve: cpu.size_curve,
        alpha_curve: cpu.alpha_curve,
        dt: 1.0 / 60.0,
        time: 0.0,
        seed: 1234,
        collision_radius_scale: 0.5,
        respawn: false,
        sway: 0.0,
    };
    for _ in 0..120 {
        cpu.update(1.0 / 60.0);
        step_packed(&mut packed, &colliders, None, &params);
    }
    assert_eq!(cpu.alive(), packed.alive_count(), "alive sets diverged");
    assert!(cpu.alive() > 20 && cpu.alive() < n, "some died/killed");
    // Match by seed tag (CPU swap-remove reorders).
    for i in 0..cpu.alive() {
        let slot = (cpu.seed[i] * n as f32).round() as usize;
        assert!(packed.is_alive(slot), "seed slot {slot} dead in packed");
        for k in 0..3 {
            assert!(
                (cpu.pos[i][k] - packed.position_size[slot][k]).abs() < 1e-5,
                "pos slot {slot} axis {k}: cpu {:?} packed {:?}",
                cpu.pos[i],
                packed.position_size[slot]
            );
            assert!(
                (cpu.vel[i][k] - packed.velocity_age[slot][k]).abs() < 1e-5,
                "vel slot {slot} axis {k}"
            );
        }
        assert!((cpu.size[i] - packed.position_size[slot][3]).abs() < 1e-6);
        assert!((cpu.alpha[i] - packed.meta[slot][1]).abs() < 1e-6);
    }
    // Nobody below the ground contact surface in either.
    assert!(packed
        .position_size
        .iter()
        .enumerate()
        .filter(|(i, _)| packed.is_alive(*i))
        .all(|(_, p)| p[1] >= 0.02));
}

#[test]
fn bend_sway_is_wind_like_acceleration() {
    let mut packed = PackedParticles::new(1);
    packed.position_size[0] = [0.5, 1.0, 0.5, 0.2];
    packed.velocity_age[0] = [0.0, 0.0, 0.0, 0.0];
    packed.meta[0] = [10.0, 0.0, 0.5, 0.0];
    let cells = vec![[0.5, -0.25, 0.0, 0.0]];
    let grid = BendGrid {
        cells: &cells,
        width: 1,
        height: 1,
        origin: [0.0, 0.0],
        cell_size: 1.0,
    };
    let mut params = fixture_params(
        0.1,
        Forces {
            gravity: [0.0; 3],
            drag: 0.0,
            wind: [0.0; 3],
            curl_strength: 0.0,
            curl_scale: 0.5,
            attractor: None,
        },
    );
    params.sway = 2.0;
    step_packed(&mut packed, &[], Some(grid), &params);
    // accel = sway * displacement = (1.0, 0, -0.5); dt 0.1.
    assert!((packed.velocity_age[0][0] - 0.1).abs() < 1e-6);
    assert!((packed.velocity_age[0][2] + 0.05).abs() < 1e-6);
    assert!((packed.position_size[0][0] - 0.51).abs() < 1e-6);
    // Outside the grid: no sway.
    packed.position_size[0] = [50.0, 1.0, 50.0, 0.2];
    packed.velocity_age[0] = [0.0; 4];
    step_packed(&mut packed, &[], Some(grid), &params);
    assert_eq!(packed.velocity_age[0][..3], [0.0; 3]);
}

#[test]
fn respawn_pool_semantics() {
    let mut packed = PackedParticles::new(32);
    let mut params = fixture_params(0.016, Forces::default());
    params.respawn = true;
    params.time = 2.0;
    let stats = step_packed(&mut packed, &[], None, &params);
    assert_eq!(stats.respawned, 32, "zero-filled pool respawns");
    assert_eq!(packed.alive_count(), 32);
    for i in 0..32 {
        assert_eq!(packed.position_size[i][..3], [0.0, 0.5, 0.0]);
        let life = packed.meta[i][0];
        assert!((2.1..=4.9).contains(&life), "lifetime jitter bounds {life}");
        assert!((0.0..1.0).contains(&packed.meta[i][2]));
        assert!(packed.velocity_age[i][1] > 0.0, "emitter points up");
    }
    // Deterministic: same seed/time, same respawn.
    let mut again = PackedParticles::new(32);
    step_packed(&mut again, &[], None, &params);
    assert_eq!(packed.velocity_age, again.velocity_age);
    assert_eq!(packed.meta, again.meta);
    // Respawn off: dead stays dead.
    let mut dead = PackedParticles::new(4);
    params.respawn = false;
    let stats = step_packed(&mut dead, &[], None, &params);
    assert_eq!(stats.alive, 0);
    assert_eq!(dead.alive_count(), 0);
}

#[test]
fn collider_packing_contract_and_errors() {
    let colliders = fixture_colliders();
    let mut out = vec![0u8; colliders.len() * 48];
    assert_eq!(pack_colliders(&colliders, &mut out).unwrap(), 3);
    let f = |idx: usize| f32::from_le_bytes(out[idx * 4..idx * 4 + 4].try_into().unwrap());
    // Ground plane: kind 0, bounce 0, e 0.5, mu 0.25; normal +Y.
    assert_eq!([f(0), f(1), f(2), f(3)], [0.0, 0.0, 0.5, 0.25]);
    assert_eq!([f(4), f(5), f(6), f(7)], [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(f(8), 0.5, "rest speed");
    // Sphere: kind 1, centre (0,2,0), radius 1.
    assert_eq!(f(12), 1.0);
    assert_eq!([f(16), f(17), f(18), f(19)], [0.0, 2.0, 0.0, 1.0]);
    // Kill plane: kind 0, response 2.
    assert_eq!([f(24), f(25)], [0.0, 2.0]);

    let many = vec![Collider::ground(0.0, 0.5, 0.0); MAX_GPU_COLLIDERS + 1];
    let mut big = vec![0u8; many.len() * 48];
    assert_eq!(
        pack_colliders(&many, &mut big),
        Err(PackError::TooManyColliders)
    );
    let mut small = [0u8; 16];
    assert_eq!(
        pack_colliders(&colliders, &mut small),
        Err(PackError::OutputTooSmall)
    );
    let bad = vec![Collider::sphere(
        [f32::NAN, 0.0, 0.0],
        1.0,
        CollisionResponse::Stick,
    )];
    let mut buf = vec![0u8; 48];
    assert_eq!(pack_colliders(&bad, &mut buf), Err(PackError::NonFinite));

    // Push constants: grid, origin, cell, count.
    let push = pack_push_constants([128, 64], [-64.0, -32.0], 1.0, 3);
    let pf = |idx: usize| f32::from_le_bytes(push[idx * 4..idx * 4 + 4].try_into().unwrap());
    assert_eq!(
        [pf(0), pf(1), pf(2), pf(3), pf(4), pf(5)],
        [128.0, 64.0, -64.0, -32.0, 1.0, 3.0]
    );
}

#[test]
fn noise_hash_is_the_canonical_32bit_field() {
    // Locked values: the GLSL hash must reproduce these.
    assert!((value_noise([0.3, 0.7, 1.1], 42) - NOISE_LOCK).abs() < 1e-7);
    let c = curl_flow([0.3, 0.7, 1.1], 0.5, 42);
    for k in 0..3 {
        assert!((c[k] - CURL_LOCK[k]).abs() < 1e-6, "curl {c:?}");
    }
    // Seed folding: high half participates.
    assert_ne!(
        value_noise([0.3, 0.7, 1.1], 42),
        value_noise([0.3, 0.7, 1.1], 42 | (1u64 << 40))
    );
}

const NOISE_LOCK: f32 = -0.21236575;
const CURL_LOCK: [f32; 3] = [0.2632873, 0.54304373, 0.1424899];
