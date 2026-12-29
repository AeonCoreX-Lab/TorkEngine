//! tork_hiz — Hi-Z occlusion culling for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! TorkEngine has exactly one renderer: Godot's RenderingDevice
//! (Vulkan). This crate is the CPU reference and planning layer for
//! its Hi-Z occlusion pass — the exact algorithms the GPU compute
//! shaders will mirror, written and tested on the CPU first so the
//! GPU wiring has a ground truth to diff against:
//!
//! - [`DepthPyramid`]: hierarchical depth buffer built by max
//!   reduction (each texel stores the farthest depth in its 2x2
//!   footprint). Depth convention: `0.0` = near plane, `1.0` = far
//!   plane, larger = farther (standard, non-reverse-Z).
//! - [`project_aabb`]: world-space AABB -> conservative screen
//!   rectangle + nearest depth, through a column-major view-projection
//!   matrix with Vulkan/Godot clip space (NDC z in `[0, 1]`).
//! - [`is_occluded`]: conservative test of a screen rectangle
//!   against the pyramid. "Conservative" means it may report a
//!   hidden object as visible, never the reverse.
//! - [`VisId`]: visibility-buffer ID packing (instance + triangle)
//!   in 64-bit and 32-bit forms.
//! - [`compact_indirect`]: stream compaction of indexed indirect
//!   draw commands from per-instance visibility results, in the
//!   `VkDrawIndexedIndirectCommand` layout the GPU consumes.
//! - [`cull_instances`]: the full instance-culling pipeline
//!   (frustum AABB + Hi-Z occlusion -> deterministic indirect
//!   compaction) over [`GpuInstance`] records, with tier budgets
//!   ([`CullBudget`]) and the dirty-range upload contract
//!   ([`upload_ranges`]).
//!
//! Honest status: this crate is the CPU reference; the GPU
//! pyramid build is wired in `gpu/tork_gpu_harness.gd`
//! (`hiz_downsample.glsl`, ceiling-division levels and
//! non-finite-depth sanitisation mirroring [`DepthPyramid`]),
//! dispatched every frame and read back with value assertions
//! on Mesa lavapipe in CI (`SIM_SELFTEST`). The instance cull
//! chain (`instance_cull`/`instance_scan`/`instance_compact`/
//! `instance_clear_tail` compute shaders, executed by
//! `gpu/tork_instancing_rd.gd`) mirrors [`cull_instances`] and
//! is readback-asserted against it on lavapipe in CI
//! (`INSTANCING_SELFTEST`). Lavapipe is CPU Vulkan —
//! wiring/data proof, not real-GPU performance proof, and the
//! indirect buffer is not yet consumed by a scene draw in the
//! demo project. See README for limits.
//!
//! ```rust
//! use tork_hiz::{is_occluded, DepthPyramid, ScreenRect};
//!
//! // A wall at depth 0.5 fills the whole 64x64 depth buffer.
//! let depth = vec![0.5f32; 64 * 64];
//! let pyramid = DepthPyramid::build(&depth, 64, 64).unwrap();
//! // An object entirely behind the wall is occluded...
//! let behind = ScreenRect { min_x: 8.0, min_y: 8.0, max_x: 56.0, max_y: 56.0,
//!                           nearest_depth: 0.8, farthest_depth: 0.9 };
//! assert!(is_occluded(&pyramid, &behind, 0.0));
//! // ...one in front of it is not.
//! let front = ScreenRect { nearest_depth: 0.2, ..behind };
//! assert!(!is_occluded(&pyramid, &front, 0.0));
//! ```

#![forbid(unsafe_code)]

pub mod indirect;
pub mod instance;
pub mod projection;
pub mod pyramid;
pub mod visbuffer;

pub use indirect::{compact_indirect, compact_into, visible_indices, DrawIndexedIndirect};
pub use instance::{
    cull_instances, pack_instances, upload_ranges, CullBudget, CullMode, CullOutput, CullParams,
    CullStats, FrustumPlanes, GpuInstance, CULL_WORKGROUP, FLAG_DISABLED, FLAG_NO_CULL,
    FLAG_NO_OCCLUSION, MAX_SHADER_HIZ_LEVELS,
};
pub use projection::{
    is_occluded, is_occluded_capped, project_aabb, Aabb, Mat4, Projection, ScreenRect, Vec3,
};
pub use pyramid::{mip_count, DepthPyramid, PyramidError};
pub use visbuffer::{VisId, BACKGROUND_32, BACKGROUND_64};
