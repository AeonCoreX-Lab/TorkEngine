//! tork_ecosystem — living-world simulation for TorkEngine.
//!
//! Utility AI scoring, a GOAP planner (A* over boolean facts), a
//! 24-hour routine scheduler, and an abstract background simulation
//! that promotes distant agents to full entities near the player
//! and demotes them again far away. Deterministic seeded RNG
//! throughout: same seed + same inputs = same world.
//!
//! Honest limits: GOAP facts are boolean and capped at 64; utility
//! inputs are caller-normalised to [0,1]; the abstract sim models
//! needs/routine only (no pathfinding, no economy, no combat) and
//! promotion hands the agent to the caller's entity system — this
//! crate does not spawn renderer/physics bodies.

pub mod abstract_sim;
pub mod goap;
pub mod rng;
pub mod schedule;
pub mod utility;

pub use abstract_sim::{Agent, Ecosystem, Fidelity, SimEvents, SimSettings};
pub use goap::{plan, Action, Plan, State};
pub use rng::Rng;
pub use schedule::{Activity, Routine, RoutineBlock, WorldClock};
pub use utility::{choose, Behaviour, Consideration, Curve};
