//! Skeleton: joint names, parents and rest pose.
//! Parents must precede children (parent index < joint index, or
//! -1 for roots) — the same ordering ozz requires — which makes
//! local→model a single forward pass and cycles unrepresentable.

use crate::math::Transform;

#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    pub names: Vec<String>,
    /// Parent joint index, or -1 for a root.
    pub parents: Vec<i32>,
    /// Rest-pose local transform per joint.
    pub rest: Vec<Transform>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkeletonError {
    LengthMismatch,
    Empty,
    ParentOutOfOrder { joint: usize, parent: i32 },
}

impl std::fmt::Display for SkeletonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid skeleton: {self:?}")
    }
}
impl std::error::Error for SkeletonError {}

impl Skeleton {
    pub fn new(
        names: Vec<String>,
        parents: Vec<i32>,
        rest: Vec<Transform>,
    ) -> Result<Skeleton, SkeletonError> {
        if names.len() != parents.len() || names.len() != rest.len() {
            return Err(SkeletonError::LengthMismatch);
        }
        if names.is_empty() {
            return Err(SkeletonError::Empty);
        }
        for (joint, &parent) in parents.iter().enumerate() {
            if parent >= joint as i32 || parent < -1 {
                return Err(SkeletonError::ParentOutOfOrder { joint, parent });
            }
        }
        Ok(Skeleton { names, parents, rest })
    }

    pub fn joint_count(&self) -> usize {
        self.names.len()
    }

    pub fn joint_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// Local pose → model-space transforms, one forward pass.
    /// `local`/`out` are per-joint slices for ONE character;
    /// batching across characters lives in `batch.rs`.
    pub fn local_to_model(&self, local: &[Transform], out: &mut [Transform]) {
        let n = self.joint_count().min(local.len()).min(out.len());
        for i in 0..n {
            let parent = self.parents[i];
            out[i] = if parent < 0 {
                local[i]
            } else {
                out[parent as usize].compose(local[i])
            };
        }
    }

    /// Local pose → model-space column-major matrices (skinning).
    pub fn local_to_model_matrices(&self, local: &[Transform], out: &mut [[f32; 16]]) {
        let n = self.joint_count().min(local.len()).min(out.len());
        // Stack-free forward pass reusing a small model buffer via
        // the caller's matrices is not possible (need TRS), so
        // compose into a scratch the caller can also supply
        // through local_to_model when allocation matters. Here we
        // allocate one Vec per call — batch.rs avoids this.
        let mut model = vec![Transform::IDENTITY; n];
        self.local_to_model(local, &mut model);
        for i in 0..n {
            out[i] = model[i].to_matrix();
        }
    }
}
