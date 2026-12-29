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
        }
    }

    /// Serialise to the 96-byte push block (little-endian f32).
    /// Field order: size.xy, mode, camera_alt_km, sun_dir.xyz,
    /// sun_intensity, multi_scatter.xyz (legacy, zero — the
    /// multi-scatter LUT texture replaced the constant),
    /// pad, cam_right.xyz, tan_half_fov, cam_up.xyz, aspect,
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
            0.0,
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
