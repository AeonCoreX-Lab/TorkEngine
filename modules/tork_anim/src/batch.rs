//! Batched animation: one call samples/blends/IKs every instance
//! and writes model-space matrices. No per-joint or per-instance
//! entry points cross the engine boundary — same shape as the
//! ozz shim batch, so backends are swappable.

use crate::clip::{Clip, LoopMode};
use crate::ik::{solve_two_bone, TwoBoneIk};
use crate::math::Transform;
use crate::pose::blend_two;
use crate::skeleton::Skeleton;

/// One animated character in a batch.
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    /// Index into the clips slice passed to `sample_batch`.
    pub clip_a: usize,
    pub time_a: f32,
    /// Optional second clip cross-faded by `blend` (0 = only A).
    pub clip_b: Option<usize>,
    pub time_b: f32,
    pub blend: f32,
    pub loop_mode: LoopMode,
    /// Optional two-bone IK applied after blending.
    pub ik: Option<TwoBoneIk>,
}

impl Instance {
    pub fn single(clip: usize, time: f32) -> Instance {
        Instance {
            clip_a: clip,
            time_a: time,
            clip_b: None,
            time_b: 0.0,
            blend: 0.0,
            loop_mode: LoopMode::Loop,
            ik: None,
        }
    }
}

/// Scratch buffers reused across batches (no per-frame allocation
/// once sized). One set serves any number of instances because
/// instances are processed sequentially into the output.
pub struct AnimScratch {
    local_a: Vec<Transform>,
    local_b: Vec<Transform>,
    local: Vec<Transform>,
    model: Vec<Transform>,
}

impl AnimScratch {
    pub fn new(joint_count: usize) -> AnimScratch {
        AnimScratch {
            local_a: vec![Transform::IDENTITY; joint_count],
            local_b: vec![Transform::IDENTITY; joint_count],
            local: vec![Transform::IDENTITY; joint_count],
            model: vec![Transform::IDENTITY; joint_count],
        }
    }
    fn ensure(&mut self, joint_count: usize) {
        for buf in [&mut self.local_a, &mut self.local_b, &mut self.local, &mut self.model] {
            if buf.len() < joint_count {
                buf.resize(joint_count, Transform::IDENTITY);
            }
        }
    }
}

/// Sample every instance and write model-space matrices into
/// `out_matrices`, laid out instance-major:
/// `out_matrices[instance * joint_count + joint]`.
/// Returns the number of instances written (bounded by output
/// size). Instances naming a missing clip get the rest pose.
pub fn sample_batch(
    skeleton: &Skeleton,
    clips: &[Clip],
    instances: &[Instance],
    scratch: &mut AnimScratch,
    out_matrices: &mut [[f32; 16]],
) -> usize {
    let joints = skeleton.joint_count();
    if joints == 0 {
        return 0;
    }
    scratch.ensure(joints);
    let count = instances.len().min(out_matrices.len() / joints);
    for (i, inst) in instances.iter().take(count).enumerate() {
        match clips.get(inst.clip_a) {
            Some(clip) => clip.sample(
                skeleton,
                inst.time_a,
                inst.loop_mode,
                &mut scratch.local_a[..joints],
            ),
            None => scratch.local_a[..joints].copy_from_slice(&skeleton.rest),
        }
        let blended = match inst.clip_b.and_then(|b| clips.get(b)) {
            Some(clip_b) if inst.blend > 0.0 => {
                clip_b.sample(skeleton, inst.time_b, inst.loop_mode, &mut scratch.local_b[..joints]);
                blend_two(
                    skeleton,
                    &scratch.local_a[..joints],
                    &scratch.local_b[..joints],
                    inst.blend,
                    &mut scratch.local[..joints],
                );
                true
            }
            _ => false,
        };
        if !blended {
            scratch.local[..joints].copy_from_slice(&scratch.local_a[..joints]);
        }
        if let Some(ik) = &inst.ik {
            solve_two_bone(
                skeleton,
                &mut scratch.local[..joints],
                &mut scratch.model[..joints],
                ik,
            );
        }
        skeleton.local_to_model(&scratch.local[..joints], &mut scratch.model[..joints]);
        for j in 0..joints {
            out_matrices[i * joints + j] = scratch.model[j].to_matrix();
        }
    }
    count
}
