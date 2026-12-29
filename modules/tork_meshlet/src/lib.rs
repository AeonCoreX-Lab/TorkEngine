//! tork_meshlet — meshlet clusters + conservative culling reference.
//!
//! Building uses meshoptimizer (MIT) through the `meshopt` crate
//! (MIT OR Apache-2.0), the same dependency tork_modules already
//! uses for simplification. Culling (frustum sphere + normal cone)
//! is the CPU ground truth a RenderingDevice compute pass will
//! mirror, alongside tork_hiz occlusion.
//!
//! Honest limits: this is cluster building, culling and the
//! cluster-LOD cut contract (screen-error selection with
//! hysteresis over a validated hierarchy; planner error is a
//! documented bound, not a measured simplification). There
//! is no GPU cluster dispatch, no streaming and no software
//! rasteriser here — nothing Nanite-like is claimed. Godot's
//! RenderingDevice owns the Vulkan device and memory; the GPU
//! wiring is queued behind its compute/indirect path.

pub mod cluster;
pub mod cluster_lod;
pub mod cull;

pub use cluster::{build_meshlets, Bounds, BuildError, BuildOptions, MeshletDesc, MeshletSet};
pub use cluster_lod::{
    node_screen_error_px, plan_cluster_hierarchy, select_cluster_cut, validate_hierarchy,
    ClusterCut, ClusterLodError, ClusterLodNode, ClusterLodSelector, ClusterView,
};
pub use cull::{
    cone_backfacing, cull_meshlets, indirect_commands, CullStats, DrawIndexedIndirect, Frustum,
    Plane,
};
