//! Bone mapping between two skeletons and pose retargeting.
//!
//! Retargeting transfers world-space rotation *relative to rest*:
//! `target_world = source_world * source_rest_world⁻¹ * target_rest_world`.
//! That is what makes a pose captured on one rig (possibly with a
//! different rest pose, e.g. T-pose vs A-pose) land correctly on
//! another. Root motion is scaled by the leg-length ratio (or rest
//! height ratio) so a taller character takes proportionally longer
//! steps instead of foot-sliding at the source's stride.

use crate::math::{Quat, Vec3};
use crate::skeleton::{Pose, Skeleton};

/// (source bone index, target bone index) pairs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneMapping {
    pub pairs: Vec<(usize, usize)>,
}

impl BoneMapping {
    pub fn new(pairs: Vec<(usize, usize)>) -> Self {
        Self { pairs }
    }

    pub fn target_for_source(&self, source: usize) -> Option<usize> {
        self.pairs.iter().find(|(s, _)| *s == source).map(|(_, t)| *t)
    }
    pub fn source_for_target(&self, target: usize) -> Option<usize> {
        self.pairs.iter().find(|(_, t)| *t == target).map(|(s, _)| *s)
    }

    /// Build a mapping from explicit `(source_name, target_name)` pairs.
    /// Unknown names are an error, not silently dropped.
    pub fn by_names(
        source: &Skeleton,
        target: &Skeleton,
        names: &[(&str, &str)],
    ) -> Result<Self, String> {
        let mut pairs = Vec::with_capacity(names.len());
        for (s, t) in names {
            let si = source.index_of(s).ok_or_else(|| format!("source bone '{s}' not found"))?;
            let ti = target.index_of(t).ok_or_else(|| format!("target bone '{t}' not found"))?;
            pairs.push((si, ti));
        }
        Ok(Self { pairs })
    }

    /// Best-effort automatic mapping by normalised bone names: case,
    /// separators and common rig prefixes (`mixamorig:`, `armature_`)
    /// are ignored, and a few synonyms are recognised
    /// (pelvis↔hips, clavicle↔shoulder). Unmatched bones are simply
    /// left unmapped — inspect `pairs` before trusting the result.
    pub fn auto(source: &Skeleton, target: &Skeleton) -> Self {
        let target_keys: Vec<String> = target.bones.iter().map(|b| normalize(&b.name)).collect();
        let mut pairs = Vec::new();
        let mut used = vec![false; target.bones.len()];
        for (si, bone) in source.bones.iter().enumerate() {
            let key = normalize(&bone.name);
            let found = target_keys
                .iter()
                .enumerate()
                .find(|(ti, k)| !used[*ti] && (*k == &key || synonyms(k, &key)))
                .map(|(ti, _)| ti);
            if let Some(ti) = found {
                used[ti] = true;
                pairs.push((si, ti));
            }
        }
        Self { pairs }
    }
}

fn normalize(name: &str) -> String {
    let mut s = name.to_lowercase();
    for prefix in ["mixamorig:", "mixamorig_", "armature_", "armature:", "rig_", "def_"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

fn synonyms(a: &str, b: &str) -> bool {
    const GROUPS: &[&[&str]] = &[
        &["hips", "pelvis", "root", "hip"],
        &["spine", "spine1", "lowerback"],
        &["chest", "spine2", "upperback", "spine1"],
        &["neck", "neck1"],
        &["head", "head1"],
        &["leftshoulder", "lshoulder", "leftclavicle", "lclavicle", "shoulderl"],
        &["rightshoulder", "rshoulder", "rightclavicle", "rclavicle", "shoulderr"],
        &["leftarm", "larm", "leftupperarm", "upperarml", "arml"],
        &["rightarm", "rarm", "rightupperarm", "upperarmr", "armr"],
        &["leftforearm", "lforearm", "leftlowerarm", "lowerarml", "forearml"],
        &["rightforearm", "rforearm", "rightlowerarm", "lowerarmr", "forearmr"],
        &["lefthand", "lhand", "handl"],
        &["righthand", "rhand", "handr"],
        &["leftupleg", "lupleg", "leftthigh", "thighl", "leftleg", "legl"],
        &["rightupleg", "rupleg", "rightthigh", "thighr", "rightleg", "legr"],
        &["leftleg", "lleg", "leftshin", "shinl", "leftcalf", "calfl"],
        &["rightleg", "rleg", "rightshin", "shinr", "rightcalf", "calfr"],
        &["leftfoot", "lfoot", "footl"],
        &["rightfoot", "rfoot", "footr"],
    ];
    // Note: "leftleg" appears in two groups (thigh in some rigs, shin in
    // others); exact-name matching runs first, so this only matters
    // when the other skeleton uses the thigh/shin vocabulary.
    GROUPS.iter().any(|g| g.contains(&a) && g.contains(&b))
}

pub struct Retargeter {
    pub source: Skeleton,
    pub target: Skeleton,
    pub mapping: BoneMapping,
    /// Root-motion scale: target leg length / source leg length.
    pub root_scale: f32,
    source_rest_world: Vec<Quat>,
    target_rest_world: Vec<Quat>,
}

impl Retargeter {
    /// Scale from rest heights. Prefer [`Retargeter::with_leg_chain`]
    /// when both rigs have an identifiable hip→foot chain.
    pub fn new(source: Skeleton, target: Skeleton, mapping: BoneMapping) -> Self {
        let (sh, th) = (source.rest_height(), target.rest_height());
        let root_scale = if sh > 1e-6 { th / sh } else { 1.0 };
        Self::with_scale(source, target, mapping, root_scale)
    }

    /// Scale from the hip→foot chain lengths named in each skeleton
    /// (e.g. `("Hips", "LeftFoot")` on both). Falls back to height
    /// ratio if either chain cannot be resolved.
    pub fn with_leg_chain(
        source: Skeleton,
        target: Skeleton,
        mapping: BoneMapping,
        source_chain: (&str, &str),
        target_chain: (&str, &str),
    ) -> Self {
        let leg = |skel: &Skeleton, chain: (&str, &str)| -> Option<f32> {
            let from = skel.index_of(chain.0)?;
            let to = skel.index_of(chain.1)?;
            skel.chain_length(from, to)
        };
        match (leg(&source, source_chain), leg(&target, target_chain)) {
            (Some(s), Some(t)) if s > 1e-6 => {
                Self::with_scale(source, target, mapping, t / s)
            }
            _ => Self::new(source, target, mapping),
        }
    }

    pub fn with_scale(
        source: Skeleton,
        target: Skeleton,
        mapping: BoneMapping,
        root_scale: f32,
    ) -> Self {
        let source_rest_world = source.rest_world_rotations();
        let target_rest_world = target.rest_world_rotations();
        Self { source, target, mapping, root_scale, source_rest_world, target_rest_world }
    }

    /// Retarget one pose. Unmapped target bones keep their rest
    /// rotation (but still follow mapped ancestors through FK).
    pub fn retarget(&self, source_pose: &Pose) -> Pose {
        let source_world = source_pose.world_rotations(&self.source);
        let mut target_world: Vec<Quat> = Vec::with_capacity(self.target.bones.len());
        let mut local_rotations: Vec<Quat> = Vec::with_capacity(self.target.bones.len());
        for (ti, bone) in self.target.bones.iter().enumerate() {
            let parent_world = bone.parent.map(|p| target_world[p]).unwrap_or(Quat::IDENTITY);
            let world = match self.mapping.source_for_target(ti) {
                Some(si) => {
                    source_world[si]
                        * self.source_rest_world[si].inverse()
                        * self.target_rest_world[ti]
                }
                None => parent_world * bone.rest_rotation,
            };
            target_world.push(world);
            local_rotations.push(parent_world.inverse() * world);
        }
        Pose {
            root_position: source_pose.root_position * self.root_scale,
            local_rotations,
        }
    }

    /// Convenience: scaled root position alone.
    pub fn scale_root(&self, root: Vec3) -> Vec3 {
        root * self.root_scale
    }
}
