//! Hierarchical depth buffer (Hi-Z pyramid) built by max reduction.
//!
//! Depth convention: `0.0` is the near plane, `1.0` is the far
//! plane, larger values are farther from the camera. Each mip texel
//! stores the **maximum** (farthest) depth of the 2x2 texels below
//! it, so a single texel answers "is everything in this footprint at
//! most this far away?" — the question the occlusion test asks.
//!
//! Non-finite input depths (NaN, infinities) are sanitised to `1.0`
//! (far): a corrupt depth texel must never act as an occluder and
//! cull visible geometry. Finite values are clamped to `[0, 1]`.

/// Why a pyramid could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyramidError {
    /// Width or height was zero.
    EmptyDimensions,
    /// `depth.len()` did not equal `width * height`.
    SizeMismatch { expected: usize, actual: usize },
}

impl std::fmt::Display for PyramidError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PyramidError::EmptyDimensions => write!(f, "depth buffer dimensions must be non-zero"),
            PyramidError::SizeMismatch { expected, actual } => {
                write!(f, "depth buffer has {actual} texels, expected {expected}")
            }
        }
    }
}

impl std::error::Error for PyramidError {}

/// One mip level of the pyramid.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub width: u32,
    pub height: u32,
    /// Row-major depths, `width * height` entries.
    pub data: Vec<f32>,
}

impl Level {
    /// Depth at texel `(x, y)`, clamped to the level's edges.
    pub fn texel(&self, x: u32, y: u32) -> f32 {
        let x = x.min(self.width - 1);
        let y = y.min(self.height - 1);
        self.data[(y * self.width + x) as usize]
    }
}

/// Number of mip levels for a `width`x`height` base, down to 1x1.
/// Returns 0 if either dimension is 0.
pub fn mip_count(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let max_dim = width.max(height);
    // floor(log2(max_dim)) + 1
    32 - max_dim.leading_zeros()
}

fn sanitise(depth: f32) -> f32 {
    if depth.is_finite() {
        depth.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// A built depth pyramid. Level 0 is the (sanitised) source depth.
#[derive(Debug, Clone, PartialEq)]
pub struct DepthPyramid {
    levels: Vec<Level>,
}

impl DepthPyramid {
    /// Build the full pyramid from a row-major depth buffer.
    pub fn build(depth: &[f32], width: u32, height: u32) -> Result<DepthPyramid, PyramidError> {
        if width == 0 || height == 0 {
            return Err(PyramidError::EmptyDimensions);
        }
        let expected = (width as usize) * (height as usize);
        if depth.len() != expected {
            return Err(PyramidError::SizeMismatch {
                expected,
                actual: depth.len(),
            });
        }
        let base = Level {
            width,
            height,
            data: depth.iter().map(|&d| sanitise(d)).collect(),
        };
        let mut levels = vec![base];
        while levels.last().map(|l| (l.width, l.height)) != Some((1, 1)) {
            let prev = levels.last().unwrap();
            let w = prev.width.div_ceil(2);
            let h = prev.height.div_ceil(2);
            let mut data = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    // Max of the 2x2 footprint; edge texels clamp, so
                    // odd dimensions reuse the border texel instead of
                    // reading out of bounds or inventing depth.
                    let m = prev
                        .texel(x * 2, y * 2)
                        .max(prev.texel(x * 2 + 1, y * 2))
                        .max(prev.texel(x * 2, y * 2 + 1))
                        .max(prev.texel(x * 2 + 1, y * 2 + 1));
                    data.push(m);
                }
            }
            levels.push(Level {
                width: w,
                height: h,
                data,
            });
        }
        Ok(DepthPyramid { levels })
    }

    /// Base (level 0) dimensions.
    pub fn base_size(&self) -> (u32, u32) {
        (self.levels[0].width, self.levels[0].height)
    }

    /// Number of mip levels, including the base.
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Level `mip`, clamped to the coarsest available level.
    pub fn level(&self, mip: u32) -> &Level {
        &self.levels[(mip as usize).min(self.levels.len() - 1)]
    }

    /// Farthest depth stored in the footprint of texel `(x, y)` at
    /// mip `mip`. Coordinates clamp to the level's edges.
    pub fn sample_max(&self, mip: u32, x: u32, y: u32) -> f32 {
        self.level(mip).texel(x, y)
    }

    /// Pick the mip level for a screen footprint of `footprint_px`
    /// (the larger side, in base-level texels): the coarsest level
    /// whose texels are still no larger than the footprint, so the
    /// footprint covers at most ~2x2 texels there. Clamped to the
    /// available levels.
    pub fn mip_for_footprint(&self, footprint_px: f32) -> u32 {
        if !footprint_px.is_finite() || footprint_px <= 1.0 {
            return 0;
        }
        let mip = footprint_px.log2().floor();
        let mip = if mip <= 0.0 { 0 } else { mip as u32 };
        mip.min((self.levels.len() - 1) as u32)
    }

    /// Maximum depth over a UV rectangle `[uv_min, uv_max]` (both in
    /// `[0, 1]` space, clamped), sampled at mip `mip` by scanning
    /// every texel the rectangle touches. Scanning all touched
    /// texels (rather than 4 corners) keeps the result conservative
    /// for any rectangle alignment.
    pub fn footprint_max(&self, uv_min: (f32, f32), uv_max: (f32, f32), mip: u32) -> f32 {
        let level = self.level(mip);
        let to_texel = |uv: f32, dim: u32| -> u32 {
            let clamped = if uv.is_finite() { uv.clamp(0.0, 1.0) } else { 0.0 };
            // uv == 1.0 lands on the last texel, not past it.
            ((clamped * dim as f32) as u32).min(dim - 1)
        };
        let x0 = to_texel(uv_min.0.min(uv_max.0), level.width);
        let x1 = to_texel(uv_min.0.max(uv_max.0), level.width);
        let y0 = to_texel(uv_min.1.min(uv_max.1), level.height);
        let y1 = to_texel(uv_min.1.max(uv_max.1), level.height);
        let mut m = 0.0f32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                m = m.max(level.texel(x, y));
            }
        }
        m
    }
}
