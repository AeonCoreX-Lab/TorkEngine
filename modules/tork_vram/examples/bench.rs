//! Bench: BufferedVRAM mirror at 100k instances.
//!
//! Measures the CPU path a frame pays: ECS sync (encode + byte
//! compare), upload planning, and queueing the plan into the
//! bridge — for a mostly-static scene (1% moving) versus the
//! full-upload baseline. Upload *bytes* are exact counts from
//! the plan, not estimates; GPU-side `buffer_update` cost is not
//! measured here (no GPU in this crate).
//!
//! Run: cargo run --release --example bench

use std::time::Instant;
use tork_bridge::{Bridge, BufferCapacities};
use tork_ecs_core::World;
use tork_vram::{
    queue_plan_to_bridge, BufferLayout, BufferedMirror, Buffering, EcsMirror, MirrorConfig,
};

#[derive(Clone, Copy)]
struct Instance {
    matrix: [f32; 16],
}

const N: usize = 100_000;
const FRAMES: usize = 60;

fn main() {
    let mut world = World::new();
    let entities: Vec<_> = (0..N)
        .map(|i| {
            let mut matrix = [0.0f32; 16];
            matrix[0] = 1.0;
            matrix[5] = 1.0;
            matrix[10] = 1.0;
            matrix[15] = 1.0;
            matrix[12] = i as f32;
            world.spawn(Instance { matrix })
        })
        .collect();

    let mirror = BufferedMirror::new(MirrorConfig::new(
        BufferLayout::new(64, 16, N),
        Buffering::Double,
        1,
    ))
    .unwrap();
    let mut em = EcsMirror::new(mirror, |inst: &Instance, dst: &mut [u8]| {
        for (i, v) in inst.matrix.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    });
    let caps = BufferCapacities {
        commands: 8,
        transforms: 0,
        spawns: 0,
        despawns: 0,
        audio_events: 0,
        uploads: 8192,
        upload_bytes: 8 << 20,
    };
    let mut bridge = Bridge::with_capacity(caps, 16);

    // Warm-up: initial full upload for both slots.
    em.sync(&mut world).unwrap();
    for _ in 0..2 {
        let plan = em.mirror_mut().plan_upload(None).unwrap();
        queue_plan_to_bridge(em.mirror(), &plan, bridge.buffer_mut(), true).unwrap();
        bridge.submit(|_| {});
        em.mirror_mut().commit_plan(&plan).unwrap();
        em.mirror_mut().complete_fence(plan.fence);
    }
    let full_bytes = N * 64;
    println!("instances={N} stride=64 full_upload_bytes={full_bytes}");

    // 1% of instances move each frame (spread across the buffer).
    let mut uploaded = 0usize;
    let mut copies = 0usize;
    let (mut mutate_ms, mut sync_ms, mut plan_ms) = (0.0f64, 0.0f64, 0.0f64);
    for frame in 0..FRAMES {
        let t = Instant::now();
        for k in 0..N / 100 {
            let e = entities[(k * 100 + frame) % N];
            world.get_mut::<Instance>(e).unwrap().matrix[12] += 0.01;
        }
        mutate_ms += t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        em.sync(&mut world).unwrap();
        sync_ms += t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let plan = em.mirror_mut().plan_upload(None).unwrap();
        uploaded += plan.upload_bytes;
        copies += plan.copies.len();
        queue_plan_to_bridge(em.mirror(), &plan, bridge.buffer_mut(), true).unwrap();
        bridge.submit(|_| {});
        em.mirror_mut().commit_plan(&plan).unwrap();
        em.mirror_mut().complete_fence(plan.fence);
        plan_ms += t.elapsed().as_secs_f64() * 1000.0;
    }
    let ms = (mutate_ms + sync_ms + plan_ms) / FRAMES as f64;
    println!(
        "split: mutate {:.3} + sync {:.3} + plan/queue {:.3} ms/frame",
        mutate_ms / FRAMES as f64,
        sync_ms / FRAMES as f64,
        plan_ms / FRAMES as f64
    );
    println!(
        "1% moving: {:.3} ms/frame CPU (mutate+sync+plan+queue), \
         upload {} bytes/frame in {} copies/frame ({:.1}x less than full)",
        ms,
        uploaded / FRAMES,
        copies / FRAMES,
        full_bytes as f64 / (uploaded / FRAMES) as f64
    );

    // Note the upload is ~2% of full, not 1%: with double
    // buffering each slot lags two frames, so it uploads both
    // frames' changes when its turn comes. That is the correct
    // per-slot dirty accounting, not double-counting.
    //
    // Static scene: drain both slots' lag first, then sync finds
    // no changes and plans are empty.
    for _ in 0..2 {
        em.sync(&mut world).unwrap();
        let plan = em.mirror_mut().plan_upload(None).unwrap();
        em.mirror_mut().commit_plan(&plan).unwrap();
        em.mirror_mut().complete_fence(plan.fence);
    }
    let start = Instant::now();
    for _ in 0..FRAMES {
        em.sync(&mut world).unwrap();
        let plan = em.mirror_mut().plan_upload(None).unwrap();
        assert_eq!(plan.upload_bytes, 0);
        em.mirror_mut().commit_plan(&plan).unwrap();
        em.mirror_mut().complete_fence(plan.fence);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    println!("static: {ms:.3} ms/frame CPU (sync scan), upload 0 bytes/frame");
    println!("stats: {:?}", em.mirror().stats());
}
