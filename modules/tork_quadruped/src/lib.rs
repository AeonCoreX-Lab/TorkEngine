//! tork_quadruped — quadruped locomotion.
//!
//! Procedural four-legged movement in the standard game style:
//! gait phase patterns (walk/trot/gallop) drive foot targets,
//! feet are planted on sampled terrain height, the spine
//! pitch/roll fits the ground under the four hips, and steering
//! respects momentum (turn radius grows with speed). Two-bone IK
//! angles are provided per leg for the animation layer.
//!
//! Sits above/alongside TorkEngine's default Jolt physics: this
//! module produces body transform + foot targets; collision with
//! the world remains Jolt's job. It never replaces the physics
//! backend. Terrain is supplied through a height-sampling trait
//! (heightmap implementation included; callers can raycast Jolt
//! instead). Deterministic: no randomness.

pub mod body;
pub mod gait;
pub mod ik;
pub mod steering;
pub mod terrain;

pub use body::{Leg, Quadruped, QuadrupedConfig, QuadrupedOutput, FL, FR, RL, RR};
pub use gait::Gait;
pub use ik::{two_bone_ik, IkSolution};
pub use steering::{avoid_obstacles, max_yaw_rate, min_turn_radius, Obstacle};
pub use terrain::{FlatTerrain, Heightmap, TerrainHeight};
