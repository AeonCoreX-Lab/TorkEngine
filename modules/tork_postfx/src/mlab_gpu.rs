//! GPU dispatch contract for `gpu/shaders/mlab_oit.glsl` —
//! the moment-based OIT tier of [`crate::mlab`] on Godot's
//! RenderingDevice (the one renderer; no second path).
//!
//! One compute shader, four modes (push-constant selected),
//! dispatched by `gpu/tork_gpu_harness.gd` with a barrier
//! between each, in the post-opaque callback after the
//! atmosphere composite and before postfx/FSR:
//!
//! ```text
//! mode 0  clear      zero moments (6 f32/px) + accum (3 f32/px)
//! mode 1  accumulate one invocation per registered fragment:
//!                    atomicAdd absorbance power moments
//! mode 2  resolve    one invocation per fragment: reconstruct
//!                    transmittance in front of it from the
//!                    moments, atomicAdd colour*alpha*t
//! mode 3  composite  per frame pixel: background*exp(-b0)
//!                    + accum -> work image (blit back to colour)
//! ```
//!
//! Fragments are *registered* screen-space records
//! (`register_mlab_fragments` in the harness): pixel x/y,
//! view depth (m), alpha, unpremultiplied colour — 8 f32 /
//! 32 bytes each. The tier is optional and off by default;
//! sorted alpha stays the baseline. A game enabling MLAB
//! must not also draw the same transparents through the
//! sorted path, or they composite twice — stated in the
//! harness export docs, not hidden.
//!
//! Cost honesty: moments + accum are 36 bytes/pixel of SSBO
//! (1080p = ~75 MB) plus four dispatches. That is why the
//! tier is off by default, fragment-capped per quality tier,
//! and the editor shows the 1080p buffer cost before enabling.
//! Moments/accum accumulate as fixed-point int32 atomics
//! (scale 2^20): core Vulkan on every tier (float atomics
//! need an extension not every mobile GPU exposes), exact
//! order-independent sums, 9.5e-7 quantisation (2^16 was
//! measured too coarse: Hankel amplification self-occluded
//! layers in lavapipe readback). The lavapipe
//! self-test asserts shuffled fragments composite identically
//! and readback matches the CPU reference to tolerance.
//!
//! The shader reconstruction mirrors [`crate::mlab`]: 3-point
//! Gaussian quadrature from the six moments, degrading to 2-
//! then 1-point when the Hankel system is singular, computed
//! in f32 on GPU vs f64 on CPU (tolerance covers the gap).

use crate::mlab::{Fragment, MlabError, MlabParams, MOMENT_COUNT};

/// Bytes per registered fragment record (8 f32).
pub const FRAGMENT_RECORD_BYTES: usize = 32;
/// Moment + accum SSBO bytes per frame pixel (9 f32).
pub const BUFFER_BYTES_PER_PIXEL: u64 = (MOMENT_COUNT as u64 + 3) * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MlabMode {
    Clear,
    Accumulate,
    Resolve,
    Composite,
}

impl MlabMode {
    pub fn as_f32(&self) -> f32 {
        match self {
            MlabMode::Clear => 0.0,
            MlabMode::Accumulate => 1.0,
            MlabMode::Resolve => 2.0,
            MlabMode::Composite => 3.0,
        }
    }
}

/// Push-constant block: 8 f32 / 32 bytes, mirroring the GLSL
/// `PushConstants` struct field for field.
#[derive(Clone, Copy, Debug)]
pub struct MlabPush {
    /// Frame size in pixels.
    pub size: [u32; 2],
    pub mode: MlabMode,
    pub fragment_count: u32,
    pub near: f32,
    pub far: f32,
    pub overestimation: f32,
}

impl MlabPush {
    pub fn pack(&self) -> [u8; 32] {
        let values: [f32; 8] = [
            self.size[0] as f32,
            self.size[1] as f32,
            self.mode.as_f32(),
            self.fragment_count as f32,
            self.near,
            self.far,
            self.overestimation,
            0.0,
        ];
        let mut out = [0u8; 32];
        for (i, value) in values.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }

    /// Workgroups: the shader is 64-wide 1D for every mode —
    /// flattened pixels for clear/composite, fragments for
    /// accumulate/resolve.
    pub fn dispatch_groups(&self) -> [u32; 2] {
        let count = match self.mode {
            MlabMode::Clear | MlabMode::Composite => self.size[0].saturating_mul(self.size[1]),
            MlabMode::Accumulate | MlabMode::Resolve => self.fragment_count,
        };
        [count.div_ceil(64).max(1), 1]
    }
}

/// Pack located fragments into the SSBO record layout
/// (x, y, depth, alpha, r, g, b, pad — little-endian f32).
/// Non-finite depth/alpha/colour or alpha <= 0 fragments are
/// refused, never silently dropped: a corrupt record would
/// poison a pixel's moments for the whole frame.
pub fn pack_fragments(fragments: &[(u32, u32, Fragment)]) -> Result<Vec<u8>, MlabError> {
    let mut out = Vec::with_capacity(fragments.len() * FRAGMENT_RECORD_BYTES);
    for &(x, y, f) in fragments {
        let valid = f.depth.is_finite()
            && f.depth > 0.0
            && f.alpha.is_finite()
            && f.alpha > 0.0
            && f.color.iter().all(|c| c.is_finite());
        if !valid {
            return Err(MlabError::InvalidParam {
                field: "fragment",
                value: f.depth,
            });
        }
        let record: [f32; 8] = [
            x as f32, y as f32, f.depth, f.alpha, f.color[0], f.color[1], f.color[2], 0.0,
        ];
        for value in record {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(out)
}

/// Fragment cap per quality tier. The cap is the mobile
/// budget lever: moments are full-res by construction (a
/// half-res moment bin would over-add resolved colour to
/// every covered pixel), so phones bound fragment count and
/// render scale instead. MLAB stays off by default at every
/// tier; the cap only bounds an explicit opt-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MlabTier {
    Mobile,
    Balanced,
    Desktop,
}

impl MlabTier {
    pub fn max_fragments(&self) -> u32 {
        match self {
            MlabTier::Mobile => 65_536,
            MlabTier::Balanced => 262_144,
            MlabTier::Desktop => 1_048_576,
        }
    }
}

/// Per-frame GPU plan: buffer sizes and dispatch groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MlabGpuPlan {
    pub moment_bytes: u64,
    pub accum_bytes: u64,
    pub fragment_capacity_bytes: u64,
    /// 64-wide groups over flattened pixels (clear/composite).
    pub pixel_groups: [u32; 2],
    pub fragment_groups: [u32; 2],
    /// True when the registered count exceeded the cap and
    /// the excess must be reported, not silently dropped.
    pub overflow: bool,
}

pub fn gpu_plan(
    params: &MlabParams,
    width: u32,
    height: u32,
    fragment_count: u32,
    max_fragments: u32,
) -> Result<MlabGpuPlan, MlabError> {
    params.validate()?;
    if width == 0 || height == 0 {
        return Err(MlabError::InvalidSize { width, height });
    }
    if max_fragments == 0 {
        return Err(MlabError::InvalidParam {
            field: "max_fragments",
            value: 0.0,
        });
    }
    let pixels = width as u64 * height as u64;
    let capped = fragment_count.min(max_fragments);
    Ok(MlabGpuPlan {
        moment_bytes: pixels * MOMENT_COUNT as u64 * 4,
        accum_bytes: pixels * 3 * 4,
        fragment_capacity_bytes: max_fragments as u64 * FRAGMENT_RECORD_BYTES as u64,
        pixel_groups: [(width as u64 * height as u64).div_ceil(64).max(1) as u32, 1],
        fragment_groups: [capped.div_ceil(64).max(1), 1],
        overflow: fragment_count > max_fragments,
    })
}
