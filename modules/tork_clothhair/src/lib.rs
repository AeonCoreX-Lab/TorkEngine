//! tork_clothhair — cloth/hair spring-bone chain solver.
//!
//! Verlet/XPBD-style particle chains for secondary motion: robe
//! panels, sashes, ponytails, braids. Each chain is a line of
//! particles pinned at an anchor, integrated with verlet, held by
//! iterative distance constraints (stiffness = correction factor),
//! pushed out of capsule body colliders, and driven by gravity
//! plus wind. Presets seed robe/hair/braid tuning.
//!
//! This is a CPU reference layer that sits above TorkEngine's
//! default Jolt physics; it does not replace it, and it is not a
//! full cloth-mesh simulation (no triangle bending/shear, no
//! self-collision between chains, no two-way coupling back into
//! the body). Editor/GPU wiring is queued; the caller feeds anchor
//! positions and collider capsules per frame and reads particle
//! positions back for bone transforms.

pub mod chain;
pub mod collider;
pub mod preset;
pub mod vec3;

pub use chain::{Chain, ChainConfig};
pub use collider::Capsule;
pub use vec3::Vec3;
