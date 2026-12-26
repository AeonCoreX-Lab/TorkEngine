//! Screen-space contact shadows: parameters and CPU reference.
//!
//! View-space convention for the reference: camera at the origin,
//! +X right, +Y up, +Z forward into the screen. The depth buffer
//! holds **linear** view depth (the Z distance in world units);
//! `f32::INFINITY` or any non-positive/non-finite value marks
//! background (sky), which never occludes.
//!
//! For each pixel the reference reconstructs the view-space surface
//! point, then marches toward the light in equal steps. At each
//! step the marched point is projected back to the screen and its
//! depth compared with the depth buffer there: if the buffer holds
//! a surface in front of the marched point (within the thickness
//! window), the ray hit geometry and the pixel is shadowed, with a
//! falloff by march distance so contact darkening fades with range.
//!
//! This is the standard screen-space formulation (as in Unreal's
//! contact shadows); it can only occlude with geometry visible on
//! screen, which the README lists as a hard limit.

/// Why contact-shadow parameters or inputs were rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum ContactShadowError {
    /// A parameter was non-finite or outside its valid range.
    InvalidParam { field: &'static str, value: f32 },
    /// Step count was zero or above the sanity cap.
    InvalidStepCount(u32),
    /// Light direction was zero-length or non-finite.
    InvalidLightDirection,
    /// Depth buffer size did not match its dimensions.
    SizeMismatch { expected: usize, actual: usize },
    /// Camera parameters were degenerate.
    InvalidCamera,
}

impl std::fmt::Display for ContactShadowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ContactShadowError::InvalidParam { field, value } => {
                write!(f, "invalid contact-shadow parameter {field}: {value}")
            }
            ContactShadowError::InvalidStepCount(n) => {
                write!(f, "invalid contact-shadow step count: {n}")
            }
            ContactShadowError::InvalidLightDirection => {
                write!(f, "light direction must be finite and non-zero")
            }
            ContactShadowError::SizeMismatch { expected, actual } => {
                write!(f, "depth buffer has {actual} texels, expected {expected}")
            }
            ContactShadowError::InvalidCamera => write!(f, "invalid camera parameters"),
        }
    }
}

impl std::error::Error for ContactShadowError {}

/// Maximum march steps the reference accepts (GPU cost guard).
pub const MAX_STEPS: u32 = 256;

/// Contact-shadow tuning parameters, validated as a whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactShadowParams {
    /// How far toward the light the ray marches, in world units.
    pub max_distance: f32,
    /// March steps over `max_distance`.
    pub step_count: u32,
    /// Depth window behind a sampled surface that still counts as a
    /// hit, in world units. Too thin: light leaks through; too
    /// thick: false shadows from geometry behind the ray.
    pub thickness: f32,
    /// Shadow strength in `[0, 1]`; 1 is fully dark at contact.
    pub intensity: f32,
    /// Depth bias in world units, against self-shadowing acne.
    pub bias: f32,
}

impl Default for ContactShadowParams {
    fn default() -> Self {
        ContactShadowParams {
            max_distance: 1.0,
            step_count: 16,
            thickness: 0.1,
            intensity: 1.0,
            bias: 0.01,
        }
    }
}

impl ContactShadowParams {
    pub fn validate(&self) -> Result<(), ContactShadowError> {
        let check = |field: &'static str, value: f32, ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(ContactShadowError::InvalidParam { field, value })
            }
        };
        check(
            "max_distance",
            self.max_distance,
            self.max_distance.is_finite() && self.max_distance > 0.0,
        )?;
        check(
            "thickness",
            self.thickness,
            self.thickness.is_finite() && self.thickness > 0.0,
        )?;
        check(
            "intensity",
            self.intensity,
            self.intensity.is_finite() && (0.0..=1.0).contains(&self.intensity),
        )?;
        check(
            "bias",
            self.bias,
            self.bias.is_finite() && self.bias >= 0.0,
        )?;
        if self.step_count == 0 || self.step_count > MAX_STEPS {
            return Err(ContactShadowError::InvalidStepCount(self.step_count));
        }
        Ok(())
    }

    /// World-space length of one march step.
    pub fn step_length(&self) -> f32 {
        self.max_distance / self.step_count as f32
    }
}

/// Pinhole camera description for depth reconstruction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraParams {
    /// Vertical field of view in radians, in `(0, PI)`.
    pub fov_y_radians: f32,
    /// Width / height.
    pub aspect: f32,
}

impl CameraParams {
    pub fn new(fov_y_radians: f32, aspect: f32) -> Result<CameraParams, ContactShadowError> {
        let cam = CameraParams {
            fov_y_radians,
            aspect,
        };
        cam.validate()?;
        Ok(cam)
    }

    pub fn validate(&self) -> Result<(), ContactShadowError> {
        if self.fov_y_radians.is_finite()
            && self.fov_y_radians > 0.0
            && self.fov_y_radians < std::f32::consts::PI
            && self.aspect.is_finite()
            && self.aspect > 0.0
        {
            Ok(())
        } else {
            Err(ContactShadowError::InvalidCamera)
        }
    }

    /// tan(fov_y / 2): view-space half-height at depth 1.
    pub fn tan_half_fov_y(&self) -> f32 {
        (self.fov_y_radians * 0.5).tan()
    }

    /// tan(fov_x / 2): view-space half-width at depth 1.
    pub fn tan_half_fov_x(&self) -> f32 {
        self.tan_half_fov_y() * self.aspect
    }

    /// View-space point for pixel `(px, py)` at linear `depth`.
    /// Pixel centres are used; origin is top-left.
    pub fn reconstruct(&self, px: u32, py: u32, width: u32, height: u32, depth: f32) -> [f32; 3] {
        let ndc_x = ((px as f32 + 0.5) / width as f32) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((py as f32 + 0.5) / height as f32) * 2.0;
        [
            ndc_x * self.tan_half_fov_x() * depth,
            ndc_y * self.tan_half_fov_y() * depth,
            depth,
        ]
    }

    /// Project a view-space point to fractional pixel coordinates.
    /// `None` when the point is behind the camera (z <= 0).
    pub fn project(&self, p: [f32; 3], width: u32, height: u32) -> Option<(f32, f32)> {
        if !p[2].is_finite() || p[2] <= 0.0 {
            return None;
        }
        let ndc_x = (p[0] / p[2]) / self.tan_half_fov_x();
        let ndc_y = (p[1] / p[2]) / self.tan_half_fov_y();
        Some((
            (ndc_x * 0.5 + 0.5) * width as f32,
            (0.5 - ndc_y * 0.5) * height as f32,
        ))
    }
}

/// Linear-depth buffer view: row-major, world-unit Z distances.
#[derive(Debug, Clone, Copy)]
pub struct DepthBuffer<'a> {
    pub data: &'a [f32],
    pub width: u32,
    pub height: u32,
}

impl<'a> DepthBuffer<'a> {
    pub fn new(
        data: &'a [f32],
        width: u32,
        height: u32,
    ) -> Result<DepthBuffer<'a>, ContactShadowError> {
        let expected = (width as usize) * (height as usize);
        if width == 0 || height == 0 || data.len() != expected {
            return Err(ContactShadowError::SizeMismatch {
                expected,
                actual: data.len(),
            });
        }
        Ok(DepthBuffer {
            data,
            width,
            height,
        })
    }

    /// Depth at a pixel; background values (non-finite, <= 0) read
    /// back as `f32::INFINITY`.
    pub fn texel(&self, x: u32, y: u32) -> f32 {
        let d = self.data[(y.min(self.height - 1) * self.width + x.min(self.width - 1)) as usize];
        if d.is_finite() && d > 0.0 {
            d
        } else {
            f32::INFINITY
        }
    }
}

fn normalise(dir: [f32; 3]) -> Result<[f32; 3], ContactShadowError> {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if !len.is_finite() || len <= 1e-8 {
        return Err(ContactShadowError::InvalidLightDirection);
    }
    Ok([dir[0] / len, dir[1] / len, dir[2] / len])
}

/// Occlusion for one pixel in `[0, 1]`: 0 = fully lit, 1 = fully
/// shadowed (before `intensity` scaling, which is applied here).
///
/// `light_dir` points **toward** the light in view space. Background
/// pixels (no surface) return 0. A ray that leaves the screen or
/// passes behind the camera stops without a hit — screen-space
/// shadows cannot see off-screen occluders.
pub fn trace_pixel(
    depth: &DepthBuffer,
    camera: &CameraParams,
    params: &ContactShadowParams,
    light_dir: [f32; 3],
    px: u32,
    py: u32,
) -> Result<f32, ContactShadowError> {
    params.validate()?;
    camera.validate()?;
    let dir = normalise(light_dir)?;
    if px >= depth.width || py >= depth.height {
        return Ok(0.0);
    }
    let surface_depth = depth.texel(px, py);
    if !surface_depth.is_finite() {
        return Ok(0.0);
    }
    let origin = camera.reconstruct(px, py, depth.width, depth.height, surface_depth);
    let step = params.step_length();
    for i in 1..=params.step_count {
        let t = step * i as f32;
        let p = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        let (fx, fy) = match camera.project(p, depth.width, depth.height) {
            Some(v) => v,
            None => break, // behind camera: no more information
        };
        if fx < 0.0 || fy < 0.0 || fx >= depth.width as f32 || fy >= depth.height as f32 {
            break; // left the screen: occluder unknown, stay lit
        }
        let sampled = depth.texel(fx as u32, fy as u32);
        // Hit when a surface sits in front of the marched point but
        // within the thickness window behind it.
        if sampled < p[2] - params.bias && sampled > p[2] - params.bias - params.thickness {
            let falloff = 1.0 - (t / params.max_distance);
            return Ok((params.intensity * falloff).clamp(0.0, 1.0));
        }
    }
    Ok(0.0)
}

/// Occlusion for the whole buffer, row-major, values in `[0, 1]`.
pub fn compute_occlusion(
    depth: &DepthBuffer,
    camera: &CameraParams,
    params: &ContactShadowParams,
    light_dir: [f32; 3],
) -> Result<Vec<f32>, ContactShadowError> {
    params.validate()?;
    camera.validate()?;
    normalise(light_dir)?;
    let mut out = Vec::with_capacity(depth.data.len());
    for y in 0..depth.height {
        for x in 0..depth.width {
            out.push(trace_pixel(depth, camera, params, light_dir, x, y)?);
        }
    }
    Ok(out)
}
