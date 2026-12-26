//! Capsule colliders: the standard cheap body proxy for cloth/hair
//! (torso, upper arm, head, thigh...). Push-out is positional: a
//! particle inside the capsule is moved to the surface along the
//! shortest escape direction.

use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capsule {
    /// Segment start (one sphere centre).
    pub a: Vec3,
    /// Segment end (other sphere centre).
    pub b: Vec3,
    pub radius: f32,
}

impl Capsule {
    pub fn new(a: Vec3, b: Vec3, radius: f32) -> Self {
        Capsule { a, b, radius: radius.max(0.0) }
    }

    /// Sphere collider expressed as a degenerate capsule.
    pub fn sphere(centre: Vec3, radius: f32) -> Self {
        Capsule::new(centre, centre, radius)
    }

    /// Closest point on the capsule axis segment to `p`.
    pub fn closest_axis_point(&self, p: Vec3) -> Vec3 {
        let ab = self.b - self.a;
        let denom = ab.length_squared();
        if denom < 1e-12 {
            return self.a;
        }
        let t = ((p - self.a).dot(ab) / denom).clamp(0.0, 1.0);
        self.a + ab * t
    }

    /// Signed distance to the surface: negative inside.
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        p.distance(self.closest_axis_point(p)) - self.radius
    }

    /// If `p` is inside (within `skin` of the surface), return the
    /// pushed-out position on the surface. Otherwise `None`.
    /// A particle exactly on the axis has no escape direction; it is
    /// pushed along +Y as a deterministic fallback.
    pub fn push_out(&self, p: Vec3, skin: f32) -> Option<Vec3> {
        let axis_point = self.closest_axis_point(p);
        let offset = p - axis_point;
        let dist = offset.length();
        let target = self.radius + skin.max(0.0);
        if dist >= target {
            return None;
        }
        let dir = if dist < 1e-8 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            offset * (1.0 / dist)
        };
        Some(axis_point + dir * target)
    }
}
