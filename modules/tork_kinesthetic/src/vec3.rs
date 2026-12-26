//! Minimal `f32` vector / quaternion / rigid transform (Y-up),
//! shared by this crate only. Uniform scale only — soldier and
//! vehicle attachment never needs non-uniform scale, and keeping
//! it out keeps compose/inverse exact and cheap.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    pub const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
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

    pub fn length_xz(self) -> f32 {
        (self.x * self.x + self.z * self.z).sqrt()
    }

    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l <= f32::EPSILON {
            Vec3::ZERO
        } else {
            self * (1.0 / l)
        }
    }

    pub fn distance(self, o: Vec3) -> f32 {
        (self - o).length()
    }

    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        self + (o - self) * t.clamp(0.0, 1.0)
    }

    /// Rotate around the Y axis by `yaw` radians (counter-
    /// clockwise seen from above, matching `Quat::from_yaw`).
    pub fn rotated_yaw(self, yaw: f32) -> Vec3 {
        let (s, c) = yaw.sin_cos();
        Vec3::new(self.x * c + self.z * s, self.y, -self.x * s + self.z * c)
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

/// Unit quaternion, `(x, y, z, w)`.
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
    pub const IDENTITY: Quat = Quat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub fn from_yaw(yaw: f32) -> Self {
        let (s, c) = (yaw * 0.5).sin_cos();
        Quat {
            x: 0.0,
            y: s,
            z: 0.0,
            w: c,
        }
    }

    /// Yaw (heading) of this rotation, in `(-π, π]`. Exact for
    /// yaw-only rotations; for general rotations it is the heading
    /// of the rotated forward axis projected on the ground plane.
    pub fn to_yaw(self) -> f32 {
        let fwd = self.rotate(Vec3::new(0.0, 0.0, -1.0));
        (-fwd.x).atan2(-fwd.z)
    }

    pub fn normalized(self) -> Self {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l <= f32::EPSILON {
            Self::IDENTITY
        } else {
            Quat {
                x: self.x / l,
                y: self.y / l,
                z: self.z / l,
                w: self.w / l,
            }
        }
    }

    pub fn conjugate(self) -> Self {
        Quat {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    /// Hamilton product: `self * o` applies `o` first, then `self`.
    pub fn mul_quat(self, o: Quat) -> Quat {
        Quat {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
        .normalized()
    }

    pub fn rotate(self, v: Vec3) -> Vec3 {
        let qv = Vec3::new(self.x, self.y, self.z);
        let t = qv.cross(v) * 2.0;
        v + t * self.w + qv.cross(t)
    }

    /// Normalised lerp — fine for the small angles between
    /// network snapshots; not a constant-angular-velocity slerp.
    pub fn nlerp(self, o: Quat, t: f32) -> Quat {
        let t = t.clamp(0.0, 1.0);
        // Take the short way around.
        let sign = if self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w < 0.0 {
            -1.0
        } else {
            1.0
        };
        Quat {
            x: self.x + (o.x * sign - self.x) * t,
            y: self.y + (o.y * sign - self.y) * t,
            z: self.z + (o.z * sign - self.z) * t,
            w: self.w + (o.w * sign - self.w) * t,
        }
        .normalized()
    }
}

/// Rigid transform with uniform scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };

    pub fn new(position: Vec3, rotation: Quat) -> Self {
        Self {
            position,
            rotation,
            scale: 1.0,
        }
    }

    pub fn from_yaw(position: Vec3, yaw: f32) -> Self {
        Self::new(position, Quat::from_yaw(yaw))
    }

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.position + self.rotation.rotate(p * self.scale)
    }

    pub fn transform_direction(&self, d: Vec3) -> Vec3 {
        self.rotation.rotate(d)
    }

    /// Parent ∘ child: the child's world transform when `self`
    /// is the parent's world transform.
    pub fn compose(&self, child: &Transform) -> Transform {
        Transform {
            position: self.transform_point(child.position),
            rotation: self.rotation.mul_quat(child.rotation),
            scale: self.scale * child.scale,
        }
    }

    pub fn inverse(&self) -> Transform {
        let inv_rot = self.rotation.conjugate();
        let inv_scale = if self.scale.abs() > f32::EPSILON {
            1.0 / self.scale
        } else {
            1.0
        };
        Transform {
            position: inv_rot.rotate(self.position * (-inv_scale)),
            rotation: inv_rot,
            scale: inv_scale,
        }
    }

    /// Express a world point in this transform's local space.
    pub fn to_local(&self, world: Vec3) -> Vec3 {
        self.inverse().transform_point(world)
    }
}

/// Wrap an angle to `(-π, π]`.
pub fn wrap_angle(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut a = a % tau;
    if a > std::f32::consts::PI {
        a -= tau;
    } else if a <= -std::f32::consts::PI {
        a += tau;
    }
    a
}

/// Shortest-arc angle interpolation.
pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap_angle(a + wrap_angle(b - a) * t.clamp(0.0, 1.0))
}
