//! tork_particle — GPU particle + ribbon + 2D skeletal.
//!
//! Deterministic CPU reference particle system (SoA storage,
//! emitter, gravity/drag/wind/curl-noise/attractor forces,
//! lifetime curves, analytic plane/sphere collision with
//! restitution/Coulomb friction and continuous segment tests,
//! back-to-front depth sorting), camera-facing ribbon trails
//! from point history, and 2D skeletal mesh deformation (affine
//! bones, weighted linear-blend skinning, grid-mesh
//! triangulation).
//!
//! Honest limits: particles run on CPU here — the compute-shader
//! port is QUEUED; `descriptor` fixes and packs the exact
//! buffer/uniform bytes the GPU version must match, but no
//! shader is compiled or dispatched. Collision is analytic
//! planes/spheres only (no mesh/depth-buffer collision, no
//! particle-particle interaction, no sub-emitters). Curl flow
//! is a finite-difference approximation, not true curl noise.
//! Ribbons are camera-facing strips (no twist/roll control).
//! 2D skinning is linear-blend (volume loss at sharp bends),
//! parents must precede children in the bone list.

pub mod collision;
pub mod descriptor;
pub mod noise;
pub mod particle;
pub mod ribbon;
pub mod skeletal2d;
pub mod sort;

pub use collision::{Collider, ColliderShape, CollisionOutcome, CollisionResponse};
pub use descriptor::{
    pack_all, pack_buffer, pack_uniforms, BufferDesc, BufferKind, ComputeDescriptor,
};
pub use noise::{curl_flow, value_noise};
pub use particle::{Curve, Emitter, Forces, ParticleSystem};
pub use ribbon::{Ribbon, RibbonPoint, RibbonVertex};
pub use skeletal2d::{grid_mesh, Affine2, Bone2d, Skeleton2d, Vertex2d};
pub use sort::{sorted_indices, sorted_indices_with_scratch};
