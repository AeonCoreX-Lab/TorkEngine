//! tork_gi — global-illumination solver for TorkEngine (own Rust
//! implementation, no external crates).
//!
//! Cooperating parts:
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
//! - **Mesh voxelisation** (`mesh`, `voxelise`): triangle meshes
//!   (BVH closest-point queries, pseudo-normal signed distance)
//!   baked into the same brick grid, so real geometry feeds the
//!   solver alongside analytic occluders.
//! - **GPU layout contract** (`gpu_layout`): packed triangle /
//!   brick-atlas / probe / ray buffers and the cascade dispatch
//!   plan the RenderingDevice compute port
//!   (`gpu/shaders/gi_voxelise.glsl`, `gi_probe_classify.glsl`,
//!   `gi_cascade.glsl`, `gi_cascade_sample.glsl`) consumes. Plan
//!   structure mirrors the CPU solver exactly (test-asserted).
//!
//! Honest status: CPU solver + mesh voxelisation are tested
//! references; the GPU port is shader + harness wiring whose
//! proof level (SPIR-V compile / lavapipe dispatch / device) is
//! stated in `docs/gpu-wiring.md`, not claimed here. See README
//! for limits and citations.

pub mod brick;
pub mod cascade;
pub mod cascade3;
pub mod gpu_layout;
pub mod interval;
pub mod math;
pub mod mesh;
pub mod occluder;
pub mod octa;
pub mod scene3;
pub mod solver;
pub mod trace;
pub mod voxelise;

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

pub use gpu_layout::{
    atlas_shell, pack_brick_grid, pack_triangles, vec4s_to_bytes, CascadeLevelPlan, GpuCascadePlan,
    GpuPlanError, PackedBrickAtlas,
};
pub use mesh::{
    closest_point_triangle, triangle_box_overlap, ClosestHit, MeshError, Triangle, TriangleMesh,
};
pub use voxelise::{
    candidate_bricks, voxelise_mesh, DistanceMode, VoxeliseSettings, VoxeliseStats, VoxelisedMesh,
};
