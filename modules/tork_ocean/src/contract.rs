//! Parameter contract shared by the CPU reference ([`crate::Ocean`])
//! and the GPU compute shaders in `shaders/`.
//!
//! One definition of every parameter, constant and formula that both
//! sides must agree on, so the shader port cannot silently drift from
//! the CPU reference: wave vectors, the Phillips spectrum, dispersion
//! and time evolution live here in Rust and are mirrored line-for-line
//! in `shaders/ocean_evolve.glsl` (the test suite checks the shader
//! sources carry the same bindings, push-constant fields and
//! constants).
//!
//! Algorithm: Tessendorf, "Simulating Ocean Water" (SIGGRAPH course
//! notes, 2001) — Phillips spectrum initial amplitudes
//! `h0(k) = (xi_r + i*xi_i)/sqrt(2) * sqrt(P(k))`, deep-water
//! dispersion `omega(k) = sqrt(g*|k|)`, conjugate pairing
//! `h(k,t) = h0(k)*e^{i*omega*t} + conj(h0(-k))*e^{-i*omega*t}` for a
//! real height field, choppy horizontal displacement
//! `-i*(k/|k|)*h(k,t)`, inverse FFT to spatial domain. Own
//! implementation; no third-party ocean code is used.

use std::f32::consts::PI;

/// Gravitational acceleration, m/s^2. The shaders hard-code the same
/// literal; `tests/gpu_contract.rs` asserts they match.
pub const GRAVITY: f32 = 9.81;

/// Smallest grid the GPU path accepts (below this the CPU reference
/// is cheaper than three dispatches).
pub const GPU_MIN_SIZE: usize = 16;
/// Largest grid the GPU path accepts in v1: the IFFT shader keeps one
/// row/column in shared memory with a 256-thread workgroup.
pub const GPU_MAX_SIZE: usize = 256;
/// IFFT shader workgroup size (`local_size_x` in `ocean_ifft.glsl`).
pub const IFFT_WORKGROUP: usize = 256;
/// Evolve/assemble shader workgroup edge (`local_size_x/y = 8`).
pub const TILE_WORKGROUP: usize = 8;

/// Every parameter that defines one ocean tile. This is the single
/// source of truth: [`crate::Ocean`] is built from it, the initial
/// spectrum `h0` uploaded to the GPU is derived from it, and
/// [`OceanParams::push_constants`] packs it for the shaders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OceanParams {
    /// Grid resolution N (power of two). The tile is N x N samples.
    pub size: usize,
    /// World size of the square tile, metres.
    pub patch: f32,
    /// Phillips spectrum amplitude scale `A`.
    pub amplitude: f32,
    /// Wind speed, m/s. Sets the Phillips peak scale `L = V^2/g`.
    pub wind_speed: f32,
    /// Wind direction (need not be normalised; validation rejects a
    /// zero vector, the spectrum normalises it).
    pub wind_dir: (f32, f32),
    /// Choppy-displacement strength lambda. 0 = pure height field;
    /// around 1 = Tessendorf's sharp crests; much above 1 the surface
    /// folds through itself (Jacobian goes negative — foam territory).
    pub choppiness: f32,
    /// Seed for the Gaussian draws in `h0`. Same seed, same sea, on
    /// CPU and GPU, because `h0` is generated once on the CPU and
    /// uploaded — the GPU never re-rolls the spectrum.
    pub seed: u64,
}

impl Default for OceanParams {
    fn default() -> Self {
        OceanParams {
            size: 128,
            patch: 200.0,
            amplitude: 1.0,
            wind_speed: 12.0,
            wind_dir: (1.0, 0.0),
            choppiness: 1.0,
            seed: 42,
        }
    }
}

/// Why a parameter set was rejected. One variant per field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamError {
    /// Size is not a power of two, or outside the supported range.
    BadSize,
    BadPatch,
    BadAmplitude,
    BadWindSpeed,
    BadWindDirection,
    BadChoppiness,
}

impl OceanParams {
    /// Validate for the CPU reference (any power-of-two size >= 4).
    pub fn validate(&self) -> Result<(), ParamError> {
        if !self.size.is_power_of_two() || self.size < 4 {
            return Err(ParamError::BadSize);
        }
        self.validate_common()
    }

    /// Validate for the GPU compute path (size additionally bounded
    /// by the IFFT shader's shared-memory row).
    pub fn validate_gpu(&self) -> Result<(), ParamError> {
        if !self.size.is_power_of_two()
            || self.size < GPU_MIN_SIZE
            || self.size > GPU_MAX_SIZE
        {
            return Err(ParamError::BadSize);
        }
        self.validate_common()
    }

    fn validate_common(&self) -> Result<(), ParamError> {
        if !self.patch.is_finite() || self.patch <= 0.0 {
            return Err(ParamError::BadPatch);
        }
        if !self.amplitude.is_finite() || self.amplitude < 0.0 {
            return Err(ParamError::BadAmplitude);
        }
        if !self.wind_speed.is_finite() || self.wind_speed < 0.0 {
            return Err(ParamError::BadWindSpeed);
        }
        let (wx, wy) = self.wind_dir;
        if !wx.is_finite() || !wy.is_finite() || (wx == 0.0 && wy == 0.0) {
            return Err(ParamError::BadWindDirection);
        }
        if !self.choppiness.is_finite() || self.choppiness < 0.0 {
            return Err(ParamError::BadChoppiness);
        }
        Ok(())
    }

    /// Normalised wind direction.
    pub fn wind_unit(&self) -> (f32, f32) {
        let len = (self.wind_dir.0 * self.wind_dir.0
            + self.wind_dir.1 * self.wind_dir.1)
            .sqrt();
        (self.wind_dir.0 / len, self.wind_dir.1 / len)
    }

    /// Push-constant block shared by all three ocean shaders
    /// (8 x f32 = 32 bytes, std430 scalars):
    ///
    /// ```text
    /// 0 size        1 patch_size       2 time        3 choppiness
    /// 4 amplitude   5 wind_speed  6 wind_dir_x  7 wind_dir_y
    /// ```
    ///
    /// The evolve stage reads 0-3 (the spectrum `h0` already encodes
    /// amplitude/wind, having been generated on the CPU); fields 4-7
    /// travel along so a future GPU spectrum-regeneration stage needs
    /// no layout change, and so a captured frame is self-describing.
    pub fn push_constants(&self, time: f32) -> [f32; 8] {
        let (wx, wy) = self.wind_unit();
        [
            self.size as f32,
            self.patch,
            time,
            self.choppiness,
            self.amplitude,
            self.wind_speed,
            wx,
            wy,
        ]
    }

    /// Wave vector for grid index `(x, y)`, rad/m. Indices above
    /// `N/2` wrap to negative frequencies — the layout both the CPU
    /// IFFT and the shader evolve stage use.
    pub fn wave_vector(&self, x: usize, y: usize) -> (f32, f32) {
        let n = self.size as i32;
        let wrap = |i: usize| -> f32 {
            let i = i as i32;
            (if i < n / 2 { i } else { i - n }) as f32
        };
        let scale = 2.0 * PI / self.patch;
        (wrap(x) * scale, wrap(y) * scale)
    }

    /// Phillips spectrum `P(k)` at wave vector `(kx, ky)`:
    /// `A * exp(-1/(kL)^2) / k^4 * |k_hat . w_hat|^2`, `L = V^2/g`.
    /// Zero at `k = 0` (no DC offset: mean sea level stays put).
    pub fn phillips(&self, kx: f32, ky: f32) -> f32 {
        let k2 = kx * kx + ky * ky;
        if k2 < 1e-8 {
            return 0.0;
        }
        let k = k2.sqrt();
        let l = self.wind_speed * self.wind_speed / GRAVITY;
        let (wx, wy) = self.wind_unit();
        let dot = (kx * wx + ky * wy) / k;
        self.amplitude * (-1.0 / (k2 * l * l)).exp() / (k2 * k2) * dot * dot
    }

    /// Deep-water dispersion `omega(k) = sqrt(g*|k|)`, rad/s.
    pub fn dispersion(kx: f32, ky: f32) -> f32 {
        (GRAVITY * (kx * kx + ky * ky).sqrt()).sqrt()
    }
}

/// One complex spectrum sample as uploaded to / read from the GPU:
/// `(re, im)` in the RG channels of an RGBA32F texture.
pub type SpectrumSample = [f32; 2];

/// Time-evolve the initial spectrum exactly as
/// `shaders/ocean_evolve.glsl` does, returning the three spectra the
/// IFFT stages consume: height, choppy displacement X, displacement
/// Z. This is the CPU mirror of the shader; the parity tests pin the
/// two together, and [`crate::Ocean::evaluate`] runs the same math.
pub fn evolve_spectrum(
    params: &OceanParams,
    h0: &[SpectrumSample],
    time: f32,
) -> (Vec<SpectrumSample>, Vec<SpectrumSample>, Vec<SpectrumSample>) {
    let n = params.size;
    assert_eq!(h0.len(), n * n, "h0 must be size*size samples");
    let mut height = vec![[0.0f32; 2]; n * n];
    let mut disp_x = vec![[0.0f32; 2]; n * n];
    let mut disp_z = vec![[0.0f32; 2]; n * n];
    for y in 0..n {
        for x in 0..n {
            let idx = y * n + x;
            let (kx, ky) = params.wave_vector(x, y);
            let k = (kx * kx + ky * ky).sqrt();
            let omega = OceanParams::dispersion(kx, ky);
            // h(k,t) = h0(k) e^{iwt} + conj(h0(-k)) e^{-iwt}
            let mirror = ((n - y) % n) * n + ((n - x) % n);
            let (a, b) = (h0[idx], h0[mirror]);
            let (s, c) = (omega * time).sin_cos();
            // a*e^{iwt} + conj(b)*e^{-iwt}
            let h = [
                a[0] * c - a[1] * s + b[0] * c - b[1] * s,
                a[0] * s + a[1] * c - b[0] * s - b[1] * c,
            ];
            height[idx] = h;
            if k > 1e-8 {
                // -i * lambda * (k/|k|) * h : multiply by -i swaps
                // (re, im) -> (im, -re).
                let fx = params.choppiness * kx / k;
                let fz = params.choppiness * ky / k;
                disp_x[idx] = [h[1] * fx, -h[0] * fx];
                disp_z[idx] = [h[1] * fz, -h[0] * fz];
            }
        }
    }
    (height, disp_x, disp_z)
}

/// The GPU dispatch plan for one ocean frame: workgroup counts per
/// stage and the texture set the caller must allocate. Pure CPU
/// arithmetic — recording the dispatches on Godot's RenderingDevice
/// is the caller's job (see the crate README for the exact sequence
/// and what is/is not GPU-verified).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchPlan {
    pub size: usize,
    /// Evolve stage groups `(x, y)` (8x8 tiles).
    pub evolve_groups: (u32, u32),
    /// IFFT row-pass groups: one workgroup per row, per field.
    pub ifft_row_groups: (u32, u32),
    /// IFFT column-pass groups: one workgroup per column, per field.
    pub ifft_col_groups: (u32, u32),
    /// Assemble stage groups `(x, y)` (8x8 tiles).
    pub assemble_groups: (u32, u32),
    /// Total compute dispatches per frame: 1 evolve + 3 fields x
    /// (rows + columns) + 1 assemble.
    pub total_dispatches: u32,
    /// Bytes for the full texture set: `h0` + 3 spectra + 3 spatial
    /// fields + displacement + normal, all RGBA32F (16 B/texel).
    pub texture_bytes: u64,
}

impl DispatchPlan {
    pub fn for_params(params: &OceanParams) -> Result<Self, ParamError> {
        params.validate_gpu()?;
        let n = params.size as u32;
        let tiles = n.div_ceil(TILE_WORKGROUP as u32);
        Ok(DispatchPlan {
            size: params.size,
            evolve_groups: (tiles, tiles),
            ifft_row_groups: (n, 1),
            ifft_col_groups: (n, 1),
            assemble_groups: (tiles, tiles),
            total_dispatches: 1 + 3 * 2 + 1,
            texture_bytes: 9 * (n as u64) * (n as u64) * 16,
        })
    }
}
