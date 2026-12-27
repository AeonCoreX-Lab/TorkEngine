//! Temporal accumulation / reprojection: TorkEngine's own
//! production temporal-upscale core, plus the math contract the
//! GPU compute shader (`shaders/temporal_upscale.glsl`) implements.
//!
//! This is an own implementation informed by published technique
//! descriptions — no AMD shader or SDK code is copied here:
//!
//! - AMD, *FidelityFX Super Resolution 2.3.3* manual (GPUOpen):
//!   algorithm structure (reconstruct & dilate, depth clip,
//!   reproject & accumulate), motion vectors encoding
//!   current -> previous in screen space, reactive /
//!   transparency masks for content without depth or motion
//!   vectors, Lanczos-2 upsampling, YCoCg neighbourhood bounding
//!   box, Akeley separation for disocclusion, Halton jitter with
//!   `8 * ratio^2` phases.
//!   <https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-temporal/>
//! - AMD, *FidelityFX Super Resolution 3.1.4* manual (GPUOpen):
//!   the FSR 3.1 dispatch inputs this crate's descriptor already
//!   carries (colour, depth, motion vectors, reactive and
//!   transparency masks, jitter, motion-vector scale, exposure).
//!   <https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-interpolation/>
//! - B. Karis, "High-Quality Temporal Supersampling", SIGGRAPH
//!   2014: jittered sampling, history reprojection and
//!   neighbourhood clamping in YCoCg.
//! - M. Salvi, "An Excursion in Temporal Supersampling", GDC
//!   2016: variance clipping (mean +/- gamma * sigma box).
//! - K. Akeley & J. Su, "Minimum Triangle Separation for Correct
//!   Z-Buffer Occlusion", 2006: depth separation as the
//!   disocclusion criterion (here: a relative linear-depth ratio
//!   test, own formulation).
//!
//! What this core does, per output pixel: Lanczos-2 upsample of
//! the jittered render-resolution colour, nearest-depth dilation
//! of depth + motion vectors over the 3x3 neighbourhood,
//! reprojection of the display-resolution history by the motion
//! vector, depth-ratio disocclusion rejection, YCoCg variance
//! clipping of history against the current 3x3 neighbourhood,
//! reactive/transparency-mask suppression of history, and
//! sample-count-weighted accumulation. Manual pre-exposure is
//! normalised out before accumulation so history stays valid
//! across exposure changes.
//!
//! Honest scope: this is **not** AMD's FSR 3.1 algorithm and does
//! not claim its quality. Deliberately absent (see crate README):
//! pixel locks, luminance pyramid / auto-exposure estimation,
//! shading-change detection, RCAS sharpening (separate pass),
//! and the SDK's own multi-pass internal buffers. The AMD SDK
//! dispatch path ([`crate::fsr_sdk`]) remains the queued
//! production route for true FSR 3.1; this core is the own-code
//! path that can run on Godot's RenderingDevice once the
//! compositor harness binds the shader — and the CPU reference
//! that pins the shader's math either way.
//!
//! Backend rule, enforced in code: FSR is the default
//! ([`crate::Backend::default`]); Intel XeSS is opt-in only and
//! never a default, and this FSR-path core refuses a XeSS
//! descriptor outright rather than silently running FSR math
//! under a XeSS label.
//!
//! Conventions (identical in CPU and GLSL):
//! - Pixel centres are at integer coordinates; texel `(i, j)`
//!   centre is `(i, j)`. GPU `texture()` UVs are
//!   `(pos + 0.5) / size`.
//! - Motion vectors point from the current frame to the
//!   previous frame, in render pixels after
//!   `motion_vector_scale` is applied (AMD's convention).
//! - `jitter_offset` is the offset added to the projection, so
//!   scene content moves by `+jitter` render pixels in the
//!   colour buffer; reconstructing an unjittered position `p`
//!   samples the buffer at `p + jitter`.
//! - Motion vectors are assumed jitter-free unless
//!   [`TemporalConfig::motion_vectors_include_jitter`] is set, in
//!   which case the jitter delta is removed before reprojection.
//! - Colour is linear HDR, pre-tonemapping. Negative values are
//!   clamped to zero; non-finite values are rejected on the CPU
//!   and are a contract violation on the GPU.

pub mod accumulator;
pub mod kernel;

pub use accumulator::TemporalAccumulator;

use crate::descriptor::{Backend, CompositorPassDescriptor};
use crate::jitter::phase_count;
use crate::params::ParamError;

/// Linear HDR colour, RGB.
pub type Rgb = [f32; 3];

/// The compute shader implementing this module's math contract.
/// Binding and push-constant layout are documented in the shader
/// header and mirrored by [`TemporalPushConstants`].
pub const TEMPORAL_SHADER_GLSL: &str = include_str!("../../shaders/temporal_upscale.glsl");

/// Tuning that is not already carried by
/// [`CompositorPassDescriptor`] (sizes, jitter, exposure, mask
/// scales, motion-vector scale and depth conventions come from
/// the descriptor each frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalConfig {
    /// Render (input) size in pixels.
    pub input_size: (u32, u32),
    /// Display (output / history) size in pixels.
    pub output_size: (u32, u32),
    /// Cap on accumulated history samples (sample-weighted: a
    /// frame counts for its jittered sample weight, see
    /// `kernel::sample_weight`). The cap bounds ghosting
    /// lifetime: current weight stays above roughly
    /// `kw / (max_history_samples + kw)`. From a descriptor this is the
    /// jitter phase count clamped to `[1, 32]`: accumulating over
    /// roughly one jitter cycle is where extra history stops
    /// adding new sample positions.
    pub max_history_samples: f32,
    /// Variance-clipping box half-width in standard deviations
    /// (Salvi 2016; ~1.0 at native resolution). Default 2.0:
    /// the neighbourhood is render-resolution, coarser than the
    /// display-resolution history it rectifies, so its variance
    /// underestimates legitimate output variation and a native-
    /// resolution gamma clips away reconstructed detail
    /// (measured on the CPU reference's aliasing scenes).
    pub clamp_gamma: f32,
    /// History nearer than this fraction of current linear depth
    /// is fully rejected: the surface that was there occluded
    /// what is visible now (disocclusion).
    pub depth_near_full_reject_ratio: f32,
    /// History nearer than this fraction starts being rejected;
    /// between the two ratios rejection is smooth, so a camera
    /// dolly (same surface, slightly different depth) keeps its
    /// history.
    pub depth_near_start_ratio: f32,
    /// History farther than this multiple of current depth starts
    /// being rejected (weaker than the near side: a foreground
    /// object moving in front legitimately reprojects to a
    /// similar depth, so only gross mismatches are distrusted).
    pub depth_far_start_ratio: f32,
    /// History farther than this multiple is fully rejected.
    pub depth_far_full_reject_ratio: f32,
    /// Set when the velocity buffer's motion vectors include the
    /// camera jitter (the SDK's
    /// `MOTION_VECTORS_JITTER_CANCELLATION` case). The jitter
    /// delta is removed before reprojection.
    pub motion_vectors_include_jitter: bool,
}

impl Default for TemporalConfig {
    fn default() -> Self {
        TemporalConfig {
            input_size: (1280, 720),
            output_size: (1920, 1080),
            max_history_samples: 32.0,
            clamp_gamma: 2.0,
            depth_near_full_reject_ratio: 0.90,
            depth_near_start_ratio: 0.98,
            depth_far_start_ratio: 1.10,
            depth_far_full_reject_ratio: 1.50,
            motion_vectors_include_jitter: false,
        }
    }
}

impl TemporalConfig {
    /// Config for a validated descriptor. The caller validates the
    /// descriptor (`validate` or the DRS `validate_with_scale`
    /// path); this still re-checks backend, geometry and params
    /// because history buffers are sized from it.
    pub fn from_descriptor(
        descriptor: &CompositorPassDescriptor,
    ) -> Result<Self, TemporalError> {
        check_descriptor(descriptor, descriptor.input_size, descriptor.output_size)?;
        let ratio = descriptor.output_size.0 as f32 / descriptor.input_size.0 as f32;
        Ok(TemporalConfig {
            input_size: descriptor.input_size,
            output_size: descriptor.output_size,
            max_history_samples: (phase_count(ratio).min(32).max(1)) as f32,
            ..TemporalConfig::default()
        })
    }

    pub fn validate(&self) -> Result<(), TemporalError> {
        if self.input_size.0 == 0 || self.input_size.1 == 0 {
            return Err(TemporalError::ZeroInputSize);
        }
        if self.output_size.0 == 0 || self.output_size.1 == 0 {
            return Err(TemporalError::ZeroOutputSize);
        }
        if self.input_size.0 > self.output_size.0 || self.input_size.1 > self.output_size.1 {
            return Err(TemporalError::InputExceedsOutput);
        }
        if !self.max_history_samples.is_finite()
            || !(1.0..=128.0).contains(&self.max_history_samples)
        {
            return Err(TemporalError::BadMaxHistorySamples);
        }
        if !self.clamp_gamma.is_finite() || !(0.25..=4.0).contains(&self.clamp_gamma) {
            return Err(TemporalError::BadClampGamma);
        }
        let r = (
            self.depth_near_full_reject_ratio,
            self.depth_near_start_ratio,
            self.depth_far_start_ratio,
            self.depth_far_full_reject_ratio,
        );
        if !(r.0.is_finite()
            && r.1.is_finite()
            && r.2.is_finite()
            && r.3.is_finite()
            && 0.0 < r.0
            && r.0 < r.1
            && r.1 <= 1.0
            && 1.0 <= r.2
            && r.2 < r.3)
        {
            return Err(TemporalError::BadDepthRatios);
        }
        Ok(())
    }

    pub fn input_pixels(&self) -> usize {
        self.input_size.0 as usize * self.input_size.1 as usize
    }

    pub fn output_pixels(&self) -> usize {
        self.output_size.0 as usize * self.output_size.1 as usize
    }
}

/// One frame's render-resolution inputs. Per-frame scalars
/// (jitter, exposure, reset, mask scales, motion-vector scale,
/// depth conventions) come from the [`CompositorPassDescriptor`]
/// passed alongside, so there is exactly one source for them.
#[derive(Debug, Clone, Copy)]
pub struct FrameInput<'a> {
    /// Linear HDR colour, `input_size` texels, row-major.
    pub color: &'a [Rgb],
    /// Device depth in `[0, 1]`, `input_size` texels. Convention
    /// (reverse-Z, infinite far, near/far) from the descriptor.
    pub depth: &'a [f32],
    /// Motion vectors, `input_size` texels, current -> previous,
    /// in whatever units `motion_vector_scale` converts to render
    /// pixels.
    pub motion_vectors: &'a [(f32, f32)],
    /// Optional reactive mask in `[0, 1]`: alpha of content
    /// without depth/motion vectors (particles, transparencies).
    /// Dilated by 3x3 maximum before use, as in FSR's dilated
    /// reactive mask. Callers may cap values near 0.9 to keep a
    /// little temporal smoothing, per AMD's guidance; the core
    /// itself applies the mask exactly as given.
    pub reactive_mask: Option<&'a [f32]>,
    /// Optional transparency-and-composition mask in `[0, 1]`,
    /// combined with the reactive mask after each is scaled by
    /// the descriptor's mask scales.
    pub transparency_mask: Option<&'a [f32]>,
}

impl<'a> FrameInput<'a> {
    pub fn new(
        color: &'a [Rgb],
        depth: &'a [f32],
        motion_vectors: &'a [(f32, f32)],
    ) -> Self {
        FrameInput {
            color,
            depth,
            motion_vectors,
            reactive_mask: None,
            transparency_mask: None,
        }
    }
}

/// Per-frame diagnostics: enough to see history health without
/// reading pixels back.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStats {
    /// Mean current-frame blend weight in `[0, 1]`; 1 means no
    /// history was used anywhere (first frame / reset).
    pub mean_current_weight: f32,
    /// Fraction of output pixels whose history was rejected or
    /// mostly rejected by the depth test (confidence < 0.5).
    pub disoccluded_fraction: f32,
    /// Fraction of output pixels with effective reactivity > 0.5.
    pub reactive_fraction: f32,
    /// Fraction of output pixels that used some history.
    pub history_used_fraction: f32,
    /// True when this frame started from empty history.
    pub history_reset: bool,
}

/// Why a temporal frame was rejected. On error the accumulator's
/// history is left untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalError {
    /// XeSS descriptor handed to the FSR-path core. XeSS is
    /// opt-in only, never a default, and never silently served
    /// by FSR math.
    BackendNotFsr,
    ZeroInputSize,
    ZeroOutputSize,
    InputExceedsOutput,
    /// Descriptor sizes disagree with the accumulator's config;
    /// call `resize` first (which resets history).
    SizeMismatch,
    JitterOutOfRange,
    Params(ParamError),
    BadMaxHistorySamples,
    BadClampGamma,
    BadDepthRatios,
    ColorLengthMismatch,
    DepthLengthMismatch,
    MotionVectorLengthMismatch,
    ReactiveMaskLengthMismatch,
    TransparencyMaskLengthMismatch,
    NonFiniteColor,
    DepthOutOfRange,
    NonFiniteMotionVector,
    MaskOutOfRange,
}

impl From<ParamError> for TemporalError {
    fn from(e: ParamError) -> Self {
        TemporalError::Params(e)
    }
}

/// Shared descriptor checks for config construction and per-frame
/// processing. Ratio-vs-quality-mode is *not* checked here: the
/// DRS path legitimately moves the scale, and the caller owns
/// `validate` / `validate_with_scale`.
pub(crate) fn check_descriptor(
    descriptor: &CompositorPassDescriptor,
    input_size: (u32, u32),
    output_size: (u32, u32),
) -> Result<(), TemporalError> {
    if descriptor.backend != Backend::Fsr31 {
        return Err(TemporalError::BackendNotFsr);
    }
    if descriptor.input_size.0 == 0 || descriptor.input_size.1 == 0 {
        return Err(TemporalError::ZeroInputSize);
    }
    if descriptor.output_size.0 == 0 || descriptor.output_size.1 == 0 {
        return Err(TemporalError::ZeroOutputSize);
    }
    if descriptor.input_size.0 > descriptor.output_size.0
        || descriptor.input_size.1 > descriptor.output_size.1
    {
        return Err(TemporalError::InputExceedsOutput);
    }
    if descriptor.input_size != input_size || descriptor.output_size != output_size {
        return Err(TemporalError::SizeMismatch);
    }
    let (jx, jy) = descriptor.jitter_offset;
    if !(jx.is_finite() && jy.is_finite() && (-0.5..0.5).contains(&jx) && (-0.5..0.5).contains(&jy))
    {
        return Err(TemporalError::JitterOutOfRange);
    }
    descriptor.params.validate()?;
    Ok(())
}

/// Push-constant flags shared with the shader.
pub mod temporal_flags {
    pub const RESET_HISTORY: u32 = 1 << 0;
    pub const DEPTH_INVERTED: u32 = 1 << 1;
    pub const DEPTH_INFINITE_FAR: u32 = 1 << 2;
    pub const MOTION_VECTORS_INCLUDE_JITTER: u32 = 1 << 3;
    pub const HISTORY_VALID: u32 = 1 << 4;
}

/// Push-constant block for `shaders/temporal_upscale.glsl`:
/// 96 bytes, inside Vulkan's guaranteed 128-byte minimum.
/// Field order and offsets are asserted in tests and mirrored
/// in the shader's `layout(push_constant)` block.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalPushConstants {
    pub input_size: [u32; 2],
    pub output_size: [u32; 2],
    pub jitter: [f32; 2],
    pub prev_jitter: [f32; 2],
    pub motion_vector_scale: [f32; 2],
    pub reactive_scale: f32,
    pub transparency_scale: f32,
    /// Pre-exposure divisor; 1.0 when exposure is automatic
    /// (auto-exposure estimation is not part of this core).
    pub exposure: f32,
    pub near: f32,
    pub far: f32,
    pub clamp_gamma: f32,
    pub max_history_samples: f32,
    pub depth_near_full_reject_ratio: f32,
    pub depth_near_start_ratio: f32,
    pub depth_far_start_ratio: f32,
    pub depth_far_full_reject_ratio: f32,
    pub flags: u32,
    pub _pad: [u32; 2],
}

impl TemporalPushConstants {
    pub fn from_frame(
        config: &TemporalConfig,
        descriptor: &CompositorPassDescriptor,
        prev_jitter: (f32, f32),
        history_valid: bool,
    ) -> Self {
        use temporal_flags::*;
        let params = &descriptor.params;
        let mut flags = 0u32;
        if params.reset_history {
            flags |= RESET_HISTORY;
        }
        if params.depth.inverted {
            flags |= DEPTH_INVERTED;
        }
        if params.depth.infinite_far {
            flags |= DEPTH_INFINITE_FAR;
        }
        if config.motion_vectors_include_jitter {
            flags |= MOTION_VECTORS_INCLUDE_JITTER;
        }
        if history_valid {
            flags |= HISTORY_VALID;
        }
        TemporalPushConstants {
            input_size: [config.input_size.0, config.input_size.1],
            output_size: [config.output_size.0, config.output_size.1],
            jitter: [descriptor.jitter_offset.0, descriptor.jitter_offset.1],
            prev_jitter: [prev_jitter.0, prev_jitter.1],
            motion_vector_scale: [
                params.motion_vector_scale.0,
                params.motion_vector_scale.1,
            ],
            reactive_scale: params.reactive_mask_scale,
            transparency_scale: params.transparency_composition_scale,
            exposure: match params.exposure {
                crate::params::Exposure::Auto => 1.0,
                crate::params::Exposure::Manual(v) => v,
            },
            near: params.depth.near,
            far: params.depth.far,
            clamp_gamma: config.clamp_gamma,
            max_history_samples: config.max_history_samples,
            depth_near_full_reject_ratio: config.depth_near_full_reject_ratio,
            depth_near_start_ratio: config.depth_near_start_ratio,
            depth_far_start_ratio: config.depth_far_start_ratio,
            depth_far_full_reject_ratio: config.depth_far_full_reject_ratio,
            flags,
            _pad: [0; 2],
        }
    }

    /// Little-endian byte image for `vkCmdPushConstants` /
    /// Godot RenderingDevice push constants.
    pub fn to_bytes(&self) -> [u8; 96] {
        let mut out = [0u8; 96];
        fn put_u32(out: &mut [u8; 96], offset: usize, v: u32) {
            out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
        }
        fn put_f32(out: &mut [u8; 96], offset: usize, v: f32) {
            put_u32(out, offset, v.to_bits());
        }
        put_u32(&mut out, 0, self.input_size[0]);
        put_u32(&mut out, 4, self.input_size[1]);
        put_u32(&mut out, 8, self.output_size[0]);
        put_u32(&mut out, 12, self.output_size[1]);
        put_f32(&mut out, 16, self.jitter[0]);
        put_f32(&mut out, 20, self.jitter[1]);
        put_f32(&mut out, 24, self.prev_jitter[0]);
        put_f32(&mut out, 28, self.prev_jitter[1]);
        put_f32(&mut out, 32, self.motion_vector_scale[0]);
        put_f32(&mut out, 36, self.motion_vector_scale[1]);
        put_f32(&mut out, 40, self.reactive_scale);
        put_f32(&mut out, 44, self.transparency_scale);
        put_f32(&mut out, 48, self.exposure);
        put_f32(&mut out, 52, self.near);
        put_f32(&mut out, 56, self.far);
        put_f32(&mut out, 60, self.clamp_gamma);
        put_f32(&mut out, 64, self.max_history_samples);
        put_f32(&mut out, 68, self.depth_near_full_reject_ratio);
        put_f32(&mut out, 72, self.depth_near_start_ratio);
        put_f32(&mut out, 76, self.depth_far_start_ratio);
        put_f32(&mut out, 80, self.depth_far_full_reject_ratio);
        put_u32(&mut out, 84, self.flags);
        out
    }
}
