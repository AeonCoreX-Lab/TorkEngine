//! Vector / quaternion / TRS transform math, local to this crate.
//! Right-handed, +Y up, column-major matrices (glTF/Godot style).

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    pub const ONE: Vec3 = Vec3::new(1.0, 1.0, 1.0);
    pub const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    pub const Y: Vec3 = Vec3::new(0.0, 1.0, 0.0);
    pub const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l > 1e-8 {
            self * (1.0 / l)
        } else {
            Vec3::ZERO
        }
    }
    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        self + (o - self) * t
    }
    pub fn component_mul(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

/// Quaternion (x, y, z, w), Hamilton convention.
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

    pub fn axis_angle(axis: Vec3, angle: f32) -> Quat {
        let a = axis.normalized();
        if a == Vec3::ZERO {
            return Quat::IDENTITY;
        }
        let half = angle * 0.5;
        let s = half.sin();
        Quat { x: a.x * s, y: a.y * s, z: a.z * s, w: half.cos() }.normalized()
    }

    /// Shortest-arc rotation taking unit `from` to unit `to`.
    pub fn from_to(from: Vec3, to: Vec3) -> Quat {
        let f = from.normalized();
        let t = to.normalized();
        if f == Vec3::ZERO || t == Vec3::ZERO {
            return Quat::IDENTITY;
        }
        let d = f.dot(t).clamp(-1.0, 1.0);
        if d > 0.999_999 {
            return Quat::IDENTITY;
        }
        if d < -0.999_999 {
            // Opposite vectors: any perpendicular axis, π rotation.
            let axis = if f.x.abs() < 0.9 {
                Vec3::X.cross(f)
            } else {
                Vec3::Y.cross(f)
            };
            return Quat::axis_angle(axis, std::f32::consts::PI);
        }
        let axis = f.cross(t);
        Quat { x: axis.x, y: axis.y, z: axis.z, w: 1.0 + d }.normalized()
    }

    pub fn dot(self, o: Quat) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }
    pub fn normalized(self) -> Quat {
        let l = self.dot(self).sqrt();
        if l > 1e-8 {
            Quat { x: self.x / l, y: self.y / l, z: self.z / l, w: self.w / l }
        } else {
            Quat::IDENTITY
        }
    }
    pub fn conjugate(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }
    /// Inverse for unit quaternions.
    pub fn inverse(self) -> Quat {
        self.conjugate()
    }
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        v + qv.cross(qv.cross(v) + v * self.w) * 2.0
    }
    /// Spherical interpolation, shortest path.
    pub fn slerp(self, o: Quat, t: f32) -> Quat {
        let mut end = o;
        let mut d = self.dot(o);
        if d < 0.0 {
            end = Quat { x: -o.x, y: -o.y, z: -o.z, w: -o.w };
            d = -d;
        }
        if d > 0.9995 {
            return Quat {
                x: self.x + (end.x - self.x) * t,
                y: self.y + (end.y - self.y) * t,
                z: self.z + (end.z - self.z) * t,
                w: self.w + (end.w - self.w) * t,
            }
            .normalized();
        }
        let theta = d.clamp(-1.0, 1.0).acos();
        let sin_theta = theta.sin();
        let a = ((1.0 - t) * theta).sin() / sin_theta;
        let b = (t * theta).sin() / sin_theta;
        Quat {
            x: self.x * a + end.x * b,
            y: self.y * a + end.y * b,
            z: self.z * a + end.z * b,
            w: self.w * a + end.w * b,
        }
    }
    /// Normalized lerp (cheap blend primitive), shortest path.
    pub fn nlerp(self, o: Quat, t: f32) -> Quat {
        self.slerp(o, t) // slerp already falls back near-parallel;
                          // kept as one code path for correctness
    }
}

impl Mul for Quat {
    type Output = Quat;
    /// `self * o` applies `o` first, then `self`.
    fn mul(self, o: Quat) -> Quat {
        Quat {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
        .normalized()
    }
}

/// Translation / rotation / scale transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Transform::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    pub fn from_translation(t: Vec3) -> Transform {
        Transform { translation: t, ..Transform::IDENTITY }
    }

    /// Compose parent ∘ child. Non-uniform parent scale with
    /// rotated children shears in exact math; like most game
    /// runtimes (and ozz's SoaTransform), we approximate by
    /// component-wise scale multiplication — documented limit,
    /// fine for the uniform/near-uniform scales skeletons use.
    pub fn compose(self, child: Transform) -> Transform {
        Transform {
            translation: self.translation
                + self.rotation.rotate(child.translation.component_mul(self.scale)),
            rotation: self.rotation * child.rotation,
            scale: self.scale.component_mul(child.scale),
        }
    }

    pub fn transform_point(self, p: Vec3) -> Vec3 {
        self.translation + self.rotation.rotate(p.component_mul(self.scale))
    }

    pub fn lerp(self, o: Transform, t: f32) -> Transform {
        Transform {
            translation: self.translation.lerp(o.translation, t),
            rotation: self.rotation.slerp(o.rotation, t),
            scale: self.scale.lerp(o.scale, t),
        }
    }

    /// Column-major 4×4 (translation in elements 12..15), ready
    /// for skinning uniforms / Godot Basis+origin packing.
    pub fn to_matrix(self) -> [f32; 16] {
        let q = self.rotation.normalized();
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let (xx, yy, zz) = (x * x, y * y, z * z);
        let (xy, xz, yz) = (x * y, x * z, y * z);
        let (wx, wy, wz) = (w * x, w * y, w * z);
        let s = self.scale;
        [
            (1.0 - 2.0 * (yy + zz)) * s.x,
            2.0 * (xy + wz) * s.x,
            2.0 * (xz - wy) * s.x,
            0.0,
            2.0 * (xy - wz) * s.y,
            (1.0 - 2.0 * (xx + zz)) * s.y,
            2.0 * (yz + wx) * s.y,
            0.0,
            2.0 * (xz + wy) * s.z,
            2.0 * (yz - wx) * s.z,
            (1.0 - 2.0 * (xx + yy)) * s.z,
            0.0,
            self.translation.x,
            self.translation.y,
            self.translation.z,
            1.0,
        ]
    }
}
