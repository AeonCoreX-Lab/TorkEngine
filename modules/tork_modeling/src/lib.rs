//! tork_modeling — in-editor mesh modeling core for TorkEngine.
//!
//! Own implementation, zero dependencies. The CSG side follows the
//! Manifold library's idea (elalish/manifold, Apache-2.0 expected;
//! an FFI binding to Manifold is queued — see README) but no Manifold
//! code is used: booleans here are analytic signed-distance fields
//! meshed with marching tetrahedra, which trades exactness for a
//! small, dependency-free core that always produces a closed mesh.
//!
//! Pieces:
//! - [`Mesh`]: indexed triangles with volume/bounds/transform/merge.
//! - [`primitives`]: box, sphere, cylinder, cone.
//! - [`extrude`]: polygon extrusion (ear-clipped caps) and lathe.
//! - [`Sdf`]: box/sphere/cylinder/capsule fields with union,
//!   intersection, difference and smooth union.
//! - [`extract`]: marching-tetrahedra extraction, so booleans yield
//!   real meshes.

pub mod extract;
pub mod extrude;
pub mod math;
pub mod mesh;
pub mod primitives;
pub mod sdf;

pub use extract::{extract_auto, extract_mesh, GridSpec};
pub use extrude::{extrude_polygon, lathe, triangulate_polygon, ModelingError};
pub use math::{Aabb, Transform, Vec3};
pub use mesh::Mesh;
pub use sdf::Sdf;
