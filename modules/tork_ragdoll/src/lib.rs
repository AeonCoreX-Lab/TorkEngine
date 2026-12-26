//! tork_ragdoll — active ragdoll PD joint controller layer.
//!
//! The standard active-ragdoll pattern: each joint is a PD
//! controller pulling the physical body toward the animated pose;
//! impacts temporarily hand control to physics (blend weight
//! drops), then muscle strength recovers and the character
//! regains the pose. Balance is estimated from the centre of mass
//! over the support polygon (convex hull of ground contacts).
//!
//! This layer computes joint torques and blend weights; the
//! bodies themselves are simulated by TorkEngine's default Jolt
//! physics. It sits above/alongside Jolt and never replaces it.
//! Joint angles here are a simplified 3-axis representation
//! (radians per axis) — the caller maps them to/from Jolt joint
//! frames; no quaternion math is imposed.
//!
//! Honest limits: PD gains need per-character tuning (too stiff
//! jitter, too soft noodle); balance recovery is a margin/strength
//! estimate, not a full stepping controller — it tells animation
//! how hard to fight and when the character is fallen, it does
//! not place recovery steps. No joint-limit collision, no
//! self-collision handling (Jolt's job).

pub mod balance;
pub mod blend;
pub mod controller;
pub mod joint;

pub use balance::{centre_of_mass, convex_hull, support_margin, BalanceState, Segment};
pub use blend::BlendState;
pub use controller::{Ragdoll, RagdollConfig, RagdollOutput};
pub use joint::{Joint, JointConfig};
