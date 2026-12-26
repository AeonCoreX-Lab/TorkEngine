//! tork_xpbd — XPBD solver for TorkEngine (own Rust implementation).
//!
//! Rope, cable, chain, flag/cloth and soft-body simulation using
//! Extended Position Based Dynamics with substeps (Macklin et al.
//! 2016/2019). Compliance-based stiffness is independent of
//! iteration count, unlike classic PBD. Godot has no rope/chain/
//! cable solver and its SoftBody3D is a fixed soft-body node; this
//! module is a general particle/constraint solver games can drive
//! directly (positions out, render however you like).
//!
//! Honest status: CPU solver, ground-plane collision only; mesh
//! collision and GPU compute port are queued. No speed claim versus
//! Godot SoftBody3D is made until measured head-to-head; see README
//! for this module's own benchmark numbers.

pub mod builders;
pub mod solver;
pub mod vec3;

pub use builders::{flag, rope, soft_body_box};
pub use solver::{DistanceConstraint, Particle, SolverSettings, XpbdWorld};
pub use vec3::Vec3;
