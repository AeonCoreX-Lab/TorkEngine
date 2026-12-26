//! Own seeded value noise + fBm (smoothstep-interpolated lattice
//! hash). Output roughly in [-1, 1] for fBm, [0, 1) for raw noise.

use crate::rng::hash2;

fn smooth(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

/// Value noise at (x, y), in [0, 1). Lattice spacing 1.
pub fn value_noise(x: f32, y: f32, seed: u64) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let (u, v) = (smooth(xf), smooth(yf));
    let a = hash2(xi, yi, seed);
    let b = hash2(xi + 1, yi, seed);
    let c = hash2(xi, yi + 1, seed);
    let d = hash2(xi + 1, yi + 1, seed);
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

/// Fractal Brownian motion: `octaves` layers, frequency doubling,
/// amplitude halving. Returns approximately [-1, 1].
pub fn fbm(x: f32, y: f32, seed: u64, octaves: u32) -> f32 {
    let octaves = octaves.max(1);
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut freq = 1.0f32;
    let mut norm = 0.0f32;
    for octave in 0..octaves {
        let n = value_noise(x * freq, y * freq, seed.wrapping_add(octave as u64 * 0x2545));
        sum += amp * (n * 2.0 - 1.0);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}
