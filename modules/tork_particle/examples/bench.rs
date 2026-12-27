//! CPU cost check: update with collision, depth sort, and GPU
//! buffer packing at 100k particles.
//! Run: `cargo run --release --example bench`

use std::time::Instant;
use tork_particle::{
    pack_all, Collider, CollisionResponse, ComputeDescriptor, Emitter, Forces,
    ParticleSystem,
};

fn main() {
    let capacity = 100_000;
    let emitter = Emitter {
        rate_per_second: 0.0,
        lifetime: 100.0,
        lifetime_jitter: 0.0,
        spread: 1.0,
        speed: 5.0,
        ..Emitter::default()
    };
    let forces = Forces::default(); // gravity + drag
    let mut ps = ParticleSystem::new(capacity, emitter, forces, 42);
    ps.burst(capacity);
    ps.colliders.push(Collider::ground(0.0, 0.4, 0.3));
    ps.colliders.push(Collider::sphere(
        [0.0, 1.0, 0.0],
        1.0,
        CollisionResponse::Bounce {
            restitution: 0.6,
            friction: 0.2,
            rest_speed: 0.5,
        },
    ));

    // Warm up outside timing.
    ps.update(1.0 / 60.0);

    let frames = 60;
    let t = Instant::now();
    for _ in 0..frames {
        ps.update(1.0 / 60.0);
    }
    let update_ms = t.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!(
        "update {} particles (gravity+drag+2 colliders): {:.2} ms/frame, alive {}",
        capacity,
        update_ms,
        ps.alive()
    );

    let mut order = Vec::new();
    let t = Instant::now();
    for _ in 0..frames {
        ps.sorted_indices([0.0, 2.0, 10.0], &mut order);
    }
    let sort_ms = t.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!(
        "depth sort {} particles: {:.2} ms/sort (farthest index {})",
        ps.alive(),
        sort_ms,
        order.first().copied().unwrap_or(0)
    );

    let desc = ComputeDescriptor::for_system(capacity, &emitter, &forces);
    let mut staging = vec![0u8; desc.total_buffer_bytes()];
    let t = Instant::now();
    let mut written = 0;
    for _ in 0..frames {
        written = pack_all(&desc, &ps, Some(&order), &mut staging);
    }
    let pack_ms = t.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!(
        "pack_all {} particles into {} staging bytes (sorted order): {:.2} ms/pack",
        written,
        staging.len(),
        pack_ms
    );
}
