//! tork_retarget — skeleton pose retargeting + IK for TorkEngine.
//!
//! [`Retargeter`] maps poses between skeletons with different bone
//! names, proportions and rest poses: world rotations transfer
//! relative to rest, root motion scales by leg-length ratio.
//! [`solve_fabrik`] and [`solve_two_bone`] provide limb IK over joint
//! positions with exact segment-length preservation.
//!
//! Honest limits: no joint limits / hinge constraints, no twist
//! preservation in position→rotation conversion, no foot-locking or
//! ground IK policy (solvers only), no file-format import — skeletons
//! and poses are plain structs the caller fills.

pub mod ik;
pub mod mapping;
pub mod math;
pub mod skeleton;

pub use ik::{rotations_for_chain, solve_fabrik, solve_two_bone, IkResult};
pub use mapping::{BoneMapping, Retargeter};
pub use math::{Quat, Vec3};
pub use skeleton::{Bone, Pose, Skeleton};
