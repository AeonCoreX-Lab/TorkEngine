//! Bench: pack + submit 100k transforms through the bridge.
//!
//! Measures the per-frame path a backend actually pays: queue one
//! transform batch of 100,000 entities into preallocated arenas and
//! submit it (consumer walks the packed floats, like a C backend
//! would). Also reports the naive per-entity alternative for scale:
//! 100k individual one-entity batches through the same buffer.
//!
//! Run: cargo run --release --example bench

use std::time::Instant;
use tork_bridge::{Bridge, BufferCapacities, Handle, Transform};

const N: usize = 100_000;
const FRAMES: usize = 60;

fn main() {
    let caps = BufferCapacities {
        commands: 8,
        transforms: N,
        spawns: 0,
        despawns: 0,
        audio_events: 0,
        uploads: 0,
        upload_bytes: 0,
    };
    let mut bridge = Bridge::with_capacity(caps, N);
    let handles: Vec<Handle> = (0..N).map(|_| bridge.alloc_handle()).collect();
    let transforms: Vec<Transform> = (0..N)
        .map(|i| {
            Transform::new(
                [i as f32 * 0.01, (i % 97) as f32, 1.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            )
        })
        .collect();

    // Warm-up frame reaches the working set; capacities after this
    // must stay flat (zero per-frame allocation).
    bridge.buffer_mut().try_push_transform_batch(&handles, &transforms).unwrap();
    bridge.submit(|_| {});
    let caps_before = bridge.buffer().capacities();

    let start = Instant::now();
    let mut checksum = 0.0f32;
    for _ in 0..FRAMES {
        bridge.buffer_mut().try_push_transform_batch(&handles, &transforms).unwrap();
        bridge.submit(|view| {
            // Consumer side: walk the contiguous packed array.
            let floats = view.buffer().transform_floats();
            checksum += floats.iter().step_by(Transform::FLOATS).sum::<f32>();
        });
    }
    let batched_ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    assert_eq!(bridge.buffer().capacities(), caps_before, "arena grew during bench");
    assert!(checksum.is_finite() && checksum > 0.0);

    // Contrast: the same 100k entities as 100k one-entity batches
    // (what per-entity FFI calls would queue). Header/arena traffic
    // only; a real per-call crossing would cost more.
    let caps = BufferCapacities { commands: N, transforms: N, spawns: 0, despawns: 0, audio_events: 0, uploads: 0, upload_bytes: 0 };
    let mut naive = Bridge::with_capacity(caps, N);
    let start = Instant::now();
    for _ in 0..10 {
        for i in 0..N {
            naive
                .buffer_mut()
                .try_push_transform_batch(&handles[i..i + 1], &transforms[i..i + 1])
                .unwrap();
        }
        naive.submit(|_| {});
    }
    let naive_ms = start.elapsed().as_secs_f64() * 1000.0 / 10.0;

    println!(
        "BENCH transforms={N} frames={FRAMES} batched_ms_per_frame={batched_ms:.3} \
         batched_ns_per_transform={:.1} naive_per_entity_ms_per_frame={naive_ms:.3} speedup={:.1}x",
        batched_ms * 1.0e6 / N as f64,
        naive_ms / batched_ms,
    );
    println!("BENCH_OK");
}
