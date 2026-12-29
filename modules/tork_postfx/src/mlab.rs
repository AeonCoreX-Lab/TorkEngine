//! Moment-based order-independent transparency (MLAB-style),
//! CPU reference and planning layer.
//!
//! Method (Münstermann, Krumpen, Klein & Peters, "Moment-Based
//! Order-Independent Transparency", Proc. ACM Comput. Graph.
//! Interact. Tech. 1(1), 2018, doi:10.1145/3203206; implemented
//! here from the published idea, no code taken):
//!
//! 1. **Moment pass** (additive, any order): each transparent
//!    fragment contributes its absorbance `a = -ln(1 - alpha)`
//!    times power moments `(1, z, z^2, ..., z^5)` of its warped
//!    depth `z in [-1, 1]` to the pixel. `b0` is the total
//!    absorbance, so background transmittance is `exp(-b0)`.
//! 2. **Resolve pass** (additive, any order): each fragment is
//!    shaded with the transmittance *in front of it*,
//!    reconstructed from the moments, and summed over the
//!    attenuated background. Sorted alpha stays the baseline;
//!    this tier is optional and off by default.
//!
//! Reconstruction: the absorbance distribution is recovered as
//! a 3-point Gaussian quadrature (nodes/weights matching the six
//! moments, via the Hankel system + polynomial roots, computed
//! in `f64`), degrading to 2- then 1-point when the moment
//! system is singular (few distinct depths). With at most three
//! distinct fragment depths the reconstruction — and therefore
//! the composite — is exact; beyond that it is the standard
//! moment approximation, which is the point of the technique.
//!
//! GPU tier: `gpu/shaders/mlab_oit.glsl` (contract in
//! [`crate::mlab_gpu`]) runs clear/accumulate/resolve/
//! composite compute modes over registered screen-space
//! fragments, harness-dispatched post-opaque. Lavapipe
//! readback asserts parity with this CPU reference and the
//! sorted-alpha A/B (exact to tolerance at <= 3 depths,
//! bounded approximation beyond, order-shuffled identical).
//! Honest status: no real-GPU frame-cost measurement yet, so
//! the tier stays optional and off by default; enabling it
//! anywhere by default still needs that device measurement.

/// Power moments stored per pixel (`b0..b5`).
pub const MOMENT_COUNT: usize = 6;
/// Alpha clamp so absorbance stays finite (near-opaque).
pub const MAX_ALPHA: f32 = 0.999;

#[derive(Debug, Clone, PartialEq)]
pub enum MlabError {
    InvalidParam { field: &'static str, value: f32 },
    InvalidSize { width: u32, height: u32 },
}

impl std::fmt::Display for MlabError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MlabError::InvalidParam { field, value } => {
                write!(f, "invalid MLAB parameter {field}: {value}")
            }
            MlabError::InvalidSize { width, height } => {
                write!(f, "invalid MLAB target size {width}x{height}")
            }
        }
    }
}
impl std::error::Error for MlabError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MlabParams {
    /// Optional tier: off by default, sorted alpha is baseline.
    pub enabled: bool,
    /// Depth warp range (view depth, metres).
    pub near: f32,
    pub far: f32,
    /// Overestimation bias 0..=1 (the paper's beta role): shifts
    /// the reconstruction evaluation depth slightly farther, so
    /// fragments err toward more occlusion in front of them
    /// (fewer light leaks) at the cost of darkening.
    pub overestimation: f32,
}

impl Default for MlabParams {
    fn default() -> Self {
        Self {
            enabled: false,
            near: 0.1,
            far: 1000.0,
            overestimation: 0.0,
        }
    }
}

impl MlabParams {
    pub fn validate(&self) -> Result<(), MlabError> {
        let check = |field: &'static str, value: f32, ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(MlabError::InvalidParam { field, value })
            }
        };
        check("near", self.near, self.near.is_finite() && self.near > 0.0)?;
        check(
            "far",
            self.far,
            self.far.is_finite() && self.far > self.near,
        )?;
        check(
            "overestimation",
            self.overestimation,
            self.overestimation.is_finite() && (0.0..=1.0).contains(&self.overestimation),
        )?;
        Ok(())
    }

    /// Log-warp view depth to `z in [-1, 1]` (near detail gets
    /// more moment resolution than far detail).
    pub fn warp_depth(&self, depth: f32) -> f64 {
        let d = (depth as f64).clamp(self.near as f64, self.far as f64);
        let t = (d / self.near as f64).ln() / (self.far as f64 / self.near as f64).ln();
        2.0 * t - 1.0
    }
}

/// One transparent fragment at a pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fragment {
    /// View depth (metres, > 0; smaller = closer).
    pub depth: f32,
    pub alpha: f32,
    /// Unpremultiplied colour.
    pub color: [f32; 3],
}

impl Fragment {
    fn absorbance(&self) -> f64 {
        let a = (self.alpha as f64).clamp(0.0, MAX_ALPHA as f64);
        -(1.0 - a).ln()
    }
}

/// Per-pixel accumulated moments.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MomentPixel {
    pub moments: [f64; MOMENT_COUNT],
}

impl MomentPixel {
    pub fn accumulate(&mut self, params: &MlabParams, fragment: &Fragment) {
        if !fragment.depth.is_finite() || fragment.alpha <= 0.0 {
            return;
        }
        let a = fragment.absorbance();
        let z = params.warp_depth(fragment.depth);
        let mut zp = 1.0;
        for m in self.moments.iter_mut() {
            *m += a * zp;
            zp *= z;
        }
    }

    pub fn total_absorbance(&self) -> f64 {
        self.moments[0].max(0.0)
    }

    /// Transmittance of everything (background attenuation).
    pub fn background_transmittance(&self) -> f32 {
        (-self.total_absorbance()).exp() as f32
    }

    /// Reconstructed absorbance strictly in front of warped
    /// depth `z` (a fragment does not occlude itself).
    pub fn absorbance_before(&self, params: &MlabParams, depth: f32) -> f64 {
        let b0 = self.total_absorbance();
        if b0 <= 1e-12 {
            return 0.0;
        }
        let z = params.warp_depth(depth) + params.overestimation as f64 * 0.05;
        let (nodes, weights) = reconstruct(self);
        let mut frac = 0.0;
        for (node, w) in nodes.iter().zip(&weights) {
            if *node < z - 1e-7 {
                frac += w;
            }
        }
        b0 * frac.clamp(0.0, 1.0)
    }

    /// Transmittance in front of a fragment at `depth`.
    pub fn transmittance_before(&self, params: &MlabParams, depth: f32) -> f32 {
        (-self.absorbance_before(params, depth)).exp() as f32
    }
}

/// Composite one pixel: moments from all fragments, then each
/// fragment shaded by the transmittance in front of it, over
/// the attenuated background. Fragment order does not matter.
pub fn resolve_pixel(
    params: &MlabParams,
    fragments: &[Fragment],
    background: [f32; 3],
) -> [f32; 3] {
    let mut pixel = MomentPixel::default();
    for f in fragments {
        pixel.accumulate(params, f);
    }
    resolve_with_moments(params, &pixel, fragments, background)
}

pub fn resolve_with_moments(
    params: &MlabParams,
    pixel: &MomentPixel,
    fragments: &[Fragment],
    background: [f32; 3],
) -> [f32; 3] {
    let t_bg = pixel.background_transmittance();
    let mut out = [
        background[0] * t_bg,
        background[1] * t_bg,
        background[2] * t_bg,
    ];
    for f in fragments {
        if !f.depth.is_finite() || f.alpha <= 0.0 {
            continue;
        }
        let alpha = f.alpha.clamp(0.0, MAX_ALPHA);
        let t = pixel.transmittance_before(params, f.depth);
        for c in 0..3 {
            out[c] += f.color[c] * alpha * t;
        }
    }
    out
}

/// Full-frame moment buffer (the GPU tier's render targets:
/// 6 channels/pixel) plus resolve over a background image.
#[derive(Debug, Clone)]
pub struct MomentBuffer {
    pub width: u32,
    pub height: u32,
    pixels: Vec<MomentPixel>,
}

impl MomentBuffer {
    pub fn new(width: u32, height: u32) -> Result<Self, MlabError> {
        if width == 0 || height == 0 {
            return Err(MlabError::InvalidSize { width, height });
        }
        Ok(Self {
            width,
            height,
            pixels: vec![MomentPixel::default(); (width * height) as usize],
        })
    }

    pub fn clear(&mut self) {
        for p in self.pixels.iter_mut() {
            *p = MomentPixel::default();
        }
    }

    fn idx(&self, x: u32, y: u32) -> Option<usize> {
        if x < self.width && y < self.height {
            Some((y * self.width + x) as usize)
        } else {
            None
        }
    }

    pub fn accumulate(&mut self, params: &MlabParams, x: u32, y: u32, fragment: &Fragment) {
        if let Some(i) = self.idx(x, y) {
            self.pixels[i].accumulate(params, fragment);
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<&MomentPixel> {
        self.idx(x, y).map(|i| &self.pixels[i])
    }

    /// Resolve located fragments over a background image
    /// (`width*height` RGB). Fragments outside the frame or
    /// background length mismatch are ignored/truncated safely.
    pub fn resolve(
        &self,
        params: &MlabParams,
        fragments: &[(u32, u32, Fragment)],
        background: &[[f32; 3]],
    ) -> Vec<[f32; 3]> {
        let n = (self.width * self.height) as usize;
        let mut out: Vec<[f32; 3]> = (0..n)
            .map(|i| {
                let bg = background.get(i).copied().unwrap_or([0.0; 3]);
                let t = self.pixels[i].background_transmittance();
                [bg[0] * t, bg[1] * t, bg[2] * t]
            })
            .collect();
        for &(x, y, f) in fragments {
            if let Some(i) = self.idx(x, y) {
                if !f.depth.is_finite() || f.alpha <= 0.0 {
                    continue;
                }
                let alpha = f.alpha.clamp(0.0, MAX_ALPHA);
                let t = self.pixels[i].transmittance_before(params, f.depth);
                for c in 0..3 {
                    out[i][c] += f.color[c] * alpha * t;
                }
            }
        }
        out
    }
}

/// GPU dispatch descriptor for the planned RenderingDevice pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MlabDescriptor {
    pub enabled: bool,
    pub moment_channels: u32,
    /// f32 moment render-target bytes per pixel.
    pub bytes_per_pixel: u32,
    pub workgroups_x: u32,
    pub workgroups_y: u32,
}

pub fn descriptor(
    params: &MlabParams,
    width: u32,
    height: u32,
) -> Result<MlabDescriptor, MlabError> {
    params.validate()?;
    if width == 0 || height == 0 {
        return Err(MlabError::InvalidSize { width, height });
    }
    Ok(MlabDescriptor {
        enabled: params.enabled,
        moment_channels: MOMENT_COUNT as u32,
        bytes_per_pixel: MOMENT_COUNT as u32 * 4,
        workgroups_x: width.div_ceil(8),
        workgroups_y: height.div_ceil(8),
    })
}

// ---- moment reconstruction (Gaussian quadrature) ----

/// Recover (nodes, weights) of the normalised absorbance
/// distribution; weights sum to 1, nodes in [-1, 1].
fn reconstruct(pixel: &MomentPixel) -> (Vec<f64>, Vec<f64>) {
    let b0 = pixel.moments[0];
    let m: Vec<f64> = pixel.moments.iter().map(|v| v / b0).collect();
    for n in (1..=3usize).rev() {
        if let Some((nodes, weights)) = quadrature(&m, n) {
            return (nodes, weights);
        }
    }
    (vec![m[1].clamp(-1.0, 1.0)], vec![1.0])
}

fn quadrature(m: &[f64], n: usize) -> Option<(Vec<f64>, Vec<f64>)> {
    if n == 1 {
        return Some((vec![m[1].clamp(-1.0, 1.0)], vec![1.0]));
    }
    // Hankel system H c = -[m_n .. m_{2n-1}], H[i][j] = m[i+j].
    let mut a: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let mut row: Vec<f64> = (0..n).map(|j| m[i + j]).collect();
            row.push(-m[n + i]);
            row
        })
        .collect();
    let c = solve(&mut a)?;
    // Polynomial z^n + c[n-1] z^(n-1) + ... + c[0]; coefficients
    // low-to-high for the root finder.
    let mut coeffs = c.clone();
    coeffs.push(1.0);
    let nodes = poly_roots(&coeffs)?;
    if nodes
        .iter()
        .any(|z| !z.is_finite() || *z < -1.01 || *z > 1.01)
    {
        return None;
    }
    let nodes: Vec<f64> = nodes.iter().map(|z| z.clamp(-1.0, 1.0)).collect();
    // Weights: sum_j w_j node_j^k = m_k for k in 0..n.
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|k| {
            let mut row: Vec<f64> = nodes.iter().map(|z| z.powi(k as i32)).collect();
            row.push(m[k]);
            row
        })
        .collect();
    let mut weights = solve(&mut v)?;
    if weights.iter().any(|w| !w.is_finite() || *w < -1e-6) {
        return None;
    }
    for w in weights.iter_mut() {
        *w = w.max(0.0);
    }
    let sum: f64 = weights.iter().sum();
    if sum <= 1e-12 {
        return None;
    }
    for w in weights.iter_mut() {
        *w /= sum;
    }
    Some((nodes, weights))
}

/// Gaussian elimination with partial pivoting on an augmented
/// n x (n+1) matrix. `None` when (near-)singular.
fn solve(a: &mut [Vec<f64>]) -> Option<Vec<f64>> {
    let n = a.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&r1, &r2| {
            a[r1][col]
                .abs()
                .partial_cmp(&a[r2][col].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let d = a[col][col];
        for row in 0..n {
            if row != col {
                let factor = a[row][col] / d;
                for k in col..=n {
                    let v = a[col][k] * factor;
                    a[row][k] -= v;
                }
            }
        }
    }
    Some((0..n).map(|i| a[i][n] / a[i][i]).collect())
}

/// Real roots of a degree-2/3 polynomial (coeffs low-to-high,
/// leading coeff 1) via Durand–Kerner in complex arithmetic.
/// `None` if a root stays meaningfully complex.
fn poly_roots(coeffs: &[f64]) -> Option<Vec<f64>> {
    let n = coeffs.len() - 1;
    // Complex as (re, im); seeds on a spiral.
    let mut roots: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let ang = 0.7 + i as f64 * 2.1;
            (0.9 * ang.cos(), 0.9 * ang.sin())
        })
        .collect();
    let eval = |z: (f64, f64)| -> (f64, f64) {
        let mut acc = (coeffs[n], 0.0);
        for k in (0..n).rev() {
            // acc = acc * z + coeffs[k]
            acc = (
                acc.0 * z.0 - acc.1 * z.1 + coeffs[k],
                acc.0 * z.1 + acc.1 * z.0,
            );
        }
        acc
    };
    for _ in 0..200 {
        let mut max_step = 0.0f64;
        for i in 0..n {
            let f = eval(roots[i]);
            let mut denom = (1.0, 0.0);
            for j in 0..n {
                if j != i {
                    let d = (roots[i].0 - roots[j].0, roots[i].1 - roots[j].1);
                    denom = (denom.0 * d.0 - denom.1 * d.1, denom.0 * d.1 + denom.1 * d.0);
                }
            }
            let norm = denom.0 * denom.0 + denom.1 * denom.1;
            if norm < 1e-24 {
                return None;
            }
            let step = (
                (f.0 * denom.0 + f.1 * denom.1) / norm,
                (f.1 * denom.0 - f.0 * denom.1) / norm,
            );
            roots[i].0 -= step.0;
            roots[i].1 -= step.1;
            max_step = max_step.max(step.0.abs() + step.1.abs());
        }
        if max_step < 1e-13 {
            break;
        }
    }
    if roots.iter().any(|r| r.1.abs() > 1e-6 || !r.0.is_finite()) {
        return None;
    }
    Some(roots.iter().map(|r| r.0).collect())
}
