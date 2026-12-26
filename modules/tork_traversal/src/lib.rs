//! tork_traversal — parkour & grapple traversal logic for
//! TorkEngine (own Rust implementation, zero dependencies).
//!
//! - [`parkour`]: vault / ledge-grab / wall-run eligibility and
//!   state machine over caller-supplied raycast results.
//! - [`anchor`]: dynamic grapple anchor scoring (facing, height,
//!   distance, momentum alignment) and best-anchor selection.
//! - [`grapple`]: rope-constraint pendulum swing solver that
//!   preserves tangential momentum, with reel and pump input.
//! - [`socket`]: prop-to-physics socket states
//!   (static -> dynamic -> held -> dynamic -> static).
//!
//! Physics queries and character movement belong to the engine
//! layer; this crate only decides. That keeps it deterministic
//! and testable without a physics world.
//!
//! ```rust
//! use tork_traversal::{GrappleSwing, SwingConfig, Vec3};
//! let cfg = SwingConfig::default();
//! let mut swing = GrappleSwing::attach(
//!     Vec3::new(0.0, 10.0, 0.0),
//!     Vec3::new(6.0, 2.0, 0.0),
//!     Vec3::new(0.0, 0.0, 5.0),
//! );
//! for _ in 0..60 {
//!     swing.step(&cfg, 1.0 / 60.0, Vec3::ZERO, 0.0);
//! }
//! // Rope constraint: never farther than the rope from the anchor.
//! assert!(swing.position.sub(swing.anchor).length() <= swing.rope_length + 0.01);
//! ```

#![forbid(unsafe_code)]

pub mod anchor;
pub mod grapple;
pub mod parkour;
pub mod socket;
pub mod vec3;

pub use anchor::{find_best_anchor, score_anchor, AnchorCandidate, AnchorConfig, AnchorWeights};
pub use grapple::{GrappleSwing, SwingConfig};
pub use parkour::{
    ledge_grab_point, vault_target, wall_run_side, ParkourConfig, ParkourInput, ParkourMachine,
    RayHit, TraversalState, WallSide,
};
pub use socket::{PropSocket, PropState};
pub use vec3::Vec3;
