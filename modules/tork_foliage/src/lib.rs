//! tork_foliage — foliage interaction for TorkEngine.
//!
//! A bending displacement field (interactors in, shader-ready
//! samples out, with spring recovery), a cellular-automata fire
//! propagation grid (fuel / moisture / wind, spread and burnout),
//! and vegetation regrowth after burning. Deterministic.
//!
//! Honest limits: bending is a 2D ground-plane field — no per-blade
//! physics, no wind gust model, height is not considered. Fire is a
//! grid CA, not a fluid/heat simulation: no smoke, no terrain slope
//! effect, no spotting (embers jumping cells). Regrowth is logistic
//! health recovery, not species succession.

pub mod bending;
pub mod fire;
pub mod regrowth;

pub use bending::{displacement_at, BendingField, Interactor};
pub use fire::{Cell, CellState, FireGrid, FireSettings};
pub use regrowth::{regrow, RegrowthSettings};
