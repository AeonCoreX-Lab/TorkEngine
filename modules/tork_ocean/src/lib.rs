//! tork_ocean — FFT ocean, Tessendorf waves, own implementation.
//!
//! Phillips spectrum initial amplitudes, time-evolved dispersion
//! w(k) = sqrt(g|k|), inverse FFT to height + choppy displacement +
//! normals. CPU reference implementation; GPU compute port queued
//! (same math, shader side). Algorithm from Tessendorf's
//! "Simulating Ocean Water" (SIGGRAPH course notes).

use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
struct Cpx { re: f32, im: f32 }
impl Cpx {
    fn add(self, o: Cpx) -> Cpx { Cpx { re: self.re + o.re, im: self.im + o.im } }
    fn sub(self, o: Cpx) -> Cpx { Cpx { re: self.re - o.re, im: self.im - o.im } }
    fn mul(self, o: Cpx) -> Cpx {
        Cpx { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
    fn scale(self, s: f32) -> Cpx { Cpx { re: self.re * s, im: self.im * s } }
    fn conj(self) -> Cpx { Cpx { re: self.re, im: -self.im } }
    fn exp_i(theta: f32) -> Cpx { Cpx { re: theta.cos(), im: theta.sin() } }
}

/// In-place iterative radix-2 FFT (inverse when `inverse`).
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
        if i < j { values.swap(i, j); }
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
        for v in values.iter_mut() { *v = v.scale(s); }
    }
}

fn ifft2(grid: &mut [Cpx], n: usize) {
    for row in grid.chunks_mut(n) {
        fft(row, true);
    }
    let mut column = vec![Cpx::default(); n];
    for x in 0..n {
        for y in 0..n { column[y] = grid[y * n + x]; }
        fft(&mut column, true);
        for y in 0..n { grid[y * n + x] = column[y]; }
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

pub struct Ocean {
    pub size: usize,        // grid N (power of two)
    pub patch: f32,         // world size of the tile, metres
    pub amplitude: f32,
    pub wind_speed: f32,
    pub wind_dir: (f32, f32),
    pub choppiness: f32,
    h0: Vec<Cpx>,
}

pub struct OceanFrame {
    pub heights: Vec<f32>,
    pub displacement_x: Vec<f32>,
    pub displacement_z: Vec<f32>,
    pub normals: Vec<[f32; 3]>,
}

impl Ocean {
    pub fn new(size: usize, patch: f32, wind_speed: f32, seed: u64) -> Self {
        assert!(size.is_power_of_two());
        let mut ocean = Self {
            size, patch, amplitude: 1.0, wind_speed,
            wind_dir: (1.0, 0.0), choppiness: 1.0,
            h0: vec![Cpx::default(); size * size],
        };
        ocean.build_spectrum(seed);
        ocean
    }

    fn wave_vector(&self, x: usize, y: usize) -> (f32, f32) {
        let n = self.size as i32;
        let kx = (if (x as i32) < n / 2 { x as i32 } else { x as i32 - n }) as f32
            * 2.0 * PI / self.patch;
        let ky = (if (y as i32) < n / 2 { y as i32 } else { y as i32 - n }) as f32
            * 2.0 * PI / self.patch;
        (kx, ky)
    }

    fn phillips(&self, kx: f32, ky: f32) -> f32 {
        let k2 = kx * kx + ky * ky;
        if k2 < 1e-8 { return 0.0; }
        let k = k2.sqrt();
        let l = self.wind_speed * self.wind_speed / 9.81;
        let dot = (kx * self.wind_dir.0 + ky * self.wind_dir.1) / k;
        self.amplitude * (-1.0 / (k2 * l * l)).exp() / (k2 * k2) * dot * dot
    }

    fn build_spectrum(&mut self, seed: u64) {
        let mut rng = seed;
        for y in 0..self.size {
            for x in 0..self.size {
                let (kx, ky) = self.wave_vector(x, y);
                let p = self.phillips(kx, ky).sqrt() / std::f32::consts::SQRT_2;
                self.h0[y * self.size + x] = Cpx {
                    re: gaussian(&mut rng) * p,
                    im: gaussian(&mut rng) * p,
                };
            }
        }
    }

    /// Evaluate the ocean surface at time `t` (seconds).
    pub fn evaluate(&self, t: f32) -> OceanFrame {
        let n = self.size;
        let mut height = vec![Cpx::default(); n * n];
        let mut disp_x = vec![Cpx::default(); n * n];
        let mut disp_z = vec![Cpx::default(); n * n];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let (kx, ky) = self.wave_vector(x, y);
                let k = (kx * kx + ky * ky).sqrt();
                let omega = (9.81 * k).sqrt();
                // h(k,t) = h0(k) e^{iwt} + conj(h0(-k)) e^{-iwt}
                let mx = (n - x) % n;
                let my = (n - y) % n;
                let h = self.h0[idx].mul(Cpx::exp_i(omega * t))
                    .add(self.h0[my * n + mx].conj().mul(Cpx::exp_i(-omega * t)));
                height[idx] = h;
                if k > 1e-8 {
                    // Choppy displacement: -i * (k/|k|) * h
                    let factor = Cpx { re: 0.0, im: -self.choppiness };
                    disp_x[idx] = h.mul(factor).scale(kx / k);
                    disp_z[idx] = h.mul(factor).scale(ky / k);
                }
            }
        }
        ifft2(&mut height, n);
        ifft2(&mut disp_x, n);
        ifft2(&mut disp_z, n);
        let sign = |x: usize, y: usize| if (x + y) % 2 == 0 { 1.0 } else { -1.0 };
        let heights: Vec<f32> = (0..n * n)
            .map(|i| height[i].re * sign(i % n, i / n) ).collect();
        let displacement_x: Vec<f32> = (0..n * n)
            .map(|i| disp_x[i].re * sign(i % n, i / n) ).collect();
        let displacement_z: Vec<f32> = (0..n * n)
            .map(|i| disp_z[i].re * sign(i % n, i / n) ).collect();
        // Normals from height gradient (central differences, wrapping).
        let cell = self.patch / n as f32;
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
