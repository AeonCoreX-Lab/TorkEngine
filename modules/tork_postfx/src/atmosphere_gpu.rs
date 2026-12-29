//! GPU dispatch contract for `gpu/shaders/atmosphere_sky.glsl`.
//!
//! One shader, four modes (push-constant selected), dispatched
//! by `gpu/tork_gpu_harness.gd` in LUT dependency order with a
//! barrier between each build:
//!
//! ```text
//! mode 0  transmittance LUT   -> work image
//! mode 3  multi-scatter LUT   -> work image (reads transmittance)
//! mode 1  sky-view LUT        -> work image (reads both LUTs)
//! mode 2  apply aerial + sky + sun disc to a frame
//!         (reads scene colour, linear depth km, sky-view,
//!          transmittance, multi-scatter)
//! ```
//!
//! Bindings: 0 scene colour, 1 sky-view, 2 linear depth,
//! 3 work image (rgba16f), 4 transmittance, 5 multi-scatter.
//! Unused bindings still need a dummy texture bound (the
//! harness binds the transmittance LUT as its own dummy before
//! it exists via a 1x1 placeholder).
//!
//! Frame compositing (the harness post-opaque callback): the
//! resolved Godot depth is reverse-Z raw (1 = near, 0 = far /
//! cleared sky), so `gpu/shaders/linear_depth.glsl` converts
//! it to the apply mode's input — ray distance in km, 0 = sky
//! sentinel — then mode 2 writes a work texture and the blit
//! pass copies it back into the colour buffer. The conversion
//! math below is the CPU reference the shader mirrors and the
//! lavapipe self-test asserts (raw -> km, sky sentinel, ray
//! length factor off-axis).
//!
//! Earth parameters are compiled into the shader and match
//! `AtmosphereParams::default`; sun direction, camera altitude
//! and sun intensity are push constants. Non-Earth parameter
//! sets stay CPU-only until a uniform block replaces the
//! shader constants — stated, not hidden.
//!
//! March step counts are part of the parity contract:
//! transmittance 40, multi-scatter directional integral
//! 64 directions x 12 march steps, sky-view 32, apply 16 —
//! the CPU fixture in `tests/atmosphere_gpu_parity.rs` builds
//! with the same numbers and locks the texel values the
//! lavapipe self-test asserts.

/// Shader march step counts (parity contract, see module docs).
pub const TRANSMITTANCE_STEPS: usize = 40;
pub const MULTI_SCATTER_DIRECTIONS: usize = 64;
pub const MULTI_SCATTER_MARCH_STEPS: usize = 12;
pub const SKY_VIEW_STEPS: usize = 32;
pub const APPLY_STEPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtmosphereMode {
    Transmittance,
    SkyView,
    Apply,
    MultiScatter,
}

impl AtmosphereMode {
    pub fn as_f32(&self) -> f32 {
        match self {
            AtmosphereMode::Transmittance => 0.0,
            AtmosphereMode::SkyView => 1.0,
            AtmosphereMode::Apply => 2.0,
            AtmosphereMode::MultiScatter => 3.0,
        }
    }
}

/// Push-constant block: 24 f32 / 96 bytes, std430 layout
/// mirroring the GLSL `PushConstants` struct field for field.
#[derive(Clone, Copy, Debug)]
pub struct AtmospherePush {
    /// Output size in texels.
    pub size: [u32; 2],
    pub mode: AtmosphereMode,
    pub camera_alt_km: f32,
    /// Normalised, y-up.
    pub sun_dir: [f32; 3],
    pub sun_intensity: f32,
    /// Mode 2 camera basis rows + pinhole parameters.
    pub cam_right: [f32; 3],
    pub tan_half_fov: f32,
    pub cam_up: [f32; 3],
    pub aspect: f32,
    pub cam_forward: [f32; 3],
    /// Mode 2 march steps; 0 in the packed block means the
    /// parity default ([`APPLY_STEPS`]) in the shader, so old
    /// fixtures keep their values. Tier budgets set 8/12/16.
    pub apply_steps: u32,
}

impl AtmospherePush {
    pub fn lut(
        size: [u32; 2],
        mode: AtmosphereMode,
        camera_alt_km: f32,
        sun_dir: [f32; 3],
    ) -> Self {
        Self {
            size,
            mode,
            camera_alt_km,
            sun_dir,
            sun_intensity: 10.0,
            cam_right: [1.0, 0.0, 0.0],
            tan_half_fov: 0.7673,
            cam_up: [0.0, 1.0, 0.0],
            aspect: 1.0,
            cam_forward: [0.0, 0.0, -1.0],
            apply_steps: APPLY_STEPS as u32,
        }
    }

    /// Serialise to the 96-byte push block (little-endian f32).
    /// Field order: size.xy, mode, camera_alt_km, sun_dir.xyz,
    /// sun_intensity, multi_scatter.xyz (legacy, zero — the
    /// multi-scatter LUT texture replaced the constant),
    /// apply_steps, cam_right.xyz, tan_half_fov, cam_up.xyz, aspect,
    /// cam_forward.xyz, pad.
    pub fn pack(&self) -> [u8; 96] {
        let values: [f32; 24] = [
            self.size[0] as f32,
            self.size[1] as f32,
            self.mode.as_f32(),
            self.camera_alt_km,
            self.sun_dir[0],
            self.sun_dir[1],
            self.sun_dir[2],
            self.sun_intensity,
            0.0,
            0.0,
            0.0,
            self.apply_steps as f32,
            self.cam_right[0],
            self.cam_right[1],
            self.cam_right[2],
            self.tan_half_fov,
            self.cam_up[0],
            self.cam_up[1],
            self.cam_up[2],
            self.aspect,
            self.cam_forward[0],
            self.cam_forward[1],
            self.cam_forward[2],
            0.0,
        ];
        let mut out = [0u8; 96];
        for (i, value) in values.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }

    /// Workgroups for the 8x8 local size, ceiling division.
    pub fn dispatch_groups(&self) -> [u32; 2] {
        [self.size[0].div_ceil(8), self.size[1].div_ceil(8)]
    }
}

/// LUT sizes for a quality tier: (transmittance, multi-scatter,
/// sky-view). Mirrors `AtmosphereQuality::lut_sizes`.
pub fn lut_sizes(quality: crate::atmosphere::AtmosphereQuality) -> ([u32; 2], [u32; 2], [u32; 2]) {
    let (tw, th, mw, mh, sw, sh) = quality.lut_sizes();
    (
        [tw as u32, th as u32],
        [mw as u32, mh as u32],
        [sw as u32, sh as u32],
    )
}

/// Raw reverse-Z depth at or below this is the cleared-sky
/// sentinel (geometry that close to the far plane is
/// indistinguishable from sky and composites as sky).
pub const SKY_RAW_EPSILON: f32 = 1e-6;

#[derive(Debug, Clone, PartialEq)]
pub enum AtmosphereFrameError {
    InvalidCamera { near: f32, far: f32 },
    InvalidSize { width: u32, height: u32 },
    InvalidSteps { steps: u32 },
}

impl std::fmt::Display for AtmosphereFrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AtmosphereFrameError::InvalidCamera { near, far } => {
                write!(f, "invalid camera near/far {near}/{far}")
            }
            AtmosphereFrameError::InvalidSize { width, height } => {
                write!(f, "invalid frame size {width}x{height}")
            }
            AtmosphereFrameError::InvalidSteps { steps } => {
                write!(f, "invalid apply step count {steps}")
            }
        }
    }
}
impl std::error::Error for AtmosphereFrameError {}

fn check_camera(near: f32, far: f32) -> Result<(), AtmosphereFrameError> {
    if near.is_finite() && far.is_finite() && near > 0.0 && far > near {
        Ok(())
    } else {
        Err(AtmosphereFrameError::InvalidCamera { near, far })
    }
}

/// Linear view depth (metres, forward distance) from Godot
/// reverse-Z raw depth. `None` = sky (cleared / far sentinel)
/// or non-finite raw. Same formula as the SSGI/GI shaders:
/// `depth = near*far / (near + raw*(far-near))` — algebraically
/// the SSGI/GI shaders' `z = 1 - raw` form, but without the
/// catastrophic cancellation that form suffers at far depths
/// (raw ~1e-5, f32 grid near 1.0 is ~6e-8: percent-level
/// depth error at 10 km). The linear-depth shader uses this
/// stable form; the parity fixture locks it.
pub fn reverse_z_to_linear_m(raw: f32, near: f32, far: f32) -> Option<f32> {
    if !raw.is_finite() || raw <= SKY_RAW_EPSILON {
        return None;
    }
    let denom = (near + raw.clamp(0.0, 1.0) * (far - near)).max(1e-6);
    Some((near * far / denom).clamp(near, far))
}

/// Inverse of [`reverse_z_to_linear_m`] for fixtures/tests:
/// raw reverse-Z value for a forward depth in metres.
pub fn linear_m_to_reverse_z(depth_m: f32, near: f32, far: f32) -> f32 {
    let d = depth_m.clamp(near, far);
    ((near * far / d - near) / (far - near)).clamp(0.0, 1.0)
}

/// Apply-mode depth input for one pixel: ray distance in km
/// (forward depth stretched by the pinhole ray factor
/// `sqrt(1 + (ndc.x*aspect*tan)^2 + (ndc.y*tan)^2)`), or the
/// 0 sky sentinel. `ndc` is x right / y up in [-1, 1].
pub fn ray_distance_km(
    raw: f32,
    near: f32,
    far: f32,
    ndc: [f32; 2],
    aspect: f32,
    tan_half_fov: f32,
) -> f32 {
    match reverse_z_to_linear_m(raw, near, far) {
        None => 0.0,
        Some(depth_m) => {
            let x = ndc[0] * aspect * tan_half_fov;
            let y = ndc[1] * tan_half_fov;
            depth_m * (1.0 + x * x + y * y).sqrt() / 1000.0
        }
    }
}

/// Push-constant block for `gpu/shaders/linear_depth.glsl`:
/// 8 f32 / 32 bytes, mirroring the GLSL struct field for field.
#[derive(Clone, Copy, Debug)]
pub struct LinearDepthPush {
    pub size: [u32; 2],
    pub near: f32,
    pub far: f32,
    pub tan_half_fov: f32,
    pub aspect: f32,
}

impl LinearDepthPush {
    pub fn pack(&self) -> [u8; 32] {
        let values: [f32; 8] = [
            self.size[0] as f32,
            self.size[1] as f32,
            self.near,
            self.far,
            self.tan_half_fov,
            self.aspect,
            SKY_RAW_EPSILON,
            0.0,
        ];
        let mut out = [0u8; 32];
        for (i, value) in values.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }

    pub fn dispatch_groups(&self) -> [u32; 2] {
        [self.size[0].div_ceil(8), self.size[1].div_ceil(8)]
    }
}

/// Composite cost tier: the apply march is the per-frame cost,
/// so mobile marches fewer steps over budget LUTs; the LUT
/// builds themselves stay parameter-change work at every tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositeTier {
    Mobile,
    Balanced,
    Desktop,
}

impl CompositeTier {
    pub fn apply_steps(&self) -> u32 {
        match self {
            CompositeTier::Mobile => 8,
            CompositeTier::Balanced => 12,
            CompositeTier::Desktop => APPLY_STEPS as u32,
        }
    }

    pub fn quality(&self) -> crate::atmosphere::AtmosphereQuality {
        match self {
            CompositeTier::Mobile | CompositeTier::Balanced => {
                crate::atmosphere::AtmosphereQuality::Budget
            }
            CompositeTier::Desktop => crate::atmosphere::AtmosphereQuality::Full,
        }
    }
}

/// Per-frame composite plan: dispatch groups and the two
/// full-res intermediates (r32f linear depth + rgba16f work).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompositePlan {
    pub apply_steps: u32,
    pub groups: [u32; 2],
    pub linear_depth_bytes: u64,
    pub work_bytes: u64,
}

pub fn composite_plan(
    width: u32,
    height: u32,
    tier: CompositeTier,
) -> Result<CompositePlan, AtmosphereFrameError> {
    if width == 0 || height == 0 {
        return Err(AtmosphereFrameError::InvalidSize { width, height });
    }
    let pixels = width as u64 * height as u64;
    Ok(CompositePlan {
        apply_steps: tier.apply_steps(),
        groups: [width.div_ceil(8), height.div_ceil(8)],
        linear_depth_bytes: pixels * 4,
        work_bytes: pixels * 8,
    })
}

/// Validate an explicit apply step count (editor/harness
/// override): the shader clamps to 1..=64, the contract
/// refuses nonsense instead of silently marching it.
pub fn check_apply_steps(steps: u32) -> Result<u32, AtmosphereFrameError> {
    if (1..=64).contains(&steps) {
        Ok(steps)
    } else {
        Err(AtmosphereFrameError::InvalidSteps { steps })
    }
}

/// Validate camera near/far for the conversion pass.
pub fn check_frame_camera(near: f32, far: f32) -> Result<(), AtmosphereFrameError> {
    check_camera(near, far)
}
