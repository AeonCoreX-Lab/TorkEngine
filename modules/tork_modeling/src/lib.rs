//! tork_modeling — in-editor mesh modeling core for TorkEngine.
//!
//! Own implementation, zero dependencies by default. Booleans in
//! the always-available core are analytic signed-distance fields
//! meshed with marching tetrahedra, which trades exactness for a
//! small, dependency-free core that always produces a closed mesh.
//! Exact CSG is available behind the `manifold-ffi` feature via
//! the upstream Manifold library (elalish/manifold v4.0.0,
//! Apache-2.0; see [`manifold_ffi`] and the README).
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
pub mod manifold_ffi;
pub mod math;
pub mod mesh;
pub mod primitives;
pub mod sdf;

pub use extract::{extract_auto, extract_mesh, GridSpec};
pub use extrude::{extrude_polygon, lathe, triangulate_polygon, ModelingError};
pub use math::{Aabb, Transform, Vec3};
pub use mesh::Mesh;
pub use sdf::Sdf;
