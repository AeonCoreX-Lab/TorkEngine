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
//! GPU wiring: `gpu/shaders/particle_integrate.glsl` (dispatched
//! by `gpu/tork_gpu_harness.gd`, lavapipe readback-asserted in
//! CI) integrates the same three-buffer SoA layout `descriptor`
//! packs — position+size, velocity+age, lifetime/alpha/seed —
//! with the full force set, lifetime curves, foliage bend sway
//! and analytic collision (up to `MAX_GPU_COLLIDERS` colliders),
//! mirroring `gpu_step::step_packed`, the CPU reference for the
//! packed pool. One layout, one step definition, both sides.
//! Pool semantics: dead GPU slots respawn from the emitter
//! (hash-seeded) instead of swap-removing; there is no emission
//! rate accumulator on GPU. Collision is analytic
//! planes/spheres only (no mesh/depth-buffer collision, no
//! particle-particle interaction, no sub-emitters). Curl flow
//! is a finite-difference approximation, not true curl noise,
//! but the 32-bit lattice hash makes CPU and GPU fields
//! identical. Ribbons are camera-facing strips (no twist/roll
//! control). 2D skinning is linear-blend (volume loss at sharp
//! bends), parents must precede children in the bone list.

pub mod collision;
pub mod descriptor;
pub mod gpu_step;
pub mod noise;
pub mod particle;
pub mod ribbon;
pub mod skeletal2d;
pub mod sort;

pub use collision::{Collider, ColliderShape, CollisionOutcome, CollisionResponse};
pub use descriptor::{
    pack_all, pack_buffer, pack_colliders, pack_push_constants, pack_uniforms, BufferDesc,
    BufferKind, ComputeDescriptor, PackError, UniformParams, MAX_GPU_COLLIDERS, UNIFORM_BYTES,
};
pub use gpu_step::{respawn_hash, step_packed, BendGrid, PackedParticles, StepParams, StepStats};
pub use noise::{curl_flow, value_noise};
pub use particle::{Curve, Emitter, Forces, ParticleSystem};
pub use ribbon::{Ribbon, RibbonPoint, RibbonVertex};
pub use skeletal2d::{grid_mesh, Affine2, Bone2d, Skeleton2d, Vertex2d};
pub use sort::{sorted_indices, sorted_indices_with_scratch};
