//! tork_anim — skeletal animation for TorkEngine.
//!
//! Two backends, one batched API shape (one call per batch of
//! characters, never per joint):
//!
//! - **Pure-Rust reference implementation** (always available,
//!   default): skeleton + keyframe clips, pose sampling with
//!   loop modes, weighted/additive blending, analytic two-bone
//!   IK, local→model matrices. [`sample_batch`] runs
//!   sample → cross-fade → IK → model matrices for every
//!   instance in one call, feeding skinning transforms directly.
//! - **ozz-animation** (feature `ozz`, opt-in, never default):
//!   FFI through TorkEngine's own C-ABI shim to the pinned
//!   ozz 0.17.0 runtime jobs (sampling/blending/local-to-model/
//!   two-bone IK). See README for the pin, licence and build
//!   instructions (FBX off).
//!
//! Honest status: the Rust implementation covers the runtime
//! core (no track compression, no motion extraction, no
//! skinning — matrices are the output). Non-uniform scale
//! composition is approximated like ozz's SoaTransform. The ozz
//! shim was compiled and smoke-tested against a locally built
//! ozz runtime (README records exactly how).

pub mod batch;
pub mod clip;
pub mod ik;
pub mod math;
pub mod pose;
pub mod skeleton;

#[cfg(feature = "ozz")]
pub mod ffi;

pub use batch::{sample_batch, AnimScratch, Instance};
pub use clip::{Clip, Keyframe, LoopMode, Track};
pub use ik::{solve_two_bone, TwoBoneIk};
pub use math::{Quat, Transform, Vec3};
pub use pose::{apply_additive, blend_poses, blend_two};
pub use skeleton::Skeleton;

/// Which backend a build contains (for registry/diagnostics).
pub const BACKEND: &str = if cfg!(feature = "ozz") {
    "ozz (opt-in) + rust-reference"
} else {
    "rust-reference"
};
