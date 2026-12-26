//! tork_camera — spring-arm procedural camera rig for TorkEngine.
//!
//! [`CameraRig`] follows a target with a spring-damper pivot, orbits
//! on a yaw/pitch arm, shortens the arm against caller-supplied
//! AABB/plane obstacles (sphere sweep), layers trauma-based shake
//! (decaying, `trauma²` amplitude, deterministic noise) on top,
//! smooths the look-at point, and widens FOV with target speed.
//!
//! Honest limits: collision is a single sphere sweep against AABBs
//! and infinite planes supplied by the caller — no scene queries, no
//! mesh collision, AABB corners are conservative (inflated box, not a
//! rounded sweep). Shake rotation is returned for the caller to apply;
//! this crate does not build view matrices.

pub mod collision;
pub mod rig;
pub mod shake;
pub mod spring;
pub mod vec3;

pub use collision::{clear_fraction, sweep_fraction, Aabb, Obstacle};
pub use rig::{CameraPose, CameraRig, RigSettings};
pub use shake::TraumaShake;
pub use spring::{Spring, SpringVec3};
pub use vec3::Vec3;
