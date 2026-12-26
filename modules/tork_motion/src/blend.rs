//! Inertialisation: when playback jumps to a new database frame,
//! the pose difference is captured as an offset that decays with a
//! critically damped spring on top of the new animation. The
//! output pose at the switch instant equals the old pose exactly
//! (no pop), and the offset — position and velocity — eases to
//! zero over `blend_time`, so motion stays continuous while the
//! new clip takes over. This is the standard motion-matching
//! transition technique (inertialisation, as popularised by
//! Ubisoft's motion matching work), implemented here from the
//! spring equations.

use crate::pose::{shortest_angle, Pose, Vec3};

/// Spring decay state for one transition.
#[derive(Clone, Debug, Default)]
pub struct Inertialiser {
    joint_offsets: Vec<Vec3>,
    joint_offset_velocities: Vec<Vec3>,
    root_offset: Vec3,
    root_offset_velocity: Vec3,
    yaw_offset: f32,
    yaw_offset_velocity: f32,
    /// Seconds over which the offset mostly decays.
    blend_time: f32,
    active: bool,
}

impl Inertialiser {
    pub fn new(blend_time: f32) -> Self {
        Self { blend_time: blend_time.max(0.01), ..Default::default() }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn blend_time(&self) -> f32 {
        self.blend_time
    }

    /// Start a transition: capture `from - to` (pose and velocity)
    /// as the decaying offset. Applying it to `to` reproduces
    /// `from` exactly.
    pub fn transition(&mut self, from: &Pose, to: &Pose) {
        let count = from.joints.len().min(to.joints.len());
        self.joint_offsets = (0..count)
            .map(|i| from.joints[i].position - to.joints[i].position)
            .collect();
        self.joint_offset_velocities = (0..count)
            .map(|i| from.joints[i].velocity - to.joints[i].velocity)
            .collect();
        self.root_offset = from.root_position - to.root_position;
        self.root_offset_velocity = from.root_velocity - to.root_velocity;
        self.yaw_offset = shortest_angle(from.yaw - to.yaw);
        self.yaw_offset_velocity = 0.0;
        self.active = true;
    }

    /// Advance the spring by `dt` and return `target` with the
    /// remaining offset applied. When the offset has decayed below
    /// a small threshold the inertialiser deactivates and the
    /// target passes through unchanged.
    pub fn update(&mut self, target: &Pose, dt: f32) -> Pose {
        if !self.active {
            return target.clone();
        }
        if dt > 0.0 {
            // Critically damped spring: x'' = -2 w x' - w^2 x,
            // with w chosen so ~95% decays within blend_time.
            let w = 6.0 / self.blend_time;
            // Substep for stability at large dt.
            let steps = ((dt * w / 0.5).ceil() as u32).clamp(1, 64);
            let h = dt / steps as f32;
            for _ in 0..steps {
                for (offset, vel) in self
                    .joint_offsets
                    .iter_mut()
                    .zip(self.joint_offset_velocities.iter_mut())
                {
                    spring_step(offset, vel, w, h);
                }
                spring_step(&mut self.root_offset, &mut self.root_offset_velocity, w, h);
                let accel = -2.0 * w * self.yaw_offset_velocity - w * w * self.yaw_offset;
                self.yaw_offset_velocity += accel * h;
                self.yaw_offset += self.yaw_offset_velocity * h;
            }
        }
        if self.max_offset() < 1e-4 {
            self.active = false;
            return target.clone();
        }
        let mut out = target.clone();
        for (joint, offset) in out.joints.iter_mut().zip(self.joint_offsets.iter()) {
            joint.position = joint.position + *offset;
        }
        for (joint, vel) in out
            .joints
            .iter_mut()
            .zip(self.joint_offset_velocities.iter())
        {
            joint.velocity = joint.velocity + *vel;
        }
        out.root_position = out.root_position + self.root_offset;
        out.root_velocity = out.root_velocity + self.root_offset_velocity;
        out.yaw += self.yaw_offset;
        out
    }

    /// Largest remaining joint offset magnitude (0 when inactive).
    pub fn max_offset(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        self.joint_offsets
            .iter()
            .map(|o| o.length())
            .fold(self.root_offset.length(), f32::max)
    }

    pub fn cancel(&mut self) {
        self.active = false;
    }
}

fn spring_step(offset: &mut Vec3, velocity: &mut Vec3, w: f32, h: f32) {
    let accel = *velocity * (-2.0 * w) - *offset * (w * w);
    *velocity = *velocity + accel * h;
    *offset = *offset + *velocity * h;
}
