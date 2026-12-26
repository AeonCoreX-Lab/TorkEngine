//! Per-joint PD controller: torque toward the animation pose,
//! clamped to the joint's strength, with simple angular dynamics
//! so the layer can also be stepped standalone (tests, preview).

#[derive(Clone, Copy, Debug)]
pub struct JointConfig {
    /// Proportional gain, Nm per radian of pose error.
    pub kp: f32,
    /// Derivative gain, Nm per rad/s.
    pub kd: f32,
    /// Maximum torque the "muscle" can exert, Nm.
    pub max_torque_nm: f32,
    /// Rotational inertia of the child segment, kg m^2.
    pub inertia_kg_m2: f32,
    /// Joint angle limits per axis (min, max), radians.
    pub limit_min: [f32; 3],
    pub limit_max: [f32; 3],
}

impl Default for JointConfig {
    fn default() -> Self {
        JointConfig {
            kp: 220.0,
            kd: 28.0,
            max_torque_nm: 160.0,
            inertia_kg_m2: 0.35,
            limit_min: [-2.6, -1.2, -1.2],
            limit_max: [2.6, 1.2, 1.2],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Joint {
    pub cfg: JointConfig,
    /// Current physical angle per axis, radians.
    pub angle: [f32; 3],
    pub angular_velocity: [f32; 3],
    /// Animation target angle per axis, radians.
    pub target: [f32; 3],
    /// Last computed PD torque (before blend scaling), Nm.
    pub torque: [f32; 3],
}

impl Joint {
    pub fn new(cfg: JointConfig) -> Self {
        Joint {
            cfg,
            angle: [0.0; 3],
            angular_velocity: [0.0; 3],
            target: [0.0; 3],
            torque: [0.0; 3],
        }
    }

    /// PD torque toward target at `strength` (0 = limp, 1 = full
    /// muscle). Torque is clamped per axis to max_torque.
    pub fn compute_torque(&mut self, strength: f32) -> [f32; 3] {
        let s = strength.clamp(0.0, 1.0);
        for axis in 0..3 {
            let error = self.target[axis] - self.angle[axis];
            let raw = (self.cfg.kp * error - self.cfg.kd * self.angular_velocity[axis]) * s;
            self.torque[axis] = raw.clamp(-self.cfg.max_torque_nm, self.cfg.max_torque_nm);
        }
        self.torque
    }

    /// Standalone integration step (when no physics engine is
    /// driving the joint): applies PD torque plus an external
    /// torque (gravity/impact from the caller), respects limits
    /// with a soft stop.
    pub fn integrate(&mut self, dt: f32, strength: f32, external_torque: [f32; 3]) {
        let torque = self.compute_torque(strength);
        for axis in 0..3 {
            let total = torque[axis] + external_torque[axis];
            self.angular_velocity[axis] += total / self.cfg.inertia_kg_m2.max(1e-4) * dt;
            self.angle[axis] += self.angular_velocity[axis] * dt;
            // Soft joint limits: clamp angle, kill outward velocity.
            if self.angle[axis] < self.cfg.limit_min[axis] {
                self.angle[axis] = self.cfg.limit_min[axis];
                if self.angular_velocity[axis] < 0.0 {
                    self.angular_velocity[axis] = 0.0;
                }
            }
            if self.angle[axis] > self.cfg.limit_max[axis] {
                self.angle[axis] = self.cfg.limit_max[axis];
                if self.angular_velocity[axis] > 0.0 {
                    self.angular_velocity[axis] = 0.0;
                }
            }
        }
    }

    /// Hit impulse: instantaneous angular velocity change.
    /// `impulse` is angular impulse (Nm s) per axis.
    pub fn apply_impulse(&mut self, impulse: [f32; 3]) {
        for axis in 0..3 {
            self.angular_velocity[axis] += impulse[axis] / self.cfg.inertia_kg_m2.max(1e-4);
        }
    }

    /// Pose error magnitude across axes, radians.
    pub fn pose_error(&self) -> f32 {
        (0..3)
            .map(|a| (self.target[a] - self.angle[a]).powi(2))
            .sum::<f32>()
            .sqrt()
    }
}
