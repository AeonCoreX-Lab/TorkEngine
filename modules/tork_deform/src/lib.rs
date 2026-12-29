//! tork_deform — Runtime Virtual Texturing + render-target
//! deformation for TorkEngine (own Rust implementation).
//!
//! - `field`: deformation grid (height offset + darkening) with
//!   stamps for mud/snow tracks, bullet holes, paint/scorch,
//!   recovery, dirty-rect tracking and bilinear sampling. CPU
//!   reference; `shaders/deform_stamp.glsl` is the same stamp math
//!   as a compute shader for a Godot RenderingDevice storage image.
//! - `pages`: RVT page cache — tile residency in a fixed GPU atlas
//!   with LRU eviction and render-priority ordering.
//!
//! Godot has neither RVT nor runtime terrain/texture deformation
//! built in. Honest status: CPU logic tested; the stamp shader
//! is dispatched by `gpu/tork_gpu_harness.gd` (bounding-box
//! dispatch, stamp queue API) with lavapipe readback assertions
//! in CI (`SIM_SELFTEST`: centre depth/darken land as queued).
//! Lavapipe is CPU Vulkan, not real-GPU visual/performance
//! proof. `shaders/deform_stamp.glsl` here and
//! `gpu/shaders/deform_stamp.glsl` are identical copies; CI
//! fails if they diverge.

pub mod field;
pub mod pages;

pub use field::{DeformField, DirtyRect, Stamp, StampMode};
pub use pages::{PageCache, Request, TileId};
