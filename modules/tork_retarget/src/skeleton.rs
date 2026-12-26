//! Skeleton definition and pose forward kinematics.
//!
//! Bones must be listed parent-before-child. `rest_offset` is the
//! bone's translation in its parent's space at rest; its length is
//! effectively the parent bone's length. `rest_rotation` is the
//! bone's local rotation at rest (identity for a typical T/A-pose rig
//! authored with offsets only).

use crate::math::{Quat, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub rest_offset: Vec3,
    pub rest_rotation: Quat,
}

impl Bone {
    pub fn new(name: impl Into<String>, parent: Option<usize>, rest_offset: Vec3) -> Self {
        Self { name: name.into(), parent, rest_offset, rest_rotation: Quat::IDENTITY }
    }
    pub fn with_rest_rotation(mut self, rotation: Quat) -> Self {
        self.rest_rotation = rotation;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

impl Skeleton {
    pub fn new(bones: Vec<Bone>) -> Result<Self, String> {
        let skeleton = Self { bones };
        skeleton.validate()?;
        Ok(skeleton)
    }

    pub fn validate(&self) -> Result<(), String> {
        for (i, bone) in self.bones.iter().enumerate() {
            if let Some(p) = bone.parent {
                if p >= i {
                    return Err(format!(
                        "bone '{}' (index {i}) has parent {p}; parents must come first",
                        bone.name
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    pub fn len(&self) -> usize {
        self.bones.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    /// Rest-pose world positions (root at origin).
    pub fn rest_world_positions(&self) -> Vec<Vec3> {
        self.rest_pose().world_positions(self)
    }

    /// Rest-pose world rotations.
    pub fn rest_world_rotations(&self) -> Vec<Quat> {
        let mut out = Vec::with_capacity(self.bones.len());
        for bone in &self.bones {
            let parent_rot = bone.parent.map(|p| out[p]).unwrap_or(Quat::IDENTITY);
            out.push(parent_rot * bone.rest_rotation);
        }
        out
    }

    pub fn rest_pose(&self) -> Pose {
        Pose {
            root_position: Vec3::ZERO,
            local_rotations: self.bones.iter().map(|b| b.rest_rotation).collect(),
        }
    }

    /// Total length of the chain from `from` down to descendant `to`
    /// (sum of rest offsets along the way), or `None` if `to` is not
    /// a descendant of `from`.
    pub fn chain_length(&self, from: usize, to: usize) -> Option<f32> {
        let mut total = 0.0;
        let mut cur = to;
        while cur != from {
            total += self.bones.get(cur)?.rest_offset.length();
            cur = self.bones[cur].parent?;
        }
        Some(total)
    }

    /// Height of the highest rest-pose joint above the lowest — a
    /// rough body scale when no leg chain is named.
    pub fn rest_height(&self) -> f32 {
        let positions = self.rest_world_positions();
        if positions.is_empty() {
            return 0.0;
        }
        let min = positions.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max = positions.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        max - min
    }
}

/// One posed frame: root translation plus a local rotation per bone.
/// Local translations stay at rest offsets (standard skeletal
/// animation; root motion carries the translation).
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub root_position: Vec3,
    pub local_rotations: Vec<Quat>,
}

impl Pose {
    pub fn rest(skeleton: &Skeleton) -> Self {
        skeleton.rest_pose()
    }

    /// World rotation per bone.
    pub fn world_rotations(&self, skeleton: &Skeleton) -> Vec<Quat> {
        let mut out = Vec::with_capacity(skeleton.bones.len());
        for (i, bone) in skeleton.bones.iter().enumerate() {
            let local = self.local_rotations.get(i).copied().unwrap_or(bone.rest_rotation);
            let parent_rot = bone.parent.map(|p| out[p]).unwrap_or(Quat::IDENTITY);
            out.push(parent_rot * local);
        }
        out
    }

    /// World position per bone (FK).
    pub fn world_positions(&self, skeleton: &Skeleton) -> Vec<Vec3> {
        let rotations = self.world_rotations(skeleton);
        let mut out = Vec::with_capacity(skeleton.bones.len());
        for (i, bone) in skeleton.bones.iter().enumerate() {
            let pos = match bone.parent {
                None => self.root_position + bone.rest_offset,
                Some(p) => out[p] + rotations[p].rotate(bone.rest_offset),
            };
            let _ = i;
            out.push(pos);
        }
        out
    }
}
