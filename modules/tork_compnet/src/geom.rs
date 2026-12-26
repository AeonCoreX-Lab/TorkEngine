//! Minimal 3D geometry for hit validation and line-of-sight tests.
//!
//! Deliberately small: vectors, rays, and three hitbox shapes (sphere,
//! capsule, axis-aligned box). This is server-side validation geometry,
//! not a physics engine — TorkEngine's physics module owns collision
//! response; this module only answers "did this ray pass through this
//! volume, and at what distance".

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn length_squared(self) -> f32 {
        self.dot(self)
    }

    /// Unit vector, or `ZERO` for a (near-)zero vector.
    pub fn normalized(self) -> Vec3 {
        let len = self.length();
        if len < 1e-9 {
            Vec3::ZERO
        } else {
            self * (1.0 / len)
        }
    }

    pub fn lerp(self, other: Vec3, t: f32) -> Vec3 {
        self + (other - self) * t
    }

    pub fn distance_to(self, other: Vec3) -> f32 {
        (self - other).length()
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
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

/// A hitscan ray. `dir` is normalised on construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, dir: Vec3) -> Self {
        Ray {
            origin,
            dir: dir.normalized(),
        }
    }

    pub fn point_at(&self, distance: f32) -> Vec3 {
        self.origin + self.dir * distance
    }
}

/// Hitbox volume shapes. Capsules suit limbs/torso, spheres suit heads,
/// boxes suit simple props or coarse player bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Sphere { center: Vec3, radius: f32 },
    Capsule { a: Vec3, b: Vec3, radius: f32 },
    Aabb { min: Vec3, max: Vec3 },
}

impl Shape {
    /// Centre of the volume (for interpolation/debug).
    pub fn center(&self) -> Vec3 {
        match *self {
            Shape::Sphere { center, .. } => center,
            Shape::Capsule { a, b, .. } => (a + b) * 0.5,
            Shape::Aabb { min, max } => (min + max) * 0.5,
        }
    }

    /// Interpolate towards `other` (same variant expected; if the
    /// variants differ, returns `self` — hitbox layout must not change
    /// between snapshots of the same player).
    pub fn lerp(&self, other: &Shape, t: f32) -> Shape {
        match (*self, *other) {
            (
                Shape::Sphere {
                    center: c0,
                    radius: r0,
                },
                Shape::Sphere {
                    center: c1,
                    radius: r1,
                },
            ) => Shape::Sphere {
                center: c0.lerp(c1, t),
                radius: r0 + (r1 - r0) * t,
            },
            (
                Shape::Capsule {
                    a: a0,
                    b: b0,
                    radius: r0,
                },
                Shape::Capsule {
                    a: a1,
                    b: b1,
                    radius: r1,
                },
            ) => Shape::Capsule {
                a: a0.lerp(a1, t),
                b: b0.lerp(b1, t),
                radius: r0 + (r1 - r0) * t,
            },
            (
                Shape::Aabb { min: mn0, max: mx0 },
                Shape::Aabb { min: mn1, max: mx1 },
            ) => Shape::Aabb {
                min: mn0.lerp(mn1, t),
                max: mx0.lerp(mx1, t),
            },
            _ => *self,
        }
    }

    /// Nearest intersection distance along `ray`, if the ray enters the
    /// volume within `[0, max_distance]`. A ray starting inside the
    /// volume reports `Some(0.0)`.
    pub fn ray_hit(&self, ray: &Ray, max_distance: f32) -> Option<f32> {
        let t = match *self {
            Shape::Sphere { center, radius } => ray_sphere(ray, center, radius)?,
            Shape::Capsule { a, b, radius } => ray_capsule(ray, a, b, radius)?,
            Shape::Aabb { min, max } => ray_aabb(ray, min, max)?,
        };
        if t <= max_distance {
            Some(t.max(0.0))
        } else {
            None
        }
    }

    /// Does the segment `from..to` pass through this volume? Used for
    /// line-of-sight occlusion against wall boxes.
    pub fn segment_intersects(&self, from: Vec3, to: Vec3) -> bool {
        let delta = to - from;
        let len = delta.length();
        if len < 1e-9 {
            return false;
        }
        let ray = Ray::new(from, delta);
        // Shrink slightly so a target standing flush against a wall is
        // not occluded by the wall face it touches.
        self.ray_hit(&ray, len - 1e-4).is_some()
    }
}

fn ray_sphere(ray: &Ray, center: Vec3, radius: f32) -> Option<f32> {
    let oc = ray.origin - center;
    let b = oc.dot(ray.dir);
    let c = oc.length_squared() - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let sqrt_disc = disc.sqrt();
    let t0 = -b - sqrt_disc;
    if t0 >= 0.0 {
        return Some(t0);
    }
    let t1 = -b + sqrt_disc;
    if t1 >= 0.0 {
        return Some(0.0); // origin inside
    }
    None
}

fn ray_capsule(ray: &Ray, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    // End-cap spheres plus the cylindrical body between them.
    let mut best: Option<f32> = None;
    let mut consider = |t: Option<f32>| {
        if let Some(t) = t {
            if best.map_or(true, |cur| t < cur) {
                best = Some(t);
            }
        }
    };
    consider(ray_sphere(ray, a, radius));
    consider(ray_sphere(ray, b, radius));

    let axis = b - a;
    let axis_len_sq = axis.length_squared();
    if axis_len_sq > 1e-12 {
        let axis_dir = axis * (1.0 / axis_len_sq.sqrt());
        // Project ray onto the plane perpendicular to the axis and solve
        // the 2D circle intersection there.
        let d_perp = ray.dir - axis_dir * ray.dir.dot(axis_dir);
        let oc = ray.origin - a;
        let oc_perp = oc - axis_dir * oc.dot(axis_dir);
        let qa = d_perp.length_squared();
        if qa > 1e-12 {
            let qb = 2.0 * oc_perp.dot(d_perp);
            let qc = oc_perp.length_squared() - radius * radius;
            let disc = qb * qb - 4.0 * qa * qc;
            if disc >= 0.0 {
                let t = (-qb - disc.sqrt()) / (2.0 * qa);
                if t >= 0.0 {
                    let hit = ray.point_at(t);
                    let axial = (hit - a).dot(axis_dir);
                    let axis_len = axis_len_sq.sqrt();
                    if (0.0..=axis_len).contains(&axial) {
                        consider(Some(t));
                    }
                }
            }
        }
    }
    best
}

fn ray_aabb(ray: &Ray, min: Vec3, max: Vec3) -> Option<f32> {
    let mut t_min = 0.0f32;
    let mut t_max = f32::INFINITY;
    for (origin, dir, lo, hi) in [
        (ray.origin.x, ray.dir.x, min.x, max.x),
        (ray.origin.y, ray.dir.y, min.y, max.y),
        (ray.origin.z, ray.dir.z, min.z, max.z),
    ] {
        if dir.abs() < 1e-9 {
            if origin < lo || origin > hi {
                return None;
            }
        } else {
            let inv = 1.0 / dir;
            let mut t0 = (lo - origin) * inv;
            let mut t1 = (hi - origin) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_max < t_min {
                return None;
            }
        }
    }
    Some(t_min)
}

/// One named hitbox on a player (e.g. id 0 = head, 1 = torso).
/// `damage_multiplier` lets the game apply headshot multipliers without
/// this crate knowing game rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitbox {
    pub id: u32,
    pub shape: Shape,
    pub damage_multiplier: f32,
}

impl Hitbox {
    pub fn new(id: u32, shape: Shape, damage_multiplier: f32) -> Self {
        Hitbox {
            id,
            shape,
            damage_multiplier,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_hits_sphere_head_on_and_misses_offset() {
        let head = Shape::Sphere {
            center: Vec3::new(0.0, 1.7, 10.0),
            radius: 0.15,
        };
        let ray = Ray::new(Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 0.0, 1.0));
        let t = head.ray_hit(&ray, 100.0).unwrap();
        assert!((t - 9.85).abs() < 1e-4);
        let miss = Ray::new(Vec3::new(1.0, 1.7, 0.0), Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(head.ray_hit(&miss, 100.0), None);
        // Beyond max distance.
        assert_eq!(head.ray_hit(&ray, 5.0), None);
        // Behind the shooter.
        let behind = Ray::new(Vec3::new(0.0, 1.7, 20.0), Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(head.ray_hit(&behind, 100.0), None);
    }

    #[test]
    fn ray_hits_capsule_body_and_caps() {
        let torso = Shape::Capsule {
            a: Vec3::new(0.0, 0.9, 10.0),
            b: Vec3::new(0.0, 1.5, 10.0),
            radius: 0.25,
        };
        // Through the cylindrical body.
        let ray = Ray::new(Vec3::new(0.0, 1.2, 0.0), Vec3::new(0.0, 0.0, 1.0));
        let t = torso.ray_hit(&ray, 100.0).unwrap();
        assert!((t - 9.75).abs() < 1e-4);
        // Above the top cap centre but within cap radius.
        let high = Ray::new(Vec3::new(0.0, 1.65, 0.0), Vec3::new(0.0, 0.0, 1.0));
        assert!(torso.ray_hit(&high, 100.0).is_some());
        // Clearly above.
        let over = Ray::new(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(torso.ray_hit(&over, 100.0), None);
    }

    #[test]
    fn ray_hits_aabb_and_segment_occlusion() {
        let wall = Shape::Aabb {
            min: Vec3::new(-1.0, 0.0, 5.0),
            max: Vec3::new(1.0, 3.0, 5.5),
        };
        let ray = Ray::new(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0));
        // Ray at y=0 is on the box face boundary; use eye height instead.
        let eye = Ray::new(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(wall.ray_hit(&eye, 100.0), Some(5.0));
        let _ = ray;
        assert!(wall.segment_intersects(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 1.6, 10.0)));
        // Segment that stops before the wall does not intersect.
        assert!(!wall.segment_intersects(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 1.6, 4.0)));
        // Segment passing beside the wall.
        assert!(!wall.segment_intersects(Vec3::new(3.0, 1.6, 0.0), Vec3::new(3.0, 1.6, 10.0)));
    }

    #[test]
    fn shape_lerp_interpolates_centres() {
        let a = Shape::Sphere {
            center: Vec3::new(0.0, 0.0, 0.0),
            radius: 0.2,
        };
        let b = Shape::Sphere {
            center: Vec3::new(2.0, 0.0, 0.0),
            radius: 0.2,
        };
        assert_eq!(a.lerp(&b, 0.5).center(), Vec3::new(1.0, 0.0, 0.0));
    }
}
