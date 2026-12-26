//! tork_ocean — FFT ocean, Tessendorf waves, own implementation.
//!
//! Phillips spectrum initial amplitudes, time-evolved dispersion
//! `omega(k) = sqrt(g|k|)`, inverse FFT to height + choppy
//! displacement + normals. Algorithm from Tessendorf's "Simulating
//! Ocean Water" (SIGGRAPH course notes, 2001); no third-party ocean
//! code is used.
//!
//! Two execution paths share one parameter contract
//! ([`contract::OceanParams`]):
//!
//! - [`Ocean`] — the CPU reference. Any power-of-two grid; the
//!   ground truth the GPU path is checked against.
//! - [`gpu`] — GLSL compute shaders for Godot's RenderingDevice
//!   (evolve -> IFFT rows/columns x3 fields -> assemble), grid
//!   16..=256. Source-complete and contract-tested; not yet
//!   GPU-dispatched in this environment (see [`gpu`] docs).

pub mod contract;
pub mod gpu;

pub use contract::{DispatchPlan, OceanParams, ParamError, SpectrumSample};

use contract::evolve_spectrum;
use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
struct Cpx {
    re: f32,
    im: f32,
}
impl Cpx {
    fn add(self, o: Cpx) -> Cpx {
        Cpx { re: self.re + o.re, im: self.im + o.im }
    }
    fn sub(self, o: Cpx) -> Cpx {
        Cpx { re: self.re - o.re, im: self.im - o.im }
    }
    fn mul(self, o: Cpx) -> Cpx {
        Cpx {
            re: self.re * o.re - self.im * o.im,
            im: self.re * o.im + self.im * o.re,
        }
    }
    fn scale(self, s: f32) -> Cpx {
        Cpx { re: self.re * s, im: self.im * s }
    }
    fn exp_i(theta: f32) -> Cpx {
        Cpx { re: theta.cos(), im: theta.sin() }
    }
}

/// In-place iterative radix-2 FFT (inverse when `inverse`, with the
/// 1/N scale the GPU IFFT stage also applies per axis).
fn fft(values: &mut [Cpx], inverse: bool) {
    let n = values.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = 2.0 * PI / len as f32 * if inverse { 1.0 } else { -1.0 };
        let wlen = Cpx::exp_i(angle);
        for chunk in values.chunks_mut(len) {
            let mut w = Cpx { re: 1.0, im: 0.0 };
            for k in 0..len / 2 {
                let u = chunk[k];
                let v = chunk[k + len / 2].mul(w);
                chunk[k] = u.add(v);
                chunk[k + len / 2] = u.sub(v);
                w = w.mul(wlen);
            }
        }
        len <<= 1;
    }
    if inverse {
        let s = 1.0 / n as f32;
        for v in values.iter_mut() {
            *v = v.scale(s);
        }
    }
}

fn ifft2(grid: &mut [Cpx], n: usize) {
    for row in grid.chunks_mut(n) {
        fft(row, true);
    }
    let mut column = vec![Cpx::default(); n];
    for x in 0..n {
        for y in 0..n {
            column[y] = grid[y * n + x];
        }
        fft(&mut column, true);
        for y in 0..n {
            grid[y * n + x] = column[y];
        }
    }
}

fn gaussian(rng: &mut u64) -> f32 {
    // Box-Muller with splitmix64.
    let mut next = || {
        *rng = rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    let u1 = next().max(1e-6);
    let u2 = next();
    (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
}

/// One ocean tile: parameters plus the initial spectrum `h0`
/// derived from them. The same `h0` feeds the CPU reference and is
/// uploaded once for the GPU path, so both render the same sea.
pub struct Ocean {
    params: OceanParams,
    h0: Vec<SpectrumSample>,
}

pub struct OceanFrame {
    pub heights: Vec<f32>,
    pub displacement_x: Vec<f32>,
    pub displacement_z: Vec<f32>,
    pub normals: Vec<[f32; 3]>,
}

impl Ocean {
    /// Convenience constructor (amplitude 1, wind +X, choppiness 1).
    /// Panics on invalid parameters; use [`Ocean::from_params`] for
    /// the checked path.
    pub fn new(size: usize, patch: f32, wind_speed: f32, seed: u64) -> Self {
        Self::from_params(OceanParams {
            size,
            patch,
            wind_speed,
            seed,
            ..OceanParams::default()
        })
        .expect("invalid ocean parameters")
    }

    pub fn from_params(params: OceanParams) -> Result<Self, ParamError> {
        params.validate()?;
        let mut rng = params.seed;
        let n = params.size;
        let mut h0 = vec![[0.0f32; 2]; n * n];
        for y in 0..n {
            for x in 0..n {
                let (kx, ky) = params.wave_vector(x, y);
                let p = params.phillips(kx, ky).sqrt() / std::f32::consts::SQRT_2;
                h0[y * n + x] = [gaussian(&mut rng) * p, gaussian(&mut rng) * p];
            }
        }
        Ok(Ocean { params, h0 })
    }

    pub fn params(&self) -> &OceanParams {
        &self.params
    }

    /// The initial spectrum `h0(k)`, row-major `size*size` complex
    /// samples — exactly the buffer uploaded to the GPU evolve
    /// stage's binding 0.
    pub fn initial_spectrum(&self) -> &[SpectrumSample] {
        &self.h0
    }

    /// Evaluate the ocean surface at time `t` (seconds), CPU
    /// reference path.
    pub fn evaluate(&self, t: f32) -> OceanFrame {
        let n = self.params.size;
        let (height, disp_x, disp_z) = evolve_spectrum(&self.params, &self.h0, t);
        let to_cpx = |v: &[SpectrumSample]| -> Vec<Cpx> {
            v.iter().map(|s| Cpx { re: s[0], im: s[1] }).collect()
        };
        let mut height = to_cpx(&height);
        let mut disp_x = to_cpx(&disp_x);
        let mut disp_z = to_cpx(&disp_z);
        ifft2(&mut height, n);
        ifft2(&mut disp_x, n);
        ifft2(&mut disp_z, n);
        let sign = |x: usize, y: usize| if (x + y) % 2 == 0 { 1.0 } else { -1.0 };
        let field = |grid: &[Cpx]| -> Vec<f32> {
            (0..n * n).map(|i| grid[i].re * sign(i % n, i / n)).collect()
        };
        let heights = field(&height);
        let displacement_x = field(&disp_x);
        let displacement_z = field(&disp_z);
        // Normals from height gradient (central differences, wrapping).
        let cell = self.params.patch / n as f32;
        let mut normals = vec![[0.0f32, 1.0, 0.0]; n * n];
        for y in 0..n {
            for x in 0..n {
                let hl = heights[y * n + (x + n - 1) % n];
                let hr = heights[y * n + (x + 1) % n];
                let hd = heights[((y + n - 1) % n) * n + x];
                let hu = heights[((y + 1) % n) * n + x];
                let nx = (hl - hr) / (2.0 * cell);
                let nz = (hd - hu) / (2.0 * cell);
                let len = (nx * nx + 1.0 + nz * nz).sqrt();
                normals[y * n + x] = [nx / len, 1.0 / len, nz / len];
            }
        }
        OceanFrame { heights, displacement_x, displacement_z, normals }
    }
}
