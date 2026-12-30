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
//! - **Brixelizer-style two-level radiance-cache GI**
//!   (`brixel_gi`, `radiance_cache`, `screen_probe`,
//!   `irradiance_cache`, `sh`, `brick_map`): previous-frame
//!   radiance injected into a sparse per-brick 4^3 radiance
//!   cache, screen probes (8x8 octahedral) sphere-traced
//!   through the SDF bricks and shaded from that cache, probe
//!   SH emitted into a per-brick L2 irradiance cache with
//!   neighbour propagation and hysteresis, diffuse resolve by
//!   SH convolution plus a mirror-ray specular term. The GI-1.0
//!   two-level structure, own implementation; a runtime tier
//!   beside the cascades, selected via `tork_gpu::GiMode`.
//! - **GPU layout contracts** (`gpu_layout`,
//!   `brixel_gpu_layout`): packed triangle /
//!   brick-atlas / probe / ray buffers and the cascade dispatch
//!   plan the RenderingDevice compute port
//!   (`gpu/shaders/gi_voxelise.glsl`, `gi_probe_classify.glsl`,
//!   `gi_cascade.glsl`, `gi_cascade_sample.glsl`) consumes. Plan
//!   structure mirrors the CPU solver exactly (test-asserted).
//!
//! - **Toroidal clipmap GI** (`clipmap`, `ambient_cube`): the
//!   large-world path after the published daGI design (nested
//!   camera-centred clipmaps, lit-voxel feedback, ambient cubes,
//!   budgeted stochastic refresh; docs/dagi-study.md). CPU
//!   reference; RenderingDevice wiring queued.
//!
//! Honest status: CPU solver + mesh voxelisation are tested
//! references; the GPU port is shader + harness wiring whose
//! proof level (SPIR-V compile / lavapipe dispatch / device) is
//! stated in `docs/gpu-wiring.md`, not claimed here. See README
//! for limits and citations.

pub mod ambient_cube;
pub mod brick;
pub mod clipmap;
pub mod brick_map;
pub mod brixel_gi;
pub mod brixel_gpu_layout;
pub mod cascade;
pub mod cascade3;
pub mod gpu_layout;
pub mod interval;
pub mod irradiance_cache;
pub mod math;
pub mod mesh;
pub mod occluder;
pub mod octa;
pub mod radiance_cache;
pub mod scene3;
pub mod screen_probe;
pub mod sh;
pub mod solver;
pub mod trace;
pub mod voxelise;

pub use ambient_cube::AmbientCube;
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

pub use brick_map::BrickMap;
pub use brixel_gi::{BrixelFrameStats, BrixelGi, BrixelGiError, BrixelGiSettings};
pub use brixel_gpu_layout::{
    pack_caches, BrixelGpuPlan, BrixelPlanError, BRIXEL_CONFIG_VEC4S, CACHE_FIXED_SCALE,
    MAX_PROBE_RAYS, MAX_SCREEN_PROBES, SH_FIXED_SCALE,
};
pub use irradiance_cache::{BrickSh, EmitStats, IrradianceCache};
pub use radiance_cache::{
    InjectStats, RadianceCache, RadianceSample, CACHE_EDGE, CACHE_TEXELS,
};
pub use screen_probe::{
    fill_screen_probes, shade_hit, FillStats, ScreenProbe, ScreenProbeSettings,
    SCREEN_PROBE_OCTA_RES,
};
pub use sh::{sh_basis, ShCoeffs, SH_COEFFS};
pub use clipmap::{ClipmapGi, ClipmapSettings, ClipmapStats};
