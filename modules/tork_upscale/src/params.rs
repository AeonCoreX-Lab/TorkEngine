//! Upscaler dispatch parameters and their validation.
//!
//! Field set mirrors what an FSR 3.1 upscale dispatch consumes
//! (colour, depth, motion vectors, reactive/transparency masks,
//! exposure, jitter, camera planes). Validation is strict and
//! total: a bad parameter is an error here, on the CPU, instead of
//! a silently wrong image on the GPU.

/// Exposure source for the dispatch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Exposure {
    /// Upscaler estimates exposure from the colour buffer.
    Auto,
    /// Fixed exposure value (pre-exposure multiplier), must be
    /// finite and positive.
    Manual(f32),
}

impl Exposure {
    /// Value written into push constants; 0.0 means auto.
    pub fn value(self) -> f32 {
        match self {
            Exposure::Auto => 0.0,
            Exposure::Manual(v) => v,
        }
    }
}

/// Depth-buffer conventions the dispatch must be told about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthConfig {
    /// Reverse-Z depth (near = 1, far = 0). Godot's Forward+
    /// renderer uses reverse-Z.
    pub inverted: bool,
    /// Infinite far plane (projection with no far distance).
    pub infinite_far: bool,
    /// Camera near plane distance, finite and positive.
    pub near: f32,
    /// Camera far plane distance; must exceed `near` unless
    /// `infinite_far` is set, in which case it is ignored.
    pub far: f32,
}

impl Default for DepthConfig {
    fn default() -> Self {
        DepthConfig {
            inverted: true,
            infinite_far: false,
            near: 0.05,
            far: 4000.0,
        }
    }
}

/// Per-dispatch parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UpscaleParams {
    /// RCAS sharpening strength in `[0, 1]`; 0 disables sharpening.
    /// (Godot's own `fsr_sharpness` project setting defaults to 0.2
    /// on the same scale.)
    pub sharpness: f32,
    /// Reactive-mask influence in `[0, 1]`: how strongly reactive
    /// pixels (particles, transparencies, disocclusions) suppress
    /// temporal accumulation.
    pub reactive_mask_scale: f32,
    /// Transparency-and-composition mask influence in `[0, 1]`.
    pub transparency_composition_scale: f32,
    pub exposure: Exposure,
    /// Motion-vector scale converting the velocity buffer's units
    /// to render pixels. Godot's velocity buffer stores NDC-space
    /// motion, so this is typically `(render_width, render_height)`
    /// up to sign; the caller owns the convention, we only require
    /// finite non-zero components.
    pub motion_vector_scale: (f32, f32),
    pub depth: DepthConfig,
    /// Vertical field of view in degrees, in `(0, 180)`.
    pub camera_fov_y_degrees: f32,
    /// Reset temporal history this frame (camera cut, resize,
    /// quality-mode change).
    pub reset_history: bool,
}

impl Default for UpscaleParams {
    fn default() -> Self {
        UpscaleParams {
            sharpness: 0.2,
            reactive_mask_scale: 1.0,
            transparency_composition_scale: 1.0,
            exposure: Exposure::Auto,
            motion_vector_scale: (1.0, 1.0),
            depth: DepthConfig::default(),
            camera_fov_y_degrees: 75.0,
            reset_history: false,
        }
    }
}

/// Why a parameter set was rejected. One variant per field so the
/// caller can point at the exact inspector property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamError {
    SharpnessOutOfRange,
    ReactiveMaskScaleOutOfRange,
    TransparencyScaleOutOfRange,
    BadExposure,
    BadMotionVectorScale,
    BadNearPlane,
    BadFarPlane,
    BadFieldOfView,
}

fn unit_interval(v: f32) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}

impl UpscaleParams {
    pub fn validate(&self) -> Result<(), ParamError> {
        if !unit_interval(self.sharpness) {
            return Err(ParamError::SharpnessOutOfRange);
        }
        if !unit_interval(self.reactive_mask_scale) {
            return Err(ParamError::ReactiveMaskScaleOutOfRange);
        }
        if !unit_interval(self.transparency_composition_scale) {
            return Err(ParamError::TransparencyScaleOutOfRange);
        }
        if let Exposure::Manual(v) = self.exposure {
            if !v.is_finite() || v <= 0.0 {
                return Err(ParamError::BadExposure);
            }
        }
        let (mx, my) = self.motion_vector_scale;
        if !(mx.is_finite() && my.is_finite() && mx != 0.0 && my != 0.0) {
            return Err(ParamError::BadMotionVectorScale);
        }
        if !self.depth.near.is_finite() || self.depth.near <= 0.0 {
            return Err(ParamError::BadNearPlane);
        }
        if !self.depth.infinite_far
            && (!self.depth.far.is_finite() || self.depth.far <= self.depth.near)
        {
            return Err(ParamError::BadFarPlane);
        }
        if !self.camera_fov_y_degrees.is_finite()
            || self.camera_fov_y_degrees <= 0.0
            || self.camera_fov_y_degrees >= 180.0
        {
            return Err(ParamError::BadFieldOfView);
        }
        Ok(())
    }
}
