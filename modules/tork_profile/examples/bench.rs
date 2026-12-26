//! Bench: per-zone / per-counter overhead in nanoseconds.
//! Run: cargo run --release --example bench

use std::hint::black_box;
use std::time::Instant;
use tork_profile::Profiler;

fn bench(name: &str, iters: u64, mut f: impl FnMut()) {
    // Warm up (first-touch allocations, branch predictors).
    for _ in 0..10_000 {
        f();
    }
    let t = Instant::now();
    for _ in 0..iters {
        f();
    }
    let ns = t.elapsed().as_nanos() as f64 / iters as f64;
    println!("{name}: {ns:.1} ns/op ({iters} iters)");
}

fn main() {
    let iters = 2_000_000;

    // Baseline: empty loop body cost.
    bench("empty", iters, || {
        black_box(());
    });

    // Enabled zone, ring buffer large enough to never wrap during
    // the run is unrealistic; use a small buffer so wrap-around
    // (the steady state of a long capture) is what is measured.
    let p = Profiler::new(65_536);
    bench("zone enabled (ring wrap)", iters, || {
        let _zone = p.zone("bench_zone");
        black_box(());
    });
    println!(
        "  stored {} events, dropped {} (bounded by design)",
        p.event_count(),
        p.dropped_events()
    );

    // Disabled zone: the "profiler compiled in but off" cost.
    p.set_enabled(false);
    bench("zone disabled", iters, || {
        let _zone = p.zone("bench_zone");
        black_box(());
    });
    p.set_enabled(true);

    bench("counter", iters, || {
        p.counter("bench_counter", black_box(42.0));
    });

    bench("frame_mark", iters, || {
        black_box(p.frame_mark());
    });

    // Nested zones (depth tracking included).
    bench("zone nested x4", iters, || {
        let _a = p.zone("a");
        let _b = p.zone("b");
        let _c = p.zone("c");
        let _d = p.zone("d");
        black_box(());
    });

    // Export cost for a full buffer.
    let events = p.event_count();
    let t = Instant::now();
    let json = p.export_chrome_trace();
    println!(
        "export: {events} events -> {} bytes JSON in {:.2} ms",
        json.len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
}
