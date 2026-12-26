//! tork_gi — global-illumination building blocks for TorkEngine
//! (own Rust implementation, no external crates).
//!
//! Two halves:
//!
//! - **Voxel SDF brick grid** (Brixelizer-style): sphere/box
//!   occluders baked into sparse 8^3 bricks, trilinear SDF and
//!   material sampling, sphere-tracing ray queries, and an SDF
//!   ambient-occlusion estimate. Empty space allocates nothing and
//!   reports the narrow-band width, a conservative distance bound.
//! - **2D radiance cascades**: probe grids whose spacing and ray
//!   count double per level while each level covers the next
//!   distance interval; levels merge top-down through per-ray
//!   transmittance. Sample merged radiance in a direction or mean
//!   irradiance at a point.
//!
//! Honest status: CPU reference implementation. No GPU compute /
//! ray-tracing port yet (same math, queued), cascades are 2D and
//! emissive/background-lit only (no albedo bounce yet), and the
//! brick grid bakes analytic sphere/box occluders (no mesh
//! voxelisation yet). See README.

pub mod brick;
pub mod cascade;
pub mod math;
pub mod occluder;
pub mod trace;

pub use brick::{Brick, BrickGrid, BRICK_EDGE, BRICK_VOXELS};
pub use cascade::{
    ray_direction, CascadeLevel, CascadeOccluder, CascadeSettings, ProbeRay, RadianceCascades,
    Scene2D, Shape2,
};
pub use math::{Vec2, Vec3};
pub use occluder::{scene_sdf, Occluder, OccluderShape};
pub use trace::{ambient_occlusion, ambient_occlusion_default, sphere_trace, RayHit};
