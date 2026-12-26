//! Ragdoll controller: owns the joints, blend state and balance
//! estimate; one `step` produces per-joint torques for the
//! physics engine plus the balance classification for animation/AI.

use crate::balance::{classify, recovery_strength, support_margin, BalanceState};
use crate::blend::BlendState;
use crate::joint::{Joint, JointConfig};

#[derive(Clone, Copy, Debug)]
pub struct RagdollConfig {
    /// How far outside the support polygon recovery is possible.
    pub recoverable_margin_m: f32,
    /// COM below this height counts as fallen.
    pub min_standing_height_m: f32,
}

impl Default for RagdollConfig {
    fn default() -> Self {
        RagdollConfig {
            recoverable_margin_m: 0.45,
            min_standing_height_m: 0.55,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RagdollOutput {
    /// Per-joint torque to apply in physics, Nm per axis.
    pub torques: Vec<[f32; 3]>,
    /// Effective muscle strength used this step 0..1.
    pub strength: f32,
    pub balance: BalanceState,
    pub support_margin_m: f32,
    /// Animation blend weight 0..1 (for pose blending upstream).
    pub blend_weight: f32,
}

pub struct Ragdoll {
    pub cfg: RagdollConfig,
    pub joints: Vec<Joint>,
    pub blend: BlendState,
    pub balance: BalanceState,
}

impl Ragdoll {
    pub fn new(cfg: RagdollConfig, joint_configs: &[JointConfig]) -> Self {
        Ragdoll {
            cfg,
            joints: joint_configs.iter().map(|c| Joint::new(*c)).collect(),
            blend: BlendState::new(),
            balance: BalanceState::Balanced,
        }
    }

    /// Set animation target pose (one [x,y,z] angle triple per joint).
    pub fn set_pose(&mut self, pose: &[[f32; 3]]) {
        for (joint, target) in self.joints.iter_mut().zip(pose.iter()) {
            joint.target = *target;
        }
    }

    /// Sync physical joint state from the physics engine.
    pub fn sync_physics(&mut self, angles: &[[f32; 3]], angular_velocities: &[[f32; 3]]) {
        for (i, joint) in self.joints.iter_mut().enumerate() {
            if let Some(a) = angles.get(i) {
                joint.angle = *a;
            }
            if let Some(v) = angular_velocities.get(i) {
                joint.angular_velocity = *v;
            }
        }
    }

    /// A hit landed on `joint` with angular impulse per axis.
    /// Disturbs that joint and drops the animation blend by the
    /// impact magnitude (bigger hit = more ragdoll).
    pub fn apply_hit(&mut self, joint: usize, impulse: [f32; 3]) {
        if let Some(j) = self.joints.get_mut(joint) {
            j.apply_impulse(impulse);
        }
        let magnitude = (impulse[0].powi(2) + impulse[1].powi(2) + impulse[2].powi(2)).sqrt();
        self.blend.on_hit(magnitude);
    }

    /// One control step. `com` = centre of mass (x, y up, z),
    /// `com_speed` its speed, `contacts_xz` ground contact points.
    /// When `integrate_standalone` is true the joints also advance
    /// their own angle state (preview/tests without Jolt).
    pub fn step(
        &mut self,
        dt: f32,
        com: [f32; 3],
        com_speed_m_s: f32,
        contacts_xz: &[[f32; 2]],
        integrate_standalone: bool,
    ) -> RagdollOutput {
        let margin = support_margin(com, contacts_xz);
        self.balance = classify(
            margin,
            com[1],
            com_speed_m_s,
            self.cfg.recoverable_margin_m,
            self.cfg.min_standing_height_m,
        );
        let recovery = recovery_strength(margin, self.cfg.recoverable_margin_m);
        let balance_factor = match self.balance {
            BalanceState::Balanced => 1.0,
            BalanceState::Staggering => 0.6,
            BalanceState::Fallen => 0.05,
            BalanceState::Airborne => 0.25,
        };
        self.blend.tick(dt, balance_factor);
        // Muscle strength = blend weight, boosted by balance
        // recovery effort when staggering (fight to stay up).
        let strength = (self.blend.weight * (0.35 + 0.65 * recovery)).clamp(0.0, 1.0);

        let mut torques = Vec::with_capacity(self.joints.len());
        for joint in self.joints.iter_mut() {
            if integrate_standalone {
                joint.integrate(dt, strength, [0.0; 3]);
                torques.push(joint.torque);
            } else {
                torques.push(joint.compute_torque(strength));
            }
        }
        RagdollOutput {
            torques,
            strength,
            balance: self.balance,
            support_margin_m: margin,
            blend_weight: self.blend.weight,
        }
    }

    /// Mean pose error across joints, radians.
    pub fn mean_pose_error(&self) -> f32 {
        if self.joints.is_empty() {
            return 0.0;
        }
        self.joints.iter().map(|j| j.pose_error()).sum::<f32>() / self.joints.len() as f32
    }
}
