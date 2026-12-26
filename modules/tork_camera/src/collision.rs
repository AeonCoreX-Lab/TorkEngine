//! Arm collision: sweep a sphere of `radius` from the pivot toward the
//! desired camera position against caller-supplied obstacles and find
//! how far it can travel. Implemented as a ray against each obstacle
//! inflated by the radius (exact for planes, conservative at AABB
//! corners — the standard cheap approximation).

use crate::vec3::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }
    fn inflated(self, r: f32) -> Self {
        Self {
            min: Vec3::new(self.min.x - r, self.min.y - r, self.min.z - r),
            max: Vec3::new(self.max.x + r, self.max.y + r, self.max.z + r),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Obstacle {
    Aabb(Aabb),
    /// Infinite plane: points `p` with `normal · p = distance`.
    /// The camera must stay on the side the normal points to.
    Plane { normal: Vec3, distance: f32 },
}

/// Earliest fraction in `[0, 1]` along `origin + t * delta` where the
/// swept sphere first touches `obstacle`, or `None` if it clears.
/// Returns `Some(0.0)` if the sphere already overlaps at the origin.
pub fn sweep_fraction(origin: Vec3, delta: Vec3, radius: f32, obstacle: &Obstacle) -> Option<f32> {
    match obstacle {
        Obstacle::Aabb(aabb) => sweep_aabb(origin, delta, aabb.inflated(radius)),
        Obstacle::Plane { normal, distance } => {
            let n = normal.normalized();
            let start = n.dot(origin) - distance - radius;
            if start <= 0.0 {
                return Some(0.0);
            }
            let rate = n.dot(delta);
            if rate >= -1e-9 {
                return None; // moving away from / parallel to the plane
            }
            let t = -start / rate;
            if (0.0..=1.0).contains(&t) {
                Some(t)
            } else {
                None
            }
        }
    }
}

fn sweep_aabb(origin: Vec3, delta: Vec3, b: Aabb) -> Option<f32> {
    let o = [origin.x, origin.y, origin.z];
    let d = [delta.x, delta.y, delta.z];
    let lo = [b.min.x, b.min.y, b.min.z];
    let hi = [b.max.x, b.max.y, b.max.z];
    let mut t_min = 0.0f32;
    let mut t_max = 1.0f32;
    for axis in 0..3 {
        if d[axis].abs() < 1e-9 {
            if o[axis] < lo[axis] || o[axis] > hi[axis] {
                return None;
            }
        } else {
            let inv = 1.0 / d[axis];
            let mut t1 = (lo[axis] - o[axis]) * inv;
            let mut t2 = (hi[axis] - o[axis]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }
    Some(t_min)
}

/// Fraction of the arm that is clear of every obstacle, in `[0, 1]`.
pub fn clear_fraction(origin: Vec3, delta: Vec3, radius: f32, obstacles: &[Obstacle]) -> f32 {
    let mut clear = 1.0f32;
    for obstacle in obstacles {
        if let Some(t) = sweep_fraction(origin, delta, radius, obstacle) {
            clear = clear.min(t);
        }
    }
    clear.clamp(0.0, 1.0)
}
