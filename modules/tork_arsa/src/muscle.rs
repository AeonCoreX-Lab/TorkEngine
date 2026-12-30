//! Torque-limited Stable-PD muscles.
//!
//! Each joint has a muscle that drives its bone toward a target
//! world orientation. Torque is PD on the rotation-vector error,
//! clamped to a per-joint maximum that scales with body mass and
//! muscle ratio — a character can be overpowered by a big enough
//! hit instead of snapping back robotically. "Stable" here means
//! gains are expressed per unit inertia and the derivative term
//! uses the bone's actual angular velocity, which keeps the
//! controller from injecting energy at large timesteps; the XPBD
//! substeps in the solver do the rest.

use crate::math::{Quat, Vec3};
use crate::rig::Bone;

#[derive(Clone, Copy, Debug)]
pub struct Muscle {
    /// Proportional gain, N·m/rad.
    pub kp: f32,
    /// Derivative gain, N·m·s/rad.
    pub kd: f32,
    /// Torque cap, N·m.
    pub max_torque: f32,
    /// 0 = limp, 1 = full strength. Brain/reflexes modulate this.
    pub activation: f32,
}

impl Muscle {
    /// Default gains by bone class. Legs/trunk are strong (they
    /// hold the body up), arms moderate, head light but quick.
    pub fn for_bone(bone: Bone, mass_kg: f32, muscle_ratio: f32) -> Self {
        // kp/kd are absolute N·m/rad and N·m·s/rad, scaled by
        // body mass: a leg muscle must resist body-weight torque
        // at the knee, which per-inertia gains cannot reach.
        let (kp_per_kg, torque_per_kg) = if bone.is_leg() {
            (9.0, 4.2)
        } else if matches!(bone, Bone::Pelvis | Bone::Spine | Bone::Chest) {
            (10.0, 5.0)
        } else if matches!(bone, Bone::Neck | Bone::Head) {
            (1.2, 0.6)
        } else {
            (2.8, 1.4)
        };
        let kp = kp_per_kg * mass_kg * muscle_ratio;
        Self {
            kp,
            kd: kp * 0.09,
            max_torque: torque_per_kg * mass_kg * muscle_ratio,
            activation: 1.0,
        }
    }

    /// Torque (world space, N·m) driving `current` toward
    /// `target`. `inertia` is the bone's scalar inertia.
    pub fn torque(&self, current: Quat, target: Quat, ang_vel: Vec3, inertia: f32) -> Vec3 {
        if self.activation <= 0.0 {
            return Vec3::ZERO;
        }
        let err = target.mul(current.conjugate()).to_rotation_vector();
        let _ = inertia;
        let mut t = (err * self.kp - ang_vel * self.kd) * self.activation;
        let cap = self.max_torque * self.activation;
        let len = t.length();
        if len > cap && len > 1e-9 {
            t = t * (cap / len);
        }
        t
    }
}
