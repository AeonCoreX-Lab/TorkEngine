//! tork_motion — motion matching for TorkEngine.
//!
//! Own implementation of the motion-matching approach (database
//! search over pose + trajectory features, as in Clavet's /
//! Ubisoft's motion matching and Holden et al.'s Learned Motion
//! Matching), written from the published technique descriptions —
//! no code copied, zero dependencies.
//!
//! Pipeline:
//! 1. [`procedural`] generates bootstrap clips (idle / walk /
//!    turning walks / run) from gait equations; captured clips can
//!    be fed in as [`procedural::Clip`] values the same way.
//! 2. [`database::MotionDatabase`] stores every frame with its
//!    future trajectory and a normalised, weighted
//!    [`features`] vector (joint positions/velocities + trajectory
//!    positions/directions).
//! 3. [`search`] finds the nearest frame to the current pose +
//!    desired trajectory: exact KD-tree, brute force with
//!    early-out, or search in a learned PCA projection of the
//!    feature space ([`features::PcaProjection`]).
//! 4. [`matcher::MotionMatcher`] plays frames forward, re-queries
//!    periodically, switches only on a clear win (hysteresis), and
//!    hides the switch with [`blend::Inertialiser`] — a critically
//!    damped spring offset, so the pose never pops.
//!
//! Honest limits: the "learned" part is a PCA projection fitted to
//! the database, not a neural network; procedural gaits are simple
//! sinusoids, not mocap; poses are joint positions (no rotations /
//! skinning here — that is `tork_anim`'s side); root motion is in
//! clip space and the caller owns the character transform.

pub mod blend;
pub mod database;
pub mod features;
pub mod matcher;
pub mod pose;
pub mod procedural;
pub mod search;

pub use blend::Inertialiser;
pub use database::{MatchResult, MotionDatabase, MotionFrame, SearchMethod};
pub use features::{FeatureLayout, FeatureWeights, Normalisation, PcaProjection};
pub use matcher::{DesiredMotion, MatcherConfig, MotionMatcher};
pub use pose::{desired_trajectory, Joint, Pose, TrajectoryPoint, Vec3};
pub use procedural::Clip;
