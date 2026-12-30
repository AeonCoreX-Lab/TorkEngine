//! Minimal f32 3D math (own code, zero dependencies).
//! Right-handed, Y-up, metres, radians. Character faces +Z in
//! rest pose; the caller maps to the host engine's convention.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const Y: Self = Self { x: 0.0, y: 1.0, z: 0.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalized(self) -> Self {
        let l = self.length();
        if l > 1e-9 {
            self * (1.0 / l)
        } else {
            Self::ZERO
        }
    }
    /// Horizontal (XZ-plane) component, for balance maths.
    pub fn xz(self) -> Self {
        Self::new(self.x, 0.0, self.z)
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

/// Unit quaternion (w, x, y, z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };

    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let a = axis.normalized();
        let s = (angle * 0.5).sin();
        Self { w: (angle * 0.5).cos(), x: a.x * s, y: a.y * s, z: a.z * s }.normalized()
    }
    pub fn mul(self, o: Self) -> Self {
        Self {
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
        }
    }
    pub fn conjugate(self) -> Self {
        Self { w: self.w, x: -self.x, y: -self.y, z: -self.z }
    }
    pub fn normalized(self) -> Self {
        let l = (self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if l > 1e-9 {
            Self { w: self.w / l, x: self.x / l, y: self.y / l, z: self.z / l }
        } else {
            Self::IDENTITY
        }
    }
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        v + qv.cross(qv.cross(v) + v * self.w) * 2.0
    }
    /// Shortest-arc rotation taking unit `from` to unit `to`.
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let d = from.dot(to).clamp(-1.0, 1.0);
        if d > 0.99999 {
            return Self::IDENTITY;
        }
        if d < -0.99999 {
            let axis = if from.x.abs() < 0.9 {
                Vec3::new(1.0, 0.0, 0.0).cross(from)
            } else {
                Vec3::Y.cross(from)
            };
            return Self::from_axis_angle(axis, std::f32::consts::PI);
        }
        let axis = from.cross(to);
        Self { w: 1.0 + d, x: axis.x, y: axis.y, z: axis.z }.normalized()
    }
    /// Rotation vector (axis * angle, shortest arc) of `self`.
    /// Used as the PD error term: torque direction and magnitude.
    pub fn to_rotation_vector(self) -> Vec3 {
        let mut q = self.normalized();
        if q.w < 0.0 {
            q = Self { w: -q.w, x: -q.x, y: -q.y, z: -q.z };
        }
        let s = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt();
        if s < 1e-8 {
            return Vec3::new(q.x, q.y, q.z) * 2.0;
        }
        let angle = 2.0 * s.atan2(q.w);
        Vec3::new(q.x, q.y, q.z) * (angle / s)
    }
    /// Integrate angular velocity (world space) for `dt` seconds.
    pub fn integrate(self, ang_vel: Vec3, dt: f32) -> Self {
        let wq = Self { w: 0.0, x: ang_vel.x, y: ang_vel.y, z: ang_vel.z };
        let dq = wq.mul(self);
        Self {
            w: self.w + 0.5 * dt * dq.w,
            x: self.x + 0.5 * dt * dq.x,
            y: self.y + 0.5 * dt * dq.y,
            z: self.z + 0.5 * dt * dq.z,
        }
        .normalized()
    }
    /// Angular velocity implied by rotating from `prev` to `self`
    /// in `dt` seconds (world space).
    pub fn angular_velocity_from(self, prev: Self, dt: f32) -> Vec3 {
        if dt <= 0.0 {
            return Vec3::ZERO;
        }
        self.mul(prev.conjugate()).to_rotation_vector() * (1.0 / dt)
    }
}
