//! tork_fluid — particle fluid for TorkEngine (own Rust implementation).
//!
//! SPH-style particle fluid solved with Position Based Fluids
//! (Macklin & Mueller 2013): spatial-hash neighbour search, density
//! constraint iterations with Lagrange multipliers, artificial
//! pressure against clumping, XSPH viscosity, optional vorticity
//! confinement, an exact axis-aligned boundary box, and rate-based
//! emitters. Batched stepping: `step(dt)` splits a frame into
//! substeps, `step_batch(frames, dt)` advances many frames at once.
//!
//! Deterministic for a fixed step sequence (fixed neighbour order,
//! seeded emitter jitter, no wall-clock input), single-threaded CPU
//! `f32`, no external crates.
//!
//! Honest status: boundary is one AABB (no mesh / rigid-body
//! coupling yet), no surface reconstruction (positions/velocities
//! out; render however you like), no GPU compute port yet. This is
//! the engine's own fluid; no external fluid SDK is a default or a
//! dependency. See README for measured benchmark numbers.

pub mod emitter;
pub mod fluid;
pub mod hash;
pub mod kernel;
pub mod vec3;

pub use emitter::{Emitter, Rng};
pub use fluid::{BoundaryBox, Fluid, FluidSettings, FluidStats};
pub use hash::SpatialHash;
pub use kernel::Kernel;
pub use vec3::Vec3;
