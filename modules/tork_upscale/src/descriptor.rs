//! The compositor pass descriptor: everything one upscale dispatch
//! needs, plus its mapping onto Godot's `CompositorEffect`.
//!
//! Standing TorkEngine rules encoded here, not just documented:
//! - One renderer only: the pass runs on Godot's RenderingDevice
//!   (Vulkan Forward+/Mobile). There is no second renderer path.
//! - FSR 3.1 (MIT, verified in `docs/licence-audit.md`) is the
//!   default backend.
//! - Intel XeSS (Intel Simplified Software License, binary-only)
//!   is **never** a default: selecting it requires the explicit
//!   `xess_opt_in_acknowledged` flag, and validation rejects the
//!   descriptor without it.

use crate::params::{ParamError, UpscaleParams};
use crate::quality::QualityMode;

/// Upscaling backend for the pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// AMD FidelityFX Super Resolution 3.1 (MIT). The default.
    Fsr31,
    /// Intel XeSS. Binary-only under the Intel Simplified Software
    /// License; opt-in per project, never a default, never
    /// required.
    XeSs,
}

impl Default for Backend {
    fn default() -> Self {
        Backend::Fsr31
    }
}

impl Backend {
    /// Whether this backend may be selected without an explicit
    /// per-project opt-in acknowledgement.
    pub fn allowed_by_default(self) -> bool {
        matches!(self, Backend::Fsr31)
    }

    pub fn name(self) -> &'static str {
        match self {
            Backend::Fsr31 => "fsr_3_1",
            Backend::XeSs => "xess",
        }
    }
}

/// Where in Godot's pipeline the pass runs. Values match
/// `CompositorEffect.EffectCallbackType` in Godot 4.8 exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackStage {
    PreOpaque = 0,
    PostOpaque = 1,
    PostSky = 2,
    PreTransparent = 3,
    PostTransparent = 4,
}

impl CallbackStage {
    /// Integer for `CompositorEffect.effect_callback_type`.
    pub fn godot_value(self) -> i32 {
        self as i32
    }
}

impl Default for CallbackStage {
    /// Upscaling consumes the finished HDR scene (opaque +
    /// transparent) before built-in post-processing: Godot's
    /// post-transparent stage.
    fn default() -> Self {
        CallbackStage::PostTransparent
    }
}

/// One frame's upscale pass, fully described on the CPU before any
/// GPU work is recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositorPassDescriptor {
    pub backend: Backend,
    /// Must be `true` to use a non-default backend (XeSS). This is
    /// the code-level form of the "never a default" rule.
    pub xess_opt_in_acknowledged: bool,
    pub quality: QualityMode,
    /// Render (input) size in pixels.
    pub input_size: (u32, u32),
    /// Display (output) size in pixels.
    pub output_size: (u32, u32),
    /// This frame's jitter offset in render pixels, `[-0.5, 0.5)`.
    pub jitter_offset: (f32, f32),
    pub params: UpscaleParams,
    pub stage: CallbackStage,
    /// Temporal upscaling is meaningless without motion vectors;
    /// validation requires this to be `true`. Maps to
    /// `CompositorEffect.needs_motion_vectors`.
    pub needs_motion_vectors: bool,
    /// Maps to `CompositorEffect.access_resolved_color`.
    pub access_resolved_color: bool,
    /// Maps to `CompositorEffect.access_resolved_depth`.
    pub access_resolved_depth: bool,
}

/// Why a descriptor was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorError {
    /// XeSS selected without the explicit opt-in acknowledgement.
    XeSsWithoutOptIn,
    ZeroInputSize,
    ZeroOutputSize,
    /// Input larger than output on some axis: that is downscaling,
    /// not this pass's job (Native AA is exactly 1:1).
    InputExceedsOutput,
    /// Input/output ratio disagrees with the quality mode by more
    /// than rounding tolerance, and DRS did not explain it (see
    /// `validate_with_scale`).
    RatioMismatch,
    JitterOutOfRange,
    MotionVectorsRequired,
    Params(ParamError),
}

impl From<ParamError> for DescriptorError {
    fn from(e: ParamError) -> Self {
        DescriptorError::Params(e)
    }
}

impl CompositorPassDescriptor {
    /// Descriptor for a quality mode at a display size, FSR 3.1,
    /// post-transparent, motion vectors on. Jitter starts at
    /// (0, 0); feed real offsets from `JitterSequence` per frame.
    pub fn for_quality(quality: QualityMode, output_size: (u32, u32)) -> Self {
        CompositorPassDescriptor {
            backend: Backend::default(),
            xess_opt_in_acknowledged: false,
            quality,
            input_size: quality.render_size(output_size),
            output_size,
            jitter_offset: (0.0, 0.0),
            params: UpscaleParams::default(),
            stage: CallbackStage::default(),
            needs_motion_vectors: true,
            access_resolved_color: true,
            access_resolved_depth: true,
        }
    }

    /// Effective render scale on the x axis.
    pub fn effective_scale(&self) -> f32 {
        if self.output_size.0 == 0 {
            return 0.0;
        }
        self.input_size.0 as f32 / self.output_size.0 as f32
    }

    /// Value for Godot `Viewport.scaling_3d_scale`.
    pub fn godot_scaling_3d_scale(&self) -> f32 {
        self.effective_scale()
    }

    /// Value for Godot `Viewport.fsr_sharpness` /
    /// `rendering/scaling_3d/fsr_sharpness`.
    pub fn godot_fsr_sharpness(&self) -> f32 {
        self.params.sharpness
    }

    /// Validate against the quality mode's nominal scale.
    pub fn validate(&self) -> Result<(), DescriptorError> {
        self.validate_with_scale(self.quality.render_scale())
    }

    /// Validate against an explicit expected scale — the DRS path,
    /// where the controller has moved the scale away from the
    /// quality mode's nominal value on purpose.
    pub fn validate_with_scale(&self, expected_scale: f32) -> Result<(), DescriptorError> {
        if !self.backend.allowed_by_default() && !self.xess_opt_in_acknowledged {
            return Err(DescriptorError::XeSsWithoutOptIn);
        }
        if self.input_size.0 == 0 || self.input_size.1 == 0 {
            return Err(DescriptorError::ZeroInputSize);
        }
        if self.output_size.0 == 0 || self.output_size.1 == 0 {
            return Err(DescriptorError::ZeroOutputSize);
        }
        if self.input_size.0 > self.output_size.0 || self.input_size.1 > self.output_size.1 {
            return Err(DescriptorError::InputExceedsOutput);
        }
        // Rounding to whole pixels moves the effective scale by at
        // most ~1/output per axis; allow that plus a hair.
        let tolerance = 1.5 / self.output_size.0.min(self.output_size.1) as f32 + 0.001;
        let scale_x = self.input_size.0 as f32 / self.output_size.0 as f32;
        let scale_y = self.input_size.1 as f32 / self.output_size.1 as f32;
        if (scale_x - expected_scale).abs() > tolerance
            || (scale_y - expected_scale).abs() > tolerance
        {
            return Err(DescriptorError::RatioMismatch);
        }
        let (jx, jy) = self.jitter_offset;
        if !(jx.is_finite() && jy.is_finite() && (-0.5..0.5).contains(&jx) && (-0.5..0.5).contains(&jy))
        {
            return Err(DescriptorError::JitterOutOfRange);
        }
        if !self.needs_motion_vectors {
            return Err(DescriptorError::MotionVectorsRequired);
        }
        self.params.validate()?;
        Ok(())
    }

    /// Push-constant block shared with the compute shader in
    /// `examples/fsr_compositor/shaders/fsr_compositor.glsl`.
    /// Layout (16 x f32 = 64 bytes, std430-compatible scalars):
    ///
    /// ```text
    ///  0 input_width    1 input_height   2 output_width  3 output_height
    ///  4 jitter_x       5 jitter_y       6 sharpness     7 reactive_scale
    ///  8 exposure       9 mv_scale_x    10 mv_scale_y   11 transparency_scale
    /// 12 near          13 far           14 fov_y_deg    15 flags (bit0 reset,
    ///                                                        bit1 inverted depth)
    /// ```
    pub fn push_constants(&self) -> [f32; 16] {
        let mut flags = 0.0f32;
        if self.params.reset_history {
            flags += 1.0;
        }
        if self.params.depth.inverted {
            flags += 2.0;
        }
        [
            self.input_size.0 as f32,
            self.input_size.1 as f32,
            self.output_size.0 as f32,
            self.output_size.1 as f32,
            self.jitter_offset.0,
            self.jitter_offset.1,
            self.params.sharpness,
            self.params.reactive_mask_scale,
            self.params.exposure.value(),
            self.params.motion_vector_scale.0,
            self.params.motion_vector_scale.1,
            self.params.transparency_composition_scale,
            self.params.depth.near,
            if self.params.depth.infinite_far {
                f32::INFINITY
            } else {
                self.params.depth.far
            },
            self.params.camera_fov_y_degrees,
            flags,
        ]
    }
}
