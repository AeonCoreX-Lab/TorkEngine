//! tork_qinggong — wuxia traversal controller logic.
//!
//! The qinggong ("lightness skill") move set as a pure state
//! machine: wall-run, water-skimming above a speed threshold
//! (with ripple events for VFX/audio, and sinking below it),
//! aerial dash charges, glide with a capped fall speed,
//! gravity-modifier zones, and a shared stamina pool with
//! regen delay.
//!
//! The caller senses the world (grounded, wall side, water
//! surface) through the character body on TorkEngine's default
//! Jolt physics and feeds facts in; this layer decides state,
//! shapes velocity, spends resources and emits events. It does
//! no collision queries and never replaces the physics backend.
//! CPU reference logic only — editor/GDExtension wiring is
//! queued, not present.

pub mod controller;
pub mod stamina;
pub mod vec3;
pub mod zones;

pub use controller::{
    Event, Qinggong, QinggongConfig, StepInput, StepOutput, TraversalState, WallSide,
};
pub use stamina::Stamina;
pub use vec3::Vec3;
pub use zones::{gravity_scale_at, GravityZone};
