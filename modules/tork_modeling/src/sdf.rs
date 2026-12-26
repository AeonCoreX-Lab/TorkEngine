//! Signed-distance fields and CSG-style booleans.
//!
//! Idea follows the Manifold library's CSG approach (elalish/manifold,
//! Apache-2.0 — expected; FFI binding is queued, see README), but this
//! is an independent implementation: shapes are analytic SDFs combined
//! with min/max algebra, then meshed by marching tetrahedra
//! (`crate::extract`). No Manifold code is used or copied.
//!
//! Sign convention: negative inside, zero on the surface, positive
//! outside. Boolean combinations of exact SDFs are exact in sign and
//! on the resulting surface, but the distance magnitude away from the
//! surface is a lower bound, not a true distance (standard CSG-SDF
//! caveat). Smooth union is not a true SDF at all; it is a blend field
//! whose zero set is the blended surface.

use crate::math::*;

/// A signed-distance shape tree. Clone-cheap enough for editor use;
/// evaluation is a recursive walk (keep trees modest, or flatten in
/// the editor layer).
#[derive(Clone, Debug, PartialEq)]
pub enum Sdf {
    /// Axis-aligned box centred at `center`, full `size`.
    Box { center: Vec3, size: Vec3 },
    Sphere { center: Vec3, radius: f32 },
    /// Finite cylinder along Y through `center`.
    Cylinder { center: Vec3, radius: f32, height: f32 },
    /// Capsule around segment `a`-`b`.
    Capsule { a: Vec3, b: Vec3, radius: f32 },
    /// Translate the child shape.
    Translate { offset: Vec3, child: Box<Sdf> },
    Union(Box<Sdf>, Box<Sdf>),
    Intersection(Box<Sdf>, Box<Sdf>),
    /// `a` minus `b`.
    Difference(Box<Sdf>, Box<Sdf>),
    /// Polynomial smooth-minimum blend with radius `k` (> 0).
    SmoothUnion { a: Box<Sdf>, b: Box<Sdf>, k: f32 },
}

impl Sdf {
    pub fn box_at(center: Vec3, size: Vec3) -> Self { Self::Box { center, size } }
    pub fn sphere_at(center: Vec3, radius: f32) -> Self { Self::Sphere { center, radius } }
    pub fn cylinder_at(center: Vec3, radius: f32, height: f32) -> Self {
        Self::Cylinder { center, radius, height }
    }
    pub fn capsule(a: Vec3, b: Vec3, radius: f32) -> Self { Self::Capsule { a, b, radius } }

    pub fn translated(self, offset: Vec3) -> Self {
        Self::Translate { offset, child: Box::new(self) }
    }
    pub fn union(self, other: Sdf) -> Self { Self::Union(Box::new(self), Box::new(other)) }
    pub fn intersection(self, other: Sdf) -> Self {
        Self::Intersection(Box::new(self), Box::new(other))
    }
    pub fn difference(self, other: Sdf) -> Self {
        Self::Difference(Box::new(self), Box::new(other))
    }
    pub fn smooth_union(self, other: Sdf, k: f32) -> Self {
        Self::SmoothUnion { a: Box::new(self), b: Box::new(other), k: k.max(1e-6) }
    }

    /// Signed distance (see module caveats) at `p`.
    pub fn eval(&self, p: Vec3) -> f32 {
        match self {
            Self::Box { center, size } => {
                let q = sub(p, *center);
                let h = scale(*size, 0.5);
                let d = [q[0].abs() - h[0], q[1].abs() - h[1], q[2].abs() - h[2]];
                let outside = length([d[0].max(0.0), d[1].max(0.0), d[2].max(0.0)]);
                let inside = d[0].max(d[1]).max(d[2]).min(0.0);
                outside + inside
            }
            Self::Sphere { center, radius } => length(sub(p, *center)) - radius,
            Self::Cylinder { center, radius, height } => {
                let q = sub(p, *center);
                let radial = (q[0] * q[0] + q[2] * q[2]).sqrt() - radius;
                let axial = q[1].abs() - height * 0.5;
                let outside = (radial.max(0.0).powi(2) + axial.max(0.0).powi(2)).sqrt();
                outside + radial.max(axial).min(0.0)
            }
            Self::Capsule { a, b, radius } => {
                let pa = sub(p, *a);
                let ba = sub(*b, *a);
                let denom = dot(ba, ba).max(f32::EPSILON);
                let t = (dot(pa, ba) / denom).clamp(0.0, 1.0);
                length(sub(pa, scale(ba, t))) - radius
            }
            Self::Translate { offset, child } => child.eval(sub(p, *offset)),
            Self::Union(a, b) => a.eval(p).min(b.eval(p)),
            Self::Intersection(a, b) => a.eval(p).max(b.eval(p)),
            Self::Difference(a, b) => a.eval(p).max(-b.eval(p)),
            Self::SmoothUnion { a, b, k } => {
                let (da, db) = (a.eval(p), b.eval(p));
                // Polynomial smooth minimum (standard formulation).
                let h = (0.5 + 0.5 * (db - da) / k).clamp(0.0, 1.0);
                db * (1.0 - h) + da * h - k * h * (1.0 - h)
            }
        }
    }

    pub fn contains(&self, p: Vec3) -> bool { self.eval(p) < 0.0 }

    /// Surface normal from the numeric gradient (central differences).
    pub fn normal(&self, p: Vec3) -> Vec3 {
        let e = 1e-3;
        let gx = self.eval(add(p, [e, 0.0, 0.0])) - self.eval(sub(p, [e, 0.0, 0.0]));
        let gy = self.eval(add(p, [0.0, e, 0.0])) - self.eval(sub(p, [0.0, e, 0.0]));
        let gz = self.eval(add(p, [0.0, 0.0, e])) - self.eval(sub(p, [0.0, 0.0, e]));
        normalize([gx, gy, gz])
    }

    /// Conservative axis-aligned bounds of the zero set. For
    /// intersection/difference this returns the first operand's bounds
    /// (still conservative); smooth union grows by `k/4`, the maximum
    /// bulge of the polynomial blend.
    pub fn bounds(&self) -> Aabb {
        match self {
            Self::Box { center, size } => {
                let h = scale(*size, 0.5);
                Aabb { min: sub(*center, h), max: add(*center, h) }
            }
            Self::Sphere { center, radius } => Aabb {
                min: sub(*center, [*radius; 3]),
                max: add(*center, [*radius; 3]),
            },
            Self::Cylinder { center, radius, height } => Aabb {
                min: [center[0] - radius, center[1] - height * 0.5, center[2] - radius],
                max: [center[0] + radius, center[1] + height * 0.5, center[2] + radius],
            },
            Self::Capsule { a, b, radius } => {
                let mut bb = Aabb::from_points(&[*a, *b]);
                bb.min = sub(bb.min, [*radius; 3]);
                bb.max = add(bb.max, [*radius; 3]);
                bb
            }
            Self::Translate { offset, child } => {
                let bb = child.bounds();
                Aabb { min: add(bb.min, *offset), max: add(bb.max, *offset) }
            }
            Self::Union(a, b) => {
                let (ba, bb) = (a.bounds(), b.bounds());
                Aabb {
                    min: [ba.min[0].min(bb.min[0]), ba.min[1].min(bb.min[1]), ba.min[2].min(bb.min[2])],
                    max: [ba.max[0].max(bb.max[0]), ba.max[1].max(bb.max[1]), ba.max[2].max(bb.max[2])],
                }
            }
            Self::Intersection(a, _) | Self::Difference(a, _) => a.bounds(),
            Self::SmoothUnion { a, b, k } => {
                Self::Union(a.clone(), b.clone()).bounds().padded(k * 0.25)
            }
        }
    }
}
