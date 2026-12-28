//! Measured scalar-vs-wide benchmark. Run:
//!   cargo run --release --example bench
//!   RUSTFLAGS="-C target-cpu=native" cargo run --release --example bench
use std::hint::black_box;
use std::time::Instant;
use tork_simd::*;

fn timeit(label: &str, n: usize, iters: usize, mut f: impl FnMut()) {
    f();
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    let ns = start.elapsed().as_nanos() as f64 / (iters * n) as f64;
    println!("{label}: {ns:.3} ns/entity");
}

fn main() {
    let n = 1_000_000usize;
    let iters = 50usize;
    let points: Vec<[f32; 3]> = (0..n)
        .map(|i| [i as f32 * 0.001, (i % 97) as f32, -(i as f32) * 0.0005])
        .collect();
    let vel = Soa3::from_points(&points);
    println!("arch={} entities={n} iters={iters}", std::env::consts::ARCH);
    #[cfg(target_arch = "x86_64")]
    println!(
        "cpu avx2={} avx512f={} (wide uses build-time features only)",
        std::is_x86_feature_detected!("avx2"),
        std::is_x86_feature_detected!("avx512f")
    );
    let mut pos = Soa3::from_points(&points);
    timeit("integrate scalar", n, iters, || {
        integrate_scalar(black_box(&mut pos), black_box(&vel), 0.016);
    });
    timeit("integrate wide f32x8", n, iters, || {
        integrate(black_box(&mut pos), black_box(&vel), 0.016);
    });
    let mut out = vec![0.0f32; n];
    timeit("distance2 scalar", n, iters, || {
        distance2_scalar(black_box(&vel), [1.0, 2.0, 3.0], black_box(&mut out));
    });
    timeit("distance2 wide f32x8", n, iters, || {
        distance2_batch(black_box(&vel), [1.0, 2.0, 3.0], black_box(&mut out));
    });
    println!("checksum={}", black_box(pos.x.iter().sum::<f32>() + out.iter().sum::<f32>()));
}
