//! Contrast Adaptive Sharpening (CAS) CPU reference.
//!
//! The algorithm is AMD's FidelityFX CAS (published open source,
//! MIT): for each pixel, the 3x3 neighbourhood sets an adaptive
//! sharpening weight — strong where local contrast is low (detail
//! hiding in flat areas), weak where contrast is already high (no
//! ringing on hard edges). This is an own Rust reimplementation of
//! the published math, used as the CPU reference the queued GPU
//! compositor pass will be diffed against.
//!
//! Input/output are linear-ish RGB float pixels in `[0, 1]`
//! (values outside are clamped on output; non-finite input pixels
//! are treated as 0 rather than poisoning neighbours).

/// Why CAS inputs were rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum CasError {
    /// Sharpness outside `[0, 1]` or non-finite.
    InvalidSharpness(f32),
    /// Image size did not match its dimensions.
    SizeMismatch { expected: usize, actual: usize },
}

impl std::fmt::Display for CasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CasError::InvalidSharpness(v) => write!(f, "CAS sharpness must be in [0, 1]: {v}"),
            CasError::SizeMismatch { expected, actual } => {
                write!(f, "image has {actual} pixels, expected {expected}")
            }
        }
    }
}

impl std::error::Error for CasError {}

/// CAS parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CasParams {
    /// 0 = gentle, 1 = maximum sharpening (AMD's `sharpness`).
    pub sharpness: f32,
}

impl CasParams {
    pub fn new(sharpness: f32) -> Result<CasParams, CasError> {
        let p = CasParams { sharpness };
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<(), CasError> {
        if self.sharpness.is_finite() && (0.0..=1.0).contains(&self.sharpness) {
            Ok(())
        } else {
            Err(CasError::InvalidSharpness(self.sharpness))
        }
    }

    /// AMD's peak weight: `-1 / lerp(8, 5, sharpness)`, in
    /// `[-0.2, -0.125]`. More negative = stronger sharpening.
    pub fn peak(&self) -> f32 {
        -1.0 / (8.0 - 3.0 * self.sharpness)
    }
}

fn clean(px: [f32; 3]) -> [f32; 3] {
    [
        if px[0].is_finite() { px[0] } else { 0.0 },
        if px[1].is_finite() { px[1] } else { 0.0 },
        if px[2].is_finite() { px[2] } else { 0.0 },
    ]
}

/// Sharpen one pixel from its 3x3 neighbourhood, row-major:
/// `n[0] n[1] n[2] / n[3] n[4] n[5] / n[6] n[7] n[8]`, centre `n[4]`.
pub fn cas_pixel(n: &[[f32; 3]; 9], params: &CasParams) -> [f32; 3] {
    let n: [[f32; 3]; 9] = std::array::from_fn(|i| clean(n[i]));
    // Cross neighbours (b, d, f, h) and diagonals (a, c, g, i).
    let cross = [n[1], n[3], n[5], n[7]];
    let diag = [n[0], n[2], n[6], n[8]];
    let centre = n[4];
    let mut out = [0.0f32; 3];
    for ch in 0..3 {
        let mut mn = centre[ch];
        let mut mx = centre[ch];
        for p in cross.iter() {
            mn = mn.min(p[ch]);
            mx = mx.max(p[ch]);
        }
        let mut mn2 = f32::INFINITY;
        let mut mx2 = f32::NEG_INFINITY;
        for p in diag.iter() {
            mn2 = mn2.min(p[ch]);
            mx2 = mx2.max(p[ch]);
        }
        // AMD formulation: fold diagonals in at half weight by
        // summing, then the adaptive amount from the soft min/max.
        let mn = mn + mn2;
        let mx = mx + mx2;
        let amp = if mx > 0.0 {
            (mn.min(2.0 - mx) / mx).clamp(0.0, 1.0).sqrt()
        } else {
            0.0
        };
        let w = amp * params.peak();
        let cross_sum = cross[0][ch] + cross[1][ch] + cross[2][ch] + cross[3][ch];
        let v = (cross_sum * w + centre[ch]) / (1.0 + 4.0 * w);
        out[ch] = v.clamp(0.0, 1.0);
    }
    out
}

/// Sharpen a whole RGB float image (row-major). Edge pixels clamp
/// their neighbourhood to the border. A zero-sized image returns an
/// empty vec; a size mismatch is an error.
pub fn sharpen(
    image: &[[f32; 3]],
    width: u32,
    height: u32,
    params: &CasParams,
) -> Result<Vec<[f32; 3]>, CasError> {
    params.validate()?;
    let expected = (width as usize) * (height as usize);
    if image.len() != expected {
        return Err(CasError::SizeMismatch {
            expected,
            actual: image.len(),
        });
    }
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let at = |x: i64, y: i64| -> [f32; 3] {
        let x = x.clamp(0, width as i64 - 1) as usize;
        let y = y.clamp(0, height as i64 - 1) as usize;
        image[y * width as usize + x]
    };
    let mut out = Vec::with_capacity(image.len());
    for y in 0..height as i64 {
        for x in 0..width as i64 {
            let n = [
                at(x - 1, y - 1),
                at(x, y - 1),
                at(x + 1, y - 1),
                at(x - 1, y),
                at(x, y),
                at(x + 1, y),
                at(x - 1, y + 1),
                at(x, y + 1),
                at(x + 1, y + 1),
            ];
            out.push(cas_pixel(&n, params));
        }
    }
    Ok(out)
}
