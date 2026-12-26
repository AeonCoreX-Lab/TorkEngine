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
//! built in. Honest status: CPU logic tested; GPU compute shader
//! written but not yet run on a GPU (no GPU in the build
//! environment), so GPU verification is queued, not claimed.

pub mod field;
pub mod pages;

pub use field::{DeformField, DirtyRect, Stamp, StampMode};
pub use pages::{PageCache, Request, TileId};
