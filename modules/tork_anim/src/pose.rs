//! Pose blending: weighted N-way blend and additive layers.
//! Weights are normalized internally; all-zero weights fall back
//! to the rest pose instead of collapsing to identity.

use crate::math::{Quat, Transform, Vec3};
use crate::skeleton::Skeleton;

/// Blend `poses` (each a per-joint local pose slice) with
/// `weights` into `out`. Translation/scale are weighted averages;
/// rotation is a weighted quaternion accumulation (sign-aligned,
/// normalized) — the standard cheap approximation ozz's blending
/// job also uses, exact for two poses at the endpoints.
pub fn blend_poses(
    skeleton: &Skeleton,
    poses: &[&[Transform]],
    weights: &[f32],
    out: &mut [Transform],
) {
    let total: f32 = weights.iter().take(poses.len()).map(|w| w.max(0.0)).sum();
    for (joint, out_joint) in out.iter_mut().enumerate() {
        if total <= 1e-8 || poses.is_empty() {
            *out_joint = skeleton.rest.get(joint).copied().unwrap_or_default();
            continue;
        }
        let mut translation = Vec3::ZERO;
        let mut scale = Vec3::ZERO;
        let mut rotation = Quat { x: 0.0, y: 0.0, z: 0.0, w: 0.0 };
        let mut reference: Option<Quat> = None;
        for (pose, &weight) in poses.iter().zip(weights.iter()) {
            let w = weight.max(0.0) / total;
            if w == 0.0 {
                continue;
            }
            let t = pose
                .get(joint)
                .copied()
                .unwrap_or_else(|| skeleton.rest.get(joint).copied().unwrap_or_default());
            translation = translation + t.translation * w;
            scale = scale + t.scale * w;
            let mut q = t.rotation;
            match reference {
                None => reference = Some(q),
                Some(r) => {
                    if r.dot(q) < 0.0 {
                        q = Quat { x: -q.x, y: -q.y, z: -q.z, w: -q.w };
                    }
                }
            }
            rotation.x += q.x * w;
            rotation.y += q.y * w;
            rotation.z += q.z * w;
            rotation.w += q.w * w;
        }
        *out_joint = Transform {
            translation,
            rotation: rotation.normalized(),
            scale,
        };
    }
}

/// Two-pose convenience blend (`t` = 0 → `a`, 1 → `b`).
pub fn blend_two(
    skeleton: &Skeleton,
    a: &[Transform],
    b: &[Transform],
    t: f32,
    out: &mut [Transform],
) {
    let t = t.clamp(0.0, 1.0);
    blend_poses(skeleton, &[a, b], &[1.0 - t, t], out);
}

/// Apply an additive layer: `additive` is expressed as deltas
/// from `reference` (usually the rest pose); the result is
/// `base + weight * (additive - reference)` for translation and
/// scale, and `base * slerp(identity, additive * reference⁻¹,
/// weight)` for rotation.
pub fn apply_additive(
    base: &mut [Transform],
    additive: &[Transform],
    reference: &[Transform],
    weight: f32,
) {
    let w = weight.clamp(0.0, 1.0);
    if w == 0.0 {
        return;
    }
    for (i, b) in base.iter_mut().enumerate() {
        let (Some(add), Some(r)) = (additive.get(i), reference.get(i)) else {
            continue;
        };
        b.translation = b.translation + (add.translation - r.translation) * w;
        b.scale = b.scale + (add.scale - r.scale) * w;
        let delta = add.rotation * r.rotation.inverse();
        b.rotation = (Quat::IDENTITY.slerp(delta, w) * b.rotation).normalized();
    }
}
