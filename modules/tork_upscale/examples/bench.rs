//! Bench: per-frame CPU cost of the upscale pass logic.
//! Run: cargo run --release --example bench

use std::hint::black_box;
use std::time::Instant;
use tork_upscale::temporal::{FrameInput, Rgb, TemporalAccumulator};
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

    // Temporal accumulation CPU reference, Quality 1080p
    // (1280x720 -> 1920x1080). This is the shader's math on CPU:
    // a correctness reference and fallback cost, not the GPU
    // dispatch cost.
    let input = (1280, 720);
    let output = (1920, 1080);
    let color: Vec<Rgb> = (0..input.1)
        .flat_map(|y| {
            (0..input.0).map(move |x| {
                let v = ((x * 7 + y * 13) % 251) as f32 / 251.0;
                [v, v * 0.8, v * 0.6]
            })
        })
        .collect();
    let depth = vec![0.5f32; (input.0 * input.1) as usize];
    let mv = vec![(-0.5f32, 0.25f32); (input.0 * input.1) as usize];
    let reactive = vec![0.1f32; (input.0 * input.1) as usize];
    let mut desc = CompositorPassDescriptor::for_quality(QualityMode::Quality, output);
    desc.input_size = input;
    let mut acc = TemporalAccumulator::from_descriptor(&desc).unwrap();
    let mut jitter = JitterSequence::new(QualityMode::Quality.upscale_factor());
    let frames = 30u64;
    // Warm history so the measured frames take the full
    // reprojection/clamp path.
    for _ in 0..3 {
        desc.jitter_offset = jitter.next_offset();
        let mut frame = FrameInput::new(&color, &depth, &mv);
        frame.reactive_mask = Some(&reactive);
        acc.process(&desc, &frame).unwrap();
    }
    let t = Instant::now();
    for _ in 0..frames {
        desc.jitter_offset = jitter.next_offset();
        let mut frame = FrameInput::new(&color, &depth, &mv);
        frame.reactive_mask = Some(&reactive);
        black_box(acc.process(&desc, &frame).unwrap());
    }
    let secs = t.elapsed().as_secs_f64();
    println!(
        "temporal accumulate 1280x720->1920x1080: {:.2} ms/frame ({:.1} Mpx/s output, {frames} frames)",
        secs * 1000.0 / frames as f64,
        (output.0 as f64 * output.1 as f64 * frames as f64) / secs / 1.0e6
    );
}
