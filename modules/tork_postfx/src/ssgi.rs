//! Screen-space global illumination (SSGI): parameters, validation
//! and the dispatch descriptor for the queued GPU pass.
//!
//! Honest scope: there is no SSGI solver in this crate, CPU or GPU.
//! What exists is the contract the GPU pass will consume — every
//! parameter range-checked on the CPU, a `repr(C)` push-constant
//! block, and workgroup counts — so the shader wiring cannot be
//! handed nonsense. The solver itself (ray march over the depth
//! buffer with temporal accumulation and denoising) is queued
//! renderer work; no GPU run is claimed.

/// Why SSGI parameters were rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum SsgiError {
    /// A float parameter was non-finite or out of range.
    InvalidParam { field: &'static str, value: f32 },
    /// A count parameter was zero or above its cap.
    InvalidCount { field: &'static str, value: u32 },
    /// Render target size was zero in some dimension.
    InvalidSize { width: u32, height: u32 },
}

impl std::fmt::Display for SsgiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SsgiError::InvalidParam { field, value } => {
                write!(f, "invalid SSGI parameter {field}: {value}")
            }
            SsgiError::InvalidCount { field, value } => {
                write!(f, "invalid SSGI count {field}: {value}")
            }
            SsgiError::InvalidSize { width, height } => {
                write!(f, "invalid SSGI target size {width}x{height}")
            }
        }
    }
}

impl std::error::Error for SsgiError {}

/// Compute workgroup edge length the SSGI shader will use.
pub const WORKGROUP_SIZE: u32 = 8;
/// Cap on rays per pixel (GPU cost guard).
pub const MAX_RAYS_PER_PIXEL: u32 = 64;
/// Cap on march steps per ray.
pub const MAX_STEPS_PER_RAY: u32 = 128;

/// SSGI tuning parameters, validated as a whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SsgiParams {
    /// Gather radius in world units: how far bounce light is
    /// collected from.
    pub radius: f32,
    /// Rays traced per pixel per frame (temporal accumulation makes
    /// small counts viable).
    pub rays_per_pixel: u32,
    /// Depth-march steps per ray.
    pub steps_per_ray: u32,
    /// Hit thickness window in world units (same role as contact
    /// shadows' thickness).
    pub thickness: f32,
    /// Overall bounce intensity multiplier, `>= 0`.
    pub intensity: f32,
    /// Temporal accumulation weight in `[0, 1)`: fraction of history
    /// kept per frame. 0 = no history, close to 1 = very stable but
    /// slow to react.
    pub temporal_weight: f32,
    /// Denoise blur radius in pixels (0 disables the denoise pass).
    pub denoise_radius_px: u32,
    /// Half-resolution tracing: trace at half res, upsample. The
    /// usual performance/quality trade for SSGI.
    pub half_resolution: bool,
}

impl Default for SsgiParams {
    fn default() -> Self {
        SsgiParams {
            radius: 2.0,
            rays_per_pixel: 4,
            steps_per_ray: 16,
            thickness: 0.2,
            intensity: 1.0,
            temporal_weight: 0.9,
            denoise_radius_px: 4,
            half_resolution: true,
        }
    }
}

impl SsgiParams {
    pub fn validate(&self) -> Result<(), SsgiError> {
        let check = |field: &'static str, value: f32, ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(SsgiError::InvalidParam { field, value })
            }
        };
        check("radius", self.radius, self.radius.is_finite() && self.radius > 0.0)?;
        check(
            "thickness",
            self.thickness,
            self.thickness.is_finite() && self.thickness > 0.0,
        )?;
        check(
            "intensity",
            self.intensity,
            self.intensity.is_finite() && self.intensity >= 0.0,
        )?;
        check(
            "temporal_weight",
            self.temporal_weight,
            self.temporal_weight.is_finite()
                && (0.0..1.0).contains(&self.temporal_weight),
        )?;
        if self.rays_per_pixel == 0 || self.rays_per_pixel > MAX_RAYS_PER_PIXEL {
            return Err(SsgiError::InvalidCount {
                field: "rays_per_pixel",
                value: self.rays_per_pixel,
            });
        }
        if self.steps_per_ray == 0 || self.steps_per_ray > MAX_STEPS_PER_RAY {
            return Err(SsgiError::InvalidCount {
                field: "steps_per_ray",
                value: self.steps_per_ray,
            });
        }
        if self.denoise_radius_px > 32 {
            return Err(SsgiError::InvalidCount {
                field: "denoise_radius_px",
                value: self.denoise_radius_px,
            });
        }
        Ok(())
    }

    /// Trace-target size for a full-res target of `width`x`height`.
    pub fn trace_size(&self, width: u32, height: u32) -> (u32, u32) {
        if self.half_resolution {
            (width.div_ceil(2).max(1), height.div_ceil(2).max(1))
        } else {
            (width.max(1), height.max(1))
        }
    }

    /// Effective frames of history the temporal weight accumulates:
    /// `1 / (1 - w)`. At the default 0.9 that is ~10 frames.
    pub fn history_frames(&self) -> f32 {
        1.0 / (1.0 - self.temporal_weight)
    }
}

/// Push-constant block for the SSGI compute shader, `repr(C)` so it
/// uploads verbatim once the pass is wired.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct SsgiPushConstants {
    pub radius: f32,
    pub thickness: f32,
    pub intensity: f32,
    pub temporal_weight: f32,
    pub rays_per_pixel: u32,
    pub steps_per_ray: u32,
    pub denoise_radius_px: u32,
    pub frame_index: u32,
}

/// One frame's SSGI dispatch: validated params + target geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SsgiDescriptor {
    pub params: SsgiParams,
    pub target_width: u32,
    pub target_height: u32,
    pub frame_index: u32,
    /// True when history must be discarded (camera cut, resize,
    /// first frame). The shader reads it via `temporal_weight`
    /// forced to 0 for that frame.
    pub reset_history: bool,
}

impl SsgiDescriptor {
    pub fn new(
        params: SsgiParams,
        target_width: u32,
        target_height: u32,
        frame_index: u32,
    ) -> Result<SsgiDescriptor, SsgiError> {
        params.validate()?;
        if target_width == 0 || target_height == 0 {
            return Err(SsgiError::InvalidSize {
                width: target_width,
                height: target_height,
            });
        }
        Ok(SsgiDescriptor {
            params,
            target_width,
            target_height,
            frame_index,
            reset_history: frame_index == 0,
        })
    }

    /// Trace-target dimensions (half res when enabled).
    pub fn trace_size(&self) -> (u32, u32) {
        self.params.trace_size(self.target_width, self.target_height)
    }

    /// Compute workgroup counts `(x, y, z)` for the trace dispatch.
    pub fn workgroups(&self) -> (u32, u32, u32) {
        let (w, h) = self.trace_size();
        (
            w.div_ceil(WORKGROUP_SIZE),
            h.div_ceil(WORKGROUP_SIZE),
            1,
        )
    }

    /// Push constants for this frame; history reset zeroes the
    /// temporal weight for exactly one frame.
    pub fn push_constants(&self) -> SsgiPushConstants {
        SsgiPushConstants {
            radius: self.params.radius,
            thickness: self.params.thickness,
            intensity: self.params.intensity,
            temporal_weight: if self.reset_history {
                0.0
            } else {
                self.params.temporal_weight
            },
            rays_per_pixel: self.params.rays_per_pixel,
            steps_per_ray: self.params.steps_per_ray,
            denoise_radius_px: self.params.denoise_radius_px,
            frame_index: self.frame_index,
        }
    }

    /// Total rays this dispatch traces — the headline GPU cost
    /// number for budget checks.
    pub fn total_rays(&self) -> u64 {
        let (w, h) = self.trace_size();
        w as u64 * h as u64 * self.params.rays_per_pixel as u64
    }
}
