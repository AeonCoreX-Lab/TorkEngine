//! tork_crowd — crowd avoidance for TorkEngine (own Rust
//! implementation of the ORCA/RVO concept).
//!
//! Agents are discs on a plane with a position, velocity, radius,
//! max speed and goal. Each step, every agent builds one ORCA
//! half-plane per neighbour (reciprocal: each agent takes half the
//! avoidance), per static circular obstacle (full responsibility),
//! and per world-bound wall, then picks the velocity closest to its
//! preferred (goal-seeking) velocity that satisfies all of them.
//! Neighbour search uses a uniform spatial grid; velocity computation
//! reads only a snapshot, so the step parallelises cleanly and the
//! parallel result is bit-identical to the sequential one.
//!
//! Honest status: planar discs only — no navmesh/pathfinding (goals
//! are straight-line), no animation coupling, no GPU port. ORCA's
//! no-collision guarantee holds only when every agent reciprocates,
//! the constraint set is feasible, and neighbours within the horizon
//! are actually seen (see `CrowdSettings::neighbour_dist`); in crush
//! density the solver degrades to least-violation instead of failing.
//! See README for measured numbers and limits.

pub mod agent;
pub mod grid;
pub mod orca;
pub mod vec2;
pub mod world;

pub use agent::{Agent, Bounds, Obstacle};
pub use vec2::Vec2;
pub use world::{CrowdSettings, CrowdWorld};
