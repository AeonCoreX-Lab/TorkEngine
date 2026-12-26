//! Shared impulse-solver core for the Bullet-style,
//! ReactPhysics3D-style, Newton-style and PhysX-style backends.
//!
//! Each of those backends is TorkEngine's own implementation
//! following the named engine's solver *concepts* (see each
//! backend module's docs for the honest naming and the upstream
//! licence note); no upstream code is copied or linked. They
//! share this core — body storage, contact generation for
//! spheres/boxes/capsules, impulse primitives, sleep tracking —
//! and differ in solver orchestration: iteration counts,
//! substepping, warm starting, positional correction style,
//! speculative contacts and sleep policy live in each backend's
//! own `solver.rs`.
//!
//! Limits shared by all four: translation only (no rotation or
//! angular dynamics, so boxes stay axis-aligned and capsules
//! upright), no joints, no CCD, O(n^2) pair checks (no
//! broadphase). For full rigid-body fidelity use Rapier
//! (implemented here) or Jolt (Godot built-in, the default).

mod bodies;
mod contact;

pub use bodies::Bodies;
pub use contact::{
    collect_contacts, positional_correction, solve_contact_velocity,
};

/// 3-vector as an array, the core's working type.
pub type V = [f32; 3];

pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn length(a: V) -> f32 {
    dot(a, a).sqrt()
}
