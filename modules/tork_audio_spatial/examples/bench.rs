//! cargo run --release --example bench
use std::time::Instant;
use tork_audio_spatial::math::Vec3;
use tork_audio_spatial::{spatialize_batch, Listener, Mixer, Source, SourceInput, SpatialGain};

fn main() {
    let listener = Listener::default();
    let sources: Vec<Source> = (0..1024)
        .map(|i| Source {
            position: Vec3::new((i % 32) as f32 - 16.0, 0.0, -((i / 32) as f32) - 1.0),
            occlusion: (i % 5) as f32 * 0.2,
            ..Source::default()
        })
        .collect();
    let mut gains = vec![SpatialGain::default(); sources.len()];
    let t = Instant::now();
    let mut acc = 0.0f32;
    for _ in 0..2000 {
        spatialize_batch(&sources, &listener, &mut gains);
        acc += gains[7].left;
    }
    let dt = t.elapsed();
    println!(
        "spatialize_batch: 1024 sources x2000 in {:?} ({:.2} us/batch, acc={acc:.3})",
        dt,
        dt.as_secs_f64() * 1e6 / 2000.0
    );

    let mono: Vec<f32> = (0..480).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    let inputs: Vec<SourceInput> = sources[..64]
        .iter()
        .map(|s| SourceInput { source: *s, mono: &mono })
        .collect();
    let mut mixer = Mixer::new(48_000.0);
    let mut out = vec![0.0f32; 960];
    mixer.mix(&inputs, &listener, &mut out);
    let t = Instant::now();
    for _ in 0..2000 {
        out.iter_mut().for_each(|v| *v = 0.0);
        mixer.mix(&inputs, &listener, &mut out);
    }
    let dt = t.elapsed();
    println!(
        "mix: 64 sources x 480 frames (10 ms @48k) x2000 in {:?} ({:.2} us/block, peak={:.3})",
        dt,
        dt.as_secs_f64() * 1e6 / 2000.0,
        out.iter().fold(0.0f32, |a, v| a.max(v.abs()))
    );
}
