//! Small measured bench (no criterion dependency).
//! Run: cargo run --release --example bench
//!      cargo run --release --features mimalloc --example bench
//! The last line (global-allocator churn) is the one that changes
//! between the two runs; everything else is allocator-independent.

use std::hint::black_box;
use std::time::Instant;
use tork_alloc::{Arena, FixedPool, FrameScratch, GenerationalAllocator};

// With the feature on, this bench binary opts in exactly like a game
// would; with it off, the system allocator serves everything.
#[cfg(feature = "mimalloc")]
tork_alloc::tork_global_allocator!();

fn report(name: &str, ops: u64, start: Instant) {
    let elapsed = start.elapsed();
    println!(
        "{name:<42} {ops:>9} ops  {:>8.2} ms  {:>6.2} ns/op",
        elapsed.as_secs_f64() * 1000.0,
        elapsed.as_nanos() as f64 / ops as f64
    );
}

fn main() {
    // Arena: 1M u64 allocations, reset every 10k.
    {
        let mut arena = Arena::with_capacity(80 * 1024);
        let start = Instant::now();
        let mut sum = 0u64;
        for round in 0..100u64 {
            for i in 0..10_000u64 {
                sum += *arena.alloc(i + round);
            }
            arena.reset();
        }
        black_box(sum);
        report("arena alloc u64 (reset/10k)", 1_000_000, start);
    }

    // Baseline: Box alloc/free pairs.
    {
        let start = Instant::now();
        let mut sum = 0u64;
        for i in 0..1_000_000u64 {
            sum += *black_box(Box::new(i));
        }
        black_box(sum);
        report("box alloc/free u64 (baseline)", 1_000_000, start);
    }

    // Pool: alloc/free pairs on a fixed pool.
    {
        let mut pool: FixedPool<u64> = FixedPool::new(1024);
        let start = Instant::now();
        let mut sum = 0u64;
        for i in 0..1_000_000u64 {
            let id = black_box(pool.alloc(black_box(i)).unwrap());
            sum += black_box(pool.free(id).unwrap());
        }
        black_box(sum);
        report("pool alloc/free pair", 1_000_000, start);
    }

    // Generational handles: insert/remove pairs (slot reuse).
    {
        let mut handles = GenerationalAllocator::with_capacity(1024);
        let start = Instant::now();
        let mut sum = 0u64;
        for i in 0..1_000_000u64 {
            let h = black_box(handles.insert(black_box(i)));
            sum += black_box(handles.remove(h).unwrap());
        }
        black_box(sum);
        report("handle insert/remove pair", 1_000_000, start);
    }

    // Scratch: 1000 frames x 4096 u64 (32 KiB/frame), double-buffered.
    {
        let mut scratch = FrameScratch::new(2, 64 * 1024);
        for _ in 0..4 {
            scratch.begin_frame().alloc_filled(4096, 1u64);
        }
        let reserved_before = scratch.total_reserved_bytes();
        let start = Instant::now();
        let mut sum = 0u64;
        for frame in 0..1000u64 {
            let buf = scratch.begin_frame().alloc_filled(4096, frame);
            sum += buf[4095];
        }
        black_box(sum);
        report("scratch frame 32KiB filled", 1000, start);
        println!(
            "  scratch reserved before/after: {reserved_before} / {} bytes (flat = zero heap alloc per frame)",
            scratch.total_reserved_bytes()
        );
    }

    // Global allocator churn: 200k x 64-byte Vec alloc/free. This is
    // the line mimalloc (feature on) vs system allocator (off) moves.
    {
        let start = Instant::now();
        let mut sum = 0u64;
        for i in 0..200_000u64 {
            let mut v = vec![0u8; 64];
            v[0] = i as u8;
            sum += black_box(v)[0] as u64;
        }
        black_box(sum);
        #[cfg(feature = "mimalloc")]
        let label = "global churn 64B vec (mimalloc installed)";
        #[cfg(not(feature = "mimalloc"))]
        let label = "global churn 64B vec (system allocator)";
        report(label, 200_000, start);
    }
}
