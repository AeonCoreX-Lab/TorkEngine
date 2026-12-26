//! tork_perception — AI perception + environment query (EQS).
//!
//! Own Rust implementation of the standard game-AI perception
//! concepts (sight cone with line-of-sight occlusion, hearing
//! with distance falloff, decaying stimulus memory) and
//! environment-query candidate generation/scoring (the pattern
//! popularised by Unreal's EQS; no Unreal code used).
//!
//! Planar (2D top-down) model: occluders are line segments.
//! Callers with 3D worlds project walls/props to segments, or use
//! this on the ground plane for guards/animals/vehicles. Sits
//! above/alongside the default Jolt physics — perception queries
//! geometry, it does not simulate bodies, and never replaces the
//! physics backend. Deterministic: no randomness, ties broken by
//! candidate index.

pub mod eqs;
pub mod geometry;
pub mod hearing;
pub mod memory;
pub mod sight;

pub use eqs::{best_point, generate_grid, generate_ring, EqContext, EqWeights, ScoredPoint};
pub use geometry::{Segment, Vec2};
pub use hearing::{audible, perceived_loudness, Hearing};
pub use memory::{Stimulus, StimulusKind, StimulusMemory};
pub use sight::{can_see, line_of_sight, Sight};
