//! tork_foliage — foliage interaction for TorkEngine.
//!
//! A bending displacement field (interactors in, shader-ready
//! samples out, with spring recovery), a cellular-automata fire
//! propagation grid (fuel / moisture / wind, spread and burnout),
//! and vegetation regrowth after burning. Deterministic.
//!
//! GPU wiring: `gpu/shaders/foliage_bend.glsl` (harness
//! dispatched, lavapipe readback-asserted in CI) updates the
//! persistent bend buffer with the same cell-centre sampling
//! and smoothstep interactor falloff as [`displacement_at`];
//! the temporal model differs on purpose (GPU damped spring
//! vs CPU decay + max-magnitude stamp) and the GPU buffer has
//! no flatten channel yet. Fire/regrowth are CPU-only.
//!
//! [`growth`] adds cook-time procedural flora: bracketed
//! L-systems (Prusinkiewicz & Lindenmayer) and space
//! colonization (Runions, Lane & Prusinkiewicz 2007), both
//! deterministic by seed, emitting one skeleton + leaf
//! instance + branch-mesh contract.
//!
//! Honest limits: bending is a 2D ground-plane field — no per-blade
//! physics, no wind gust model, height is not considered. Fire is a
//! grid CA, not a fluid/heat simulation: no smoke, no terrain slope
//! effect, no spotting (embers jumping cells). Regrowth is logistic
//! health recovery, not species succession.

pub mod bending;
pub mod fire;
pub mod growth;
pub mod regrowth;

pub use bending::{displacement_at, BendingField, Interactor};
pub use fire::{Cell, CellState, FireGrid, FireSettings};
pub use regrowth::{regrow, RegrowthSettings};
