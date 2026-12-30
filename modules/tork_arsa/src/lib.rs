//! tork_arsa — ARSA active-ragdoll physics for TorkEngine.
//!
//! **Default character physics, alongside Jolt.** Jolt remains
//! the general rigid-body default (scene action, vehicles,
//! stacks — see tork_physics); ARSA is the default for
//! characters: physically-based active ragdolls that balance,
//! stagger, trip, brace, react to wounds and get back up,
//! instead of passive rubber-noodle ragdolls.
//!
//! Architecture (own implementation of the published ARSA /
//! Euphoria-style concepts; no upstream code copied — upstream
//! thecapibara/ARSA is Apache-2.0, concepts studied from its
//! public README/docs, 2026-12-30):
//!
//! - [`rig`] — anthropometric 17-bone humanoid, procedural
//!   BodyProfile scaling (height/mass/muscle), hinge + swing-twist
//!   cone joint limits.
//! - [`world`] — deterministic sub-stepped XPBD articulated
//!   solver (600 Hz constraint rate at 60 Hz), ground + sphere/box
//!   obstacles, selective distal self-collision, standalone mode
//!   and host-motor mode (motor targets for Jolt bodies).
//! - [`muscle`] — torque-limited Stable-PD muscles per joint.
//! - [`balance`] — CoM, support polygon, capture-point stepping.
//! - [`brain`] — procedural reflexes and the
//!   stand/stagger/fall/recover/unconscious state machine.
//!
//! Honest limits: collision world is ground plane + primitive
//! obstacles (host supplies scene collision in motor mode);
//! scalar inertia approximation; no cloth/soft-body; quadruped
//! rigs are tork_quadruped's job; not yet wired into the
//! editor/GDExtension layer.

pub mod balance;
pub mod brain;
pub mod math;
pub mod muscle;
pub mod rig;
pub mod world;

pub use balance::{Balance, BalanceState};
pub use brain::CharacterState;
pub use math::{Quat, Vec3};
pub use rig::{BodyProfile, Bone};
pub use world::{ArsaCharacter, ArsaConfig, MotorTarget, Obstacle};

/// Character/ragdoll physics backends. ARSA is the default;
/// the legacy PD layer (tork_ragdoll) remains available for
/// cheap background characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RagdollBackend {
    Arsa,
    LegacyPd,
}

pub const DEFAULT_RAGDOLL_BACKEND: RagdollBackend = RagdollBackend::Arsa;
