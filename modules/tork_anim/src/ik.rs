//! Analytic two-bone IK (upper/lower limb) operating on a local
//! pose in place. Same job shape as ozz's IKTwoBoneJob: target +
//! pole vector + weight + soften, producing corrected local
//! rotations for the root and mid joints. Written from the
//! standard law-of-cosines construction; no ozz code copied.
//!
//! Method: compute model-space joint positions, place the desired
//! mid-joint position in the plane spanned by (target-root) and
//! the pole direction, then apply two model-space alignment
//! rotations (root: mid direction → desired mid direction; mid:
//! end direction → target direction), each converted back to a
//! local rotation correction. Unreachable targets stretch the
//! chain toward the target (soften eases the last stretch);
//! weight blends the correction in from the current pose.

use crate::math::{Quat, Transform, Vec3};
use crate::skeleton::Skeleton;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoBoneIk {
    /// Root (e.g. shoulder/hip), mid (elbow/knee), end
    /// (wrist/ankle) joint indices; mid's parent chain must pass
    /// through root and end's through mid (direct parentage is
    /// the normal case).
    pub root: usize,
    pub mid: usize,
    pub end: usize,
    /// Desired end-joint position, model space.
    pub target: Vec3,
    /// Direction the mid joint should bend toward, model space.
    pub pole: Vec3,
    /// 0 = leave pose untouched, 1 = full IK.
    pub weight: f32,
    /// 0..=1: how much to soften full extension (avoids the
    /// straight-limb pop). 1 = no softening.
    pub soften: f32,
}

impl TwoBoneIk {
    pub fn new(root: usize, mid: usize, end: usize, target: Vec3, pole: Vec3) -> Self {
        TwoBoneIk { root, mid, end, target, pole, weight: 1.0, soften: 1.0 }
    }
}

/// Solve one chain. `local` is modified in place; `model_scratch`
/// must hold at least `skeleton.joint_count()` transforms.
/// Returns the end-joint model position after solving, or `None`
/// for invalid indices / degenerate (zero-length) bones.
pub fn solve_two_bone(
    skeleton: &Skeleton,
    local: &mut [Transform],
    model_scratch: &mut [Transform],
    ik: &TwoBoneIk,
) -> Option<Vec3> {
    let n = skeleton.joint_count();
    if ik.root >= n || ik.mid >= n || ik.end >= n || local.len() < n || model_scratch.len() < n {
        return None;
    }
    // Parents precede children, so model transforms up to the
    // deepest chain joint are all IK needs — avoid full-skeleton
    // passes for a limb near the root.
    let upto = ik.root.max(ik.mid).max(ik.end) + 1;
    if ik.weight <= 0.0 {
        skeleton.local_to_model(&local[..upto], &mut model_scratch[..upto]);
        return Some(model_scratch[ik.end].translation);
    }
    let weight = ik.weight.clamp(0.0, 1.0);
    skeleton.local_to_model(&local[..upto], &mut model_scratch[..upto]);
    let root_pos = model_scratch[ik.root].translation;
    let mid_pos = model_scratch[ik.mid].translation;
    let end_pos = model_scratch[ik.end].translation;
    let upper = (mid_pos - root_pos).length();
    let lower = (end_pos - mid_pos).length();
    if upper < 1e-6 || lower < 1e-6 {
        return None;
    }

    // Clamp target distance into the reachable annulus, with
    // soften pulling the max reach in slightly.
    let to_target = ik.target - root_pos;
    let dist = to_target.length();
    if dist < 1e-6 {
        return Some(end_pos);
    }
    let dir = to_target * (1.0 / dist);
    let max_reach = (upper + lower) * (0.5 + 0.5 * ik.soften.clamp(0.0, 1.0));
    let min_reach = (upper - lower).abs() + 1e-4;
    let clamped = dist.clamp(min_reach, max_reach.max(min_reach));
    let target = root_pos + dir * clamped;

    // Desired mid position via law of cosines in the pole plane.
    let cos_root = ((upper * upper + clamped * clamped - lower * lower)
        / (2.0 * upper * clamped))
        .clamp(-1.0, 1.0);
    let along = upper * cos_root;
    let height = (upper * upper - along * along).max(0.0).sqrt();
    // Bend direction: pole component perpendicular to dir.
    let mut bend = ik.pole - dir * ik.pole.dot(dir);
    if bend.length() < 1e-6 {
        // Pole parallel to chain: fall back to current mid offset.
        bend = (mid_pos - root_pos) - dir * (mid_pos - root_pos).dot(dir);
    }
    if bend.length() < 1e-6 {
        bend = if dir.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        bend = bend - dir * bend.dot(dir);
    }
    let bend = bend.normalized();
    let desired_mid = root_pos + dir * along + bend * height;

    // 1) Rotate root so its mid direction aims at desired_mid.
    apply_model_correction(
        skeleton,
        local,
        model_scratch,
        ik.root,
        Quat::from_to(mid_pos - root_pos, desired_mid - root_pos),
        weight,
    );
    // 2) Recompute, then rotate mid so end aims at target.
    skeleton.local_to_model(&local[..upto], &mut model_scratch[..upto]);
    let mid_now = model_scratch[ik.mid].translation;
    let end_now = model_scratch[ik.end].translation;
    apply_model_correction(
        skeleton,
        local,
        model_scratch,
        ik.mid,
        Quat::from_to(end_now - mid_now, target - mid_now),
        weight,
    );
    skeleton.local_to_model(&local[..upto], &mut model_scratch[..upto]);
    Some(model_scratch[ik.end].translation)
}

/// Apply a model-space rotation correction to one joint's local
/// rotation, blended by `weight` (slerp from identity).
fn apply_model_correction(
    skeleton: &Skeleton,
    local: &mut [Transform],
    model_scratch: &[Transform],
    joint: usize,
    correction: Quat,
    weight: f32,
) {
    let correction = Quat::IDENTITY.slerp(correction, weight);
    let parent = skeleton.parents[joint];
    let parent_model_rot = if parent < 0 {
        Quat::IDENTITY
    } else {
        model_scratch[parent as usize].rotation
    };
    // local' = parent_model⁻¹ * correction * parent_model * local
    let local_correction = parent_model_rot.inverse() * correction * parent_model_rot;
    local[joint].rotation = (local_correction * local[joint].rotation).normalized();
}
