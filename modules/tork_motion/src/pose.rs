//! Core pose types: joints, poses and trajectory points.
//!
//! Conventions: Y is up, the character's facing direction at yaw 0
//! is +Z, and yaw rotates around Y so the facing direction is
//! `(sin(yaw), 0, cos(yaw))`. Joint positions in a [`Pose`] are
//! local to the root (pelvis) and expressed in the facing frame, so
//! poses from different world positions/headings are directly
//! comparable — that is what makes database search meaningful.
//! Trajectory points are likewise stored relative to the root in
//! the facing frame.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn distance(self, other: Vec3) -> f32 {
        (self - other).length()
    }

    pub fn lerp(self, other: Vec3, t: f32) -> Vec3 {
        self + (other - self) * t
    }

    /// Rotate around the Y axis by `yaw` radians.
    pub fn rotated_y(self, yaw: f32) -> Vec3 {
        let (s, c) = yaw.sin_cos();
        Vec3::new(self.x * c + self.z * s, self.y, -self.x * s + self.z * c)
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, rhs: f32) -> Vec3 {
        Vec3::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

/// One joint's local position and velocity (facing frame).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Joint {
    pub position: Vec3,
    pub velocity: Vec3,
}

impl Joint {
    pub fn new(position: Vec3, velocity: Vec3) -> Self {
        Self { position, velocity }
    }
}

/// A full-body pose: local joints plus root placement in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub joints: Vec<Joint>,
    /// World-space root (pelvis) position.
    pub root_position: Vec3,
    /// World-space root velocity.
    pub root_velocity: Vec3,
    /// Heading around Y, radians (0 faces +Z).
    pub yaw: f32,
}

impl Pose {
    pub fn new(joints: Vec<Joint>, root_position: Vec3, root_velocity: Vec3, yaw: f32) -> Self {
        Self { joints, root_position, root_velocity, yaw }
    }

    /// Facing direction in the world.
    pub fn facing(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos())
    }

    /// Joint position in the world (root + yaw-rotated local).
    pub fn joint_world(&self, index: usize) -> Option<Vec3> {
        self.joints
            .get(index)
            .map(|j| self.root_position + j.position.rotated_y(self.yaw))
    }

    /// Linear blend of two poses with the same joint count.
    /// Root position/velocity lerp; yaw takes the shortest arc.
    /// Mismatched joint counts blend over the shorter pose.
    pub fn lerp(&self, other: &Pose, t: f32) -> Pose {
        let t = t.clamp(0.0, 1.0);
        let joints = self
            .joints
            .iter()
            .zip(other.joints.iter())
            .map(|(a, b)| Joint {
                position: a.position.lerp(b.position, t),
                velocity: a.velocity.lerp(b.velocity, t),
            })
            .collect();
        Pose {
            joints,
            root_position: self.root_position.lerp(other.root_position, t),
            root_velocity: self.root_velocity.lerp(other.root_velocity, t),
            yaw: self.yaw + shortest_angle(other.yaw - self.yaw) * t,
        }
    }
}

/// Wrap an angle difference to (-pi, pi].
pub fn shortest_angle(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let mut a = angle % TAU;
    if a > PI {
        a -= TAU;
    } else if a <= -PI {
        a += TAU;
    }
    a
}

/// One future (or desired) trajectory sample, relative to the root
/// in the facing frame: where the root will be / should be, and
/// which way it will face / should face, `time_offset` seconds
/// from now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrajectoryPoint {
    pub position: Vec3,
    /// Facing direction in the facing frame (unit, XZ plane).
    pub direction: Vec3,
    pub time_offset: f32,
}

impl TrajectoryPoint {
    pub fn new(position: Vec3, direction: Vec3, time_offset: f32) -> Self {
        Self { position, direction, time_offset }
    }
}

/// Build a desired trajectory from a desired velocity and facing:
/// the character keeps moving at `velocity` (world space) while
/// turning toward `desired_yaw` at most `turn_rate` rad/s. Points
/// are expressed relative to the current root in its facing frame,
/// matching how database frames store theirs.
pub fn desired_trajectory(
    root_position: Vec3,
    yaw: f32,
    velocity: Vec3,
    desired_yaw: f32,
    turn_rate: f32,
    horizons: &[f32],
) -> Vec<TrajectoryPoint> {
    horizons
        .iter()
        .map(|&h| {
            let world_pos = root_position + velocity * h;
            let local = (world_pos - root_position).rotated_y(-yaw);
            let turn = shortest_angle(desired_yaw - yaw)
                .clamp(-turn_rate.abs() * h, turn_rate.abs() * h);
            let dir_world = Vec3::new((yaw + turn).sin(), 0.0, (yaw + turn).cos());
            TrajectoryPoint {
                position: Vec3::new(local.x, 0.0, local.z),
                direction: dir_world.rotated_y(-yaw),
                time_offset: h,
            }
        })
        .collect()
}
