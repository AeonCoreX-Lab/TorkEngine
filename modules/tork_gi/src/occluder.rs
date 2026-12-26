//! Analytic occluders the brick grid is baked from: spheres and
//! axis-aligned boxes, each with albedo and emissive colour.

use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OccluderShape {
    Sphere { center: Vec3, radius: f32 },
    /// Axis-aligned box given by its min/max corners.
    Box { min: Vec3, max: Vec3 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occluder {
    pub shape: OccluderShape,
    pub albedo: Vec3,
    pub emissive: Vec3,
}

impl Occluder {
    pub fn sphere(center: Vec3, radius: f32) -> Self {
        Self {
            shape: OccluderShape::Sphere {
                center,
                radius: radius.max(0.0),
            },
            albedo: Vec3::ONE,
            emissive: Vec3::ZERO,
        }
    }

    pub fn box_min_max(min: Vec3, max: Vec3) -> Self {
        Self {
            shape: OccluderShape::Box {
                min: Vec3::new(min.x.min(max.x), min.y.min(max.y), min.z.min(max.z)),
                max: Vec3::new(min.x.max(max.x), min.y.max(max.y), min.z.max(max.z)),
            },
            albedo: Vec3::ONE,
            emissive: Vec3::ZERO,
        }
    }

    pub fn with_albedo(mut self, albedo: Vec3) -> Self {
        self.albedo = albedo;
        self
    }

    pub fn with_emissive(mut self, emissive: Vec3) -> Self {
        self.emissive = emissive;
        self
    }

    /// Exact signed distance: negative inside, positive outside.
    pub fn sdf(&self, p: Vec3) -> f32 {
        match self.shape {
            OccluderShape::Sphere { center, radius } => (p - center).length() - radius,
            OccluderShape::Box { min, max } => {
                // Standard AABB SDF: outside term is the distance to the
                // clamped point, inside term is the (negative) distance
                // to the closest face.
                let center = (min + max) * 0.5;
                let half = (max - min) * 0.5;
                let q = Vec3::new(
                    (p.x - center.x).abs() - half.x,
                    (p.y - center.y).abs() - half.y,
                    (p.z - center.z).abs() - half.z,
                );
                let outside = Vec3::new(q.x.max(0.0), q.y.max(0.0), q.z.max(0.0)).length();
                let inside = q.x.max(q.y).max(q.z).min(0.0);
                outside + inside
            }
        }
    }

    /// World-space bounds of the shape (for brick allocation tests).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        match self.shape {
            OccluderShape::Sphere { center, radius } => {
                (center - Vec3::splat(radius), center + Vec3::splat(radius))
            }
            OccluderShape::Box { min, max } => (min, max),
        }
    }
}

/// Signed distance to the nearest occluder plus that occluder's index.
/// Returns `f32::INFINITY` distance for an empty scene.
pub fn scene_sdf(occluders: &[Occluder], p: Vec3) -> (f32, Option<usize>) {
    let mut best = f32::INFINITY;
    let mut best_idx = None;
    for (i, occ) in occluders.iter().enumerate() {
        let d = occ.sdf(p);
        if d < best {
            best = d;
            best_idx = Some(i);
        }
    }
    (best, best_idx)
}
