//! Minimal Vec3 / Quat (no external dependencies).

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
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
    pub fn distance(self, o: Self) -> f32 {
        (self - o).length()
    }
    pub fn normalized(self) -> Self {
        let l = self.length();
        if l < 1e-8 {
            Self::ZERO
        } else {
            self * (1.0 / l)
        }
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
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// Unit quaternion (x, y, z, w). `a * b` applies `b` first, then `a`
/// (column-vector convention, matching typical FK composition
/// `world = parent_world * local`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn from_axis_angle(axis: Vec3, angle_rad: f32) -> Self {
        let len = axis.length();
        if len < 1e-8 {
            return Self::IDENTITY;
        }
        let s = (angle_rad * 0.5).sin() / len;
        Self { x: axis.x * s, y: axis.y * s, z: axis.z * s, w: (angle_rad * 0.5).cos() }
            .normalized()
    }

    pub fn normalized(self) -> Self {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l < 1e-8 {
            Self::IDENTITY
        } else {
            Self { x: self.x / l, y: self.y / l, z: self.z / l, w: self.w / l }
        }
    }

    pub fn inverse(self) -> Self {
        let n = self.normalized();
        Self { x: -n.x, y: -n.y, z: -n.z, w: n.w }
    }

    pub fn rotate(self, v: Vec3) -> Vec3 {
        let q = self.normalized();
        let u = Vec3::new(q.x, q.y, q.z);
        v + u.cross(u.cross(v) + v * q.w) * 2.0
    }

    /// Shortest-arc rotation taking unit vector `from` to `to`.
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let f = from.normalized();
        let t = to.normalized();
        let d = f.dot(t).clamp(-1.0, 1.0);
        if d > 0.99999 {
            return Self::IDENTITY;
        }
        if d < -0.99999 {
            // Opposite vectors: rotate 180° about any perpendicular axis.
            let axis = if f.x.abs() < 0.9 {
                f.cross(Vec3::new(1.0, 0.0, 0.0))
            } else {
                f.cross(Vec3::new(0.0, 1.0, 0.0))
            };
            return Self::from_axis_angle(axis, std::f32::consts::PI);
        }
        let axis = f.cross(t);
        Self { x: axis.x, y: axis.y, z: axis.z, w: 1.0 + d }.normalized()
    }
}

impl Mul for Quat {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
        .normalized()
    }
}
