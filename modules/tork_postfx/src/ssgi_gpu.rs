//! GPU dispatch plan for the SSGI ray-march port
//! (`gpu/shaders/ssgi_raymarch.glsl` + `ssgi_denoise.glsl`,
//! executed by the RenderingDevice harness).
//!
//! The CPU solver in [`crate::ssgi_solver`] is the ground truth;
//! this module is the layout contract the shader consumes, in the
//! same spirit as `tork_gi::gpu_layout`:
//!
//! - **Camera uniform buffer** (shared with the cascade sample
//!   pass): 4 vec4, 64 bytes — `(position.xyz, near)`,
//!   `(forward.xyz, far)`, `(right.xyz, tan(half_fov))`,
//!   `(up.xyz, aspect)`. The harness rebuilds it per frame from
//!   `RenderSceneData` (cam transform; tan(half_fov) derived from
//!   the projection), and the shader reconstructs world positions
//!   from reverse-Z depth with the pinhole model — no clip-space
//!   convention assumptions.
//! - **Push constants** (64 bytes, see [`SsgiGpuPushConstants`]):
//!   sizes, gather parameters, temporal state. Counts travel as
//!   floats for one `PackedFloat32Array` upload path.
//! - **History**: two half-res RGBA16F textures ping-pong; alpha
//!   stores linear depth for disocclusion rejection. The denoise
//!   pass (bilateral, depth+normal weights, mirroring
//!   [`crate::ssgi_solver::bilateral_denoise`]) reads the raw
//!   accumulated result and writes the GI texture postfx
//!   composites, optionally adding the cascade GI texture when
//!   both GI paths run.
//!
//! Normals: Forward+ provides the normal/roughness buffer
//! (`needs_normal_roughness`); the Mobile renderer does not, so
//! the shader reconstructs normals from depth derivatives when
//! `has_normal_texture` is 0. Both paths are real; derivative
//! normals are faceted at silhouettes, which the bilateral
//! weights already treat as edges.
//!
//! Honest scope: planning/packing only. Dispatch proof level is
//! stated in `docs/gpu-wiring.md`; no GPU run is claimed here.

use crate::ssgi::{SsgiDescriptor, SsgiError, WORKGROUP_SIZE};

/// Camera uniform buffer size in bytes (4 vec4).
pub const CAMERA_UBO_BYTES: usize = 64;
/// SSGI push-constant block size in bytes (4 vec4).
pub const SSGI_PUSH_BYTES: usize = 64;
/// Denoise push-constant block size in bytes (3 vec4).
pub const DENOISE_PUSH_BYTES: usize = 48;

/// One frame's SSGI GPU plan: validated descriptor + camera planes
/// + history state, with dispatch sizing for both passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SsgiGpuPlan {
    pub descriptor: SsgiDescriptor,
    pub camera_near: f32,
    pub camera_far: f32,
    /// Forward+ normal/roughness buffer available this frame.
    pub has_normal_texture: bool,
    /// Scale converting the velocity buffer to pixels for history
    /// reprojection; 0 disables reprojection (depth-rejection
    /// only). The velocity buffer's units are project/renderer
    /// dependent, so the scale is explicit, never assumed.
    pub velocity_scale: f32,
}

impl SsgiGpuPlan {
    pub fn new(
        descriptor: SsgiDescriptor,
        camera_near: f32,
        camera_far: f32,
        has_normal_texture: bool,
        velocity_scale: f32,
    ) -> Result<Self, SsgiError> {
        if !camera_near.is_finite() || camera_near <= 0.0 {
            return Err(SsgiError::InvalidParam {
                field: "camera_near",
                value: camera_near,
            });
        }
        if !camera_far.is_finite() || camera_far <= camera_near {
            return Err(SsgiError::InvalidParam {
                field: "camera_far",
                value: camera_far,
            });
        }
        if !velocity_scale.is_finite() || velocity_scale < 0.0 {
            return Err(SsgiError::InvalidParam {
                field: "velocity_scale",
                value: velocity_scale,
            });
        }
        Ok(Self {
            descriptor,
            camera_near,
            camera_far,
            has_normal_texture,
            velocity_scale,
        })
    }

    /// Trace-target (half-res by default) dimensions.
    pub fn trace_size(&self) -> (u32, u32) {
        self.descriptor.trace_size()
    }

    /// Workgroups for the ray-march dispatch (8x8 tiles).
    pub fn raymarch_groups(&self) -> (u32, u32, u32) {
        self.descriptor.workgroups()
    }

    /// Workgroups for the denoise dispatch (same extent).
    pub fn denoise_groups(&self) -> (u32, u32, u32) {
        let (w, h) = self.trace_size();
        (w.div_ceil(WORKGROUP_SIZE), h.div_ceil(WORKGROUP_SIZE), 1)
    }

    /// History texture bytes (RGBA16F at trace size, one of the
    /// ping-pong pair).
    pub fn history_texture_bytes(&self) -> u64 {
        let (w, h) = self.trace_size();
        w as u64 * h as u64 * 8
    }

    pub fn push_constants(&self) -> SsgiGpuPushConstants {
        let params = &self.descriptor.params;
        let (trace_w, trace_h) = self.trace_size();
        SsgiGpuPushConstants {
            input_size: [
                self.descriptor.target_width as f32,
                self.descriptor.target_height as f32,
            ],
            trace_size: [trace_w as f32, trace_h as f32],
            radius: params.radius,
            thickness: params.thickness,
            intensity: params.intensity,
            temporal_weight: if self.descriptor.reset_history {
                0.0
            } else {
                params.temporal_weight
            },
            rays_per_pixel: params.rays_per_pixel as f32,
            steps_per_ray: params.steps_per_ray as f32,
            frame_index: self.descriptor.frame_index as f32,
            has_normal_texture: if self.has_normal_texture { 1.0 } else { 0.0 },
            camera_near: self.camera_near,
            camera_far: self.camera_far,
            velocity_scale: self.velocity_scale,
            reset_history: if self.descriptor.reset_history {
                1.0
            } else {
                0.0
            },
        }
    }

    pub fn denoise_push_constants(&self, add_strength: f32) -> SsgiDenoisePushConstants {
        let (trace_w, trace_h) = self.trace_size();
        SsgiDenoisePushConstants {
            trace_size: [trace_w as f32, trace_h as f32],
            input_size: [
                self.descriptor.target_width as f32,
                self.descriptor.target_height as f32,
            ],
            radius_px: self.descriptor.params.denoise_radius_px as f32,
            add_strength,
            has_normal_texture: if self.has_normal_texture { 1.0 } else { 0.0 },
            camera_near: self.camera_near,
            camera_far: self.camera_far,
            pad: 0.0,
        }
    }
}

/// Push-constant block for `ssgi_raymarch.glsl`, field order is
/// the shader's `PushConstants` declaration order. All floats:
/// counts are exact below 2^24 and the parameter caps keep them
/// far below that.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct SsgiGpuPushConstants {
    pub input_size: [f32; 2],
    pub trace_size: [f32; 2],
    pub radius: f32,
    pub thickness: f32,
    pub intensity: f32,
    pub temporal_weight: f32,
    pub rays_per_pixel: f32,
    pub steps_per_ray: f32,
    pub frame_index: f32,
    pub has_normal_texture: f32,
    pub camera_near: f32,
    pub camera_far: f32,
    pub velocity_scale: f32,
    pub reset_history: f32,
}

impl SsgiGpuPushConstants {
    pub fn to_bytes(&self) -> [u8; SSGI_PUSH_BYTES] {
        let fields = [
            self.input_size[0],
            self.input_size[1],
            self.trace_size[0],
            self.trace_size[1],
            self.radius,
            self.thickness,
            self.intensity,
            self.temporal_weight,
            self.rays_per_pixel,
            self.steps_per_ray,
            self.frame_index,
            self.has_normal_texture,
            self.camera_near,
            self.camera_far,
            self.velocity_scale,
            self.reset_history,
        ];
        let mut out = [0u8; SSGI_PUSH_BYTES];
        for (i, value) in fields.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }
}

/// Push-constant block for `ssgi_denoise.glsl`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct SsgiDenoisePushConstants {
    pub trace_size: [f32; 2],
    pub input_size: [f32; 2],
    pub radius_px: f32,
    /// Strength of the optional additive GI texture (cascade GI
    /// when both paths run; 0 = SSGI only).
    pub add_strength: f32,
    pub has_normal_texture: f32,
    pub camera_near: f32,
    pub camera_far: f32,
    pub pad: f32,
}

impl SsgiDenoisePushConstants {
    pub fn to_bytes(&self) -> [u8; DENOISE_PUSH_BYTES] {
        let fields = [
            self.trace_size[0],
            self.trace_size[1],
            self.input_size[0],
            self.input_size[1],
            self.radius_px,
            self.add_strength,
            self.has_normal_texture,
            self.camera_near,
            self.camera_far,
            self.pad,
            0.0,
            0.0,
        ];
        let mut out = [0u8; DENOISE_PUSH_BYTES];
        for (i, value) in fields.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        out
    }
}
