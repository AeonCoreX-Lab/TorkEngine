//! Bench: per-frame CPU cost of the upscale pass logic.
//! Run: cargo run --release --example bench

use std::hint::black_box;
use std::time::Instant;
use tork_upscale::{
    CompositorPassDescriptor, DrsConfig, DynamicResolution, JitterSequence, QualityMode,
};

fn bench(name: &str, iters: u64, mut f: impl FnMut()) {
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

    bench("empty", iters, || {
        black_box(());
    });

    // DRS update under sustained overload (adjustments + cooldowns
    // included, the realistic worst case).
    let mut drs = DynamicResolution::new(DrsConfig::default(), 2.0 / 3.0).unwrap();
    let mut frame = 0u64;
    bench("drs update (overload)", iters, || {
        frame += 1;
        // Vary the sample so the EMA path is not constant-folded.
        let ms = 24.0 + (frame % 7) as f32 * 0.1;
        black_box(drs.update(black_box(ms)));
    });
    println!(
        "  final scale {:.3}, {} adjustments",
        drs.scale(),
        drs.adjustments()
    );

    let mut jitter = JitterSequence::new(QualityMode::Quality.upscale_factor());
    bench("jitter next_offset", iters, || {
        black_box(jitter.next_offset());
    });

    bench("descriptor build + validate + push constants", iters, || {
        let mut pass =
            CompositorPassDescriptor::for_quality(QualityMode::Quality, black_box((1920, 1080)));
        pass.jitter_offset = (0.25, -0.25);
        pass.validate().unwrap();
        black_box(pass.push_constants());
    });

    bench("quality render_size (all modes)", iters, || {
        for mode in QualityMode::ALL {
            black_box(mode.render_size(black_box((3840, 2160))));
        }
    });
}
