//! Minimal 3D math for gizmo handles: vectors, quaternions, a
//! column-major 4x4 matrix and screen projection. Right-handed,
//! Y-up convention (host converts if its world differs).

use crate::geometry::{Rect, Vec2};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const X: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
    pub const ONE: Vec3 = Vec3 { x: 1.0, y: 1.0, z: 1.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }
    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }
    pub fn length_squared(self) -> f32 {
        self.dot(self)
    }
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
    /// Zero vector normalises to zero (never NaN).
    pub fn normalized(self) -> Vec3 {
        let len = self.length();
        if len > f32::EPSILON {
            self * (1.0 / len)
        } else {
            Vec3::ZERO
        }
    }
    pub fn component(self, axis: usize) -> f32 {
        match axis {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }
    pub fn with_component(mut self, axis: usize, value: f32) -> Vec3 {
        match axis {
            0 => self.x = value,
            1 => self.y = value,
            _ => self.z = value,
        }
        self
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
impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Quat::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn from_axis_angle(axis: Vec3, angle_rad: f32) -> Quat {
        let axis = axis.normalized();
        if axis == Vec3::ZERO {
            return Quat::IDENTITY;
        }
        let half = angle_rad * 0.5;
        let s = half.sin();
        Quat { x: axis.x * s, y: axis.y * s, z: axis.z * s, w: half.cos() }.normalized()
    }
    pub fn normalized(self) -> Quat {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if len > f32::EPSILON {
            Quat { x: self.x / len, y: self.y / len, z: self.z / len, w: self.w / len }
        } else {
            Quat::IDENTITY
        }
    }
    pub fn conjugate(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }
    /// Hamilton product: `self * other` applies `other` first.
    pub fn mul_quat(self, other: Quat) -> Quat {
        Quat {
            x: self.w * other.x + self.x * other.w + self.y * other.z - self.z * other.y,
            y: self.w * other.y - self.x * other.z + self.y * other.w + self.z * other.x,
            z: self.w * other.z + self.x * other.y - self.y * other.x + self.z * other.w,
            w: self.w * other.w - self.x * other.x - self.y * other.y - self.z * other.z,
        }
        .normalized()
    }
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        let t = qv.cross(v) * 2.0;
        v + t * self.w + qv.cross(t)
    }
    /// Local axes of this rotation (columns of the rotation matrix).
    pub fn axes(self) -> [Vec3; 3] {
        [self.rotate(Vec3::X), self.rotate(Vec3::Y), self.rotate(Vec3::Z)]
    }
}

/// Column-major 4x4 matrix (`m[col * 4 + row]`), OpenGL/Vulkan style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ]);

    pub fn mul_mat(self, other: Mat4) -> Mat4 {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.0[k * 4 + row] * other.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Mat4(out)
    }

    /// Transform a point, returning (xyz, w) before perspective divide.
    pub fn transform_point(self, p: Vec3) -> (Vec3, f32) {
        let m = &self.0;
        (
            Vec3::new(
                m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
                m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
                m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
            ),
            m[3] * p.x + m[7] * p.y + m[11] * p.z + m[15],
        )
    }

    /// Right-handed perspective projection, NDC z in [-1, 1].
    pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fov_y_rad * 0.5).tan();
        let mut m = [0.0f32; 16];
        m[0] = f / aspect.max(f32::EPSILON);
        m[5] = f;
        m[10] = (far + near) / (near - far);
        m[11] = -1.0;
        m[14] = (2.0 * far * near) / (near - far);
        Mat4(m)
    }

    /// Right-handed look-at view matrix.
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
        let fwd = (target - eye).normalized();
        let right = fwd.cross(up).normalized();
        let true_up = right.cross(fwd);
        let mut m = Mat4::IDENTITY.0;
        m[0] = right.x;
        m[4] = right.y;
        m[8] = right.z;
        m[1] = true_up.x;
        m[5] = true_up.y;
        m[9] = true_up.z;
        m[2] = -fwd.x;
        m[6] = -fwd.y;
        m[10] = -fwd.z;
        m[12] = -right.dot(eye);
        m[13] = -true_up.dot(eye);
        m[14] = fwd.dot(eye);
        Mat4(m)
    }

    /// Project a world point to screen pixels inside `viewport`.
    /// `None` when behind the camera (w <= 0).
    pub fn project(self, p: Vec3, viewport: Rect) -> Option<Vec2> {
        let (clip, w) = self.transform_point(p);
        if w <= f32::EPSILON {
            return None;
        }
        let ndc = clip * (1.0 / w);
        Some(Vec2::new(
            viewport.min.x + (ndc.x * 0.5 + 0.5) * viewport.width(),
            viewport.min.y + (0.5 - ndc.y * 0.5) * viewport.height(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quat_rotates_and_axes() {
        let q = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
        let v = q.rotate(Vec3::X);
        assert!(v.x.abs() < 1e-5 && (v.y - 1.0).abs() < 1e-5);
        let axes = Quat::IDENTITY.axes();
        assert_eq!(axes, [Vec3::X, Vec3::Y, Vec3::Z]);
        assert_eq!(Vec3::ZERO.normalized(), Vec3::ZERO);
    }

    #[test]
    fn projection_identity_and_perspective() {
        let vp = Rect::from_pos_size(Vec2::ZERO, Vec2::new(800.0, 600.0));
        let center = Mat4::IDENTITY.project(Vec3::ZERO, vp).unwrap();
        assert_eq!(center, Vec2::new(400.0, 300.0));
        let view = Mat4::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective(1.0, 800.0 / 600.0, 0.1, 100.0);
        let vp_mat = proj.mul_mat(view);
        let c = vp_mat.project(Vec3::ZERO, vp).unwrap();
        assert!((c.x - 400.0).abs() < 0.01 && (c.y - 300.0).abs() < 0.01);
        // Behind the camera.
        assert!(vp_mat.project(Vec3::new(0.0, 0.0, 10.0), vp).is_none());
    }
}
