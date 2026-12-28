//! tork_meshlet — meshlet clusters + conservative culling reference.
//!
//! Building uses meshoptimizer (MIT) through the `meshopt` crate
//! (MIT OR Apache-2.0), the same dependency tork_modules already
//! uses for simplification. Culling (frustum sphere + normal cone)
//! is the CPU ground truth a RenderingDevice compute pass will
//! mirror, alongside tork_hiz occlusion.
//!
//! Honest limits: this is cluster building and culling only. There
//! is no cluster LOD DAG, no streaming, no software rasteriser and
//! no GPU dispatch here — nothing Nanite-like is claimed. Godot's
//! RenderingDevice owns the Vulkan device and memory; the GPU
//! wiring is queued behind its compute/indirect path.

pub mod cluster;
pub mod cull;

pub use cluster::{build_meshlets, Bounds, BuildError, BuildOptions, MeshletDesc, MeshletSet};
pub use cull::{
    cone_backfacing, cull_meshlets, indirect_commands, CullStats, DrawIndexedIndirect, Frustum,
    Plane,
};
