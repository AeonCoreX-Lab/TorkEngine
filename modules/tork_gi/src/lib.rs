//! tork_gi — global-illumination solver for TorkEngine (own Rust
//! implementation, no external crates).
//!
//! Three cooperating halves:
//!
//! - **Voxel SDF brick grid** (Brixelizer-style): sphere/box
//!   occluders baked into sparse 8^3 bricks, trilinear SDF and
//!   material sampling, sphere-tracing ray queries, and an SDF
//!   ambient-occlusion estimate. Empty space allocates nothing and
//!   reports the narrow-band width, a conservative distance bound.
//! - **2D radiance cascades**: probe grids whose spacing and ray
//!   count double per level while each level covers the next
//!   distance interval; levels merge top-down through per-ray
//!   transmittance. Kept as the flatland reference.
//! - **3D radiance cascades solver**: probe grids in space,
//!   octahedral rays in angle (resolution doubles per level, 4x
//!   rays, half the rays per level overall), exact interval
//!   merging (plain trilinear or the trilinear fix), emissive +
//!   diffuse-bounce shading against an analytic scene or the brick
//!   grid, probe relocation/classification, and a temporal solver
//!   with adaptive hysteresis that iterates multi-bounce feedback
//!   to a measured convergence tolerance.
//!
//! Honest status: CPU reference implementation. No GPU compute /
//! ray-tracing port yet (same math, queued); analytic occluders
//! are spheres/boxes and the brick grid bakes those (no mesh
//! voxelisation yet). See README for limits and citations.

pub mod brick;
pub mod cascade;
pub mod cascade3;
pub mod interval;
pub mod math;
pub mod occluder;
pub mod octa;
pub mod scene3;
pub mod solver;
pub mod trace;

pub use brick::{Brick, BrickGrid, BRICK_EDGE, BRICK_VOXELS};
pub use cascade::{
    ray_direction, CascadeLevel, CascadeOccluder, CascadeSettings, ProbeRay, RadianceCascades,
    Scene2D, Shape2,
};
pub use cascade3::{Cascade3Level, Cascade3Settings, Probe3, RadianceCascades3D};
pub use interval::{MergeMode, RayInterval};
pub use math::{Vec2, Vec3};
pub use occluder::{scene_sdf, Occluder, OccluderShape};
pub use octa::{octa_bilinear, octa_children, octa_decode, octa_direction, octa_encode};
pub use scene3::{IntervalScene, Scene3D, SceneHit};
pub use solver::{ConvergenceReport, GiSolver3D, TemporalSettings, UpdateStats};
pub use trace::{ambient_occlusion, ambient_occlusion_default, sphere_trace, RayHit};
