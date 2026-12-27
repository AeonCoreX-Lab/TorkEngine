//! tork_flow — grid fluid for TorkEngine (own Rust implementation,
//! no external crates).
//!
//! A collocated 3D grid carrying density, excess temperature and
//! velocity, in the style of grid-based smoke/fire solvers (the
//! family NVIDIA Flow belongs to): semi-Lagrangian advection,
//! thermal buoyancy, optional vorticity confinement, box/sphere
//! emitters, an obstacle mask, and a Jacobi pressure projection for
//! approximate incompressibility. Deterministic for a fixed step
//! sequence (no randomness, no wall clock) and bitwise identical
//! at any thread count: every kernel is slab-parallel over
//! independent output cells (`FlowSettings::threads`, 0 = auto).
//! Scratch buffers are reused, so stepping allocates nothing
//! after the first step.
//!
//! Licence caution: this is TorkEngine's own implementation from
//! the published grid-fluid method (Stam's stable fluids; Fedkiw,
//! Stam & Jensen for vorticity confinement). NVIDIA Flow itself is
//! proprietary NVIDIA software under its own licence — it is not a
//! dependency, is never the default, and none of its code is used
//! or copied here. Any future Flow integration would need its own
//! licence review and explicit opt-in.
//!
//! Honest status: CPU implementation, multithreaded `f32`,
//! closed-box domain, collocated grid (not MAC/staggered),
//! no fuel/combustion chemistry, no rendering (sample the fields
//! however you like), no GPU compute port yet (same math, queued).
//! See README.

pub mod emitter;
pub mod grid;
pub mod math;

mod advect;
mod forces;
mod parallel;
mod pressure;
mod sim;

pub use emitter::{Emitter, EmitterShape};
pub use grid::{FlowGrid, FlowSettings, FlowStats};
pub use math::Vec3;
pub use pressure::mean_abs_divergence;
