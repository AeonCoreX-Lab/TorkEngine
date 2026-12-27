//! The 3D scene the cascade solver traces against: emissive /
//! occluder geometry plus the interval-trace interface.
//!
//! Two backends implement [`IntervalScene`]:
//!
//! - [`Scene3D`]: analytic sphere / axis-aligned-box occluders
//!   (albedo + emissive, shared with the brick grid) traced with
//!   exact ray intersection. This is the reference backend — hits,
//!   normals and distances are exact, so solver tests can assert
//!   tight numbers.
//! - [`BrickGrid`]: the sparse voxel SDF brick grid (Brixelizer-
//!   style, see `brick`), traced by sphere tracing. This is the
//!   engine-facing backend: whatever bakes into bricks (today
//!   analytic occluders, later voxelised meshes) feeds the same
//!   solver unchanged. Distances/normals carry voxel resolution.
//!
//! A hit reports everything diffuse shading needs: distance, point,
//! normal, albedo, emissive. Outgoing radiance at a hit is
//! `emissive + albedo/pi * E` where `E` is incident irradiance from
//! the previous solver iteration (multi-bounce feedback, see
//! `solver`); the scene itself only answers geometry + material.
//!
//! Own implementation; no external code.

use crate::brick::BrickGrid;
use crate::math::Vec3;
use crate::occluder::{scene_sdf, Occluder, OccluderShape};
use crate::trace::sphere_trace;

/// One surface hit along a ray interval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneHit {
    /// Distance from the ray origin (world units, unit direction).
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
    pub albedo: Vec3,
    pub emissive: Vec3,
}

/// Geometry the cascade solver can trace interval rays against and
/// query signed distance from (for probe classification/relocation).
pub trait IntervalScene {
    /// Nearest hit with distance in `(t_min, t_max]`, if any.
    /// `dir` need not be normalised.
    fn trace_interval(&self, origin: Vec3, dir: Vec3, t_min: f32, t_max: f32)
        -> Option<SceneHit>;

    /// Signed distance to the nearest surface (negative inside
    /// geometry). Backends may return a conservative bound in far
    /// empty space (the brick grid reports its narrow band).
    fn sdf(&self, point: Vec3) -> f32;

    /// Surface-normal estimate at `point` (SDF gradient direction).
    fn gradient_normal(&self, point: Vec3) -> Vec3 {
        let e = 1e-3;
        let dx = self.sdf(point + Vec3::new(e, 0.0, 0.0))
            - self.sdf(point - Vec3::new(e, 0.0, 0.0));
        let dy = self.sdf(point + Vec3::new(0.0, e, 0.0))
            - self.sdf(point - Vec3::new(0.0, e, 0.0));
        let dz = self.sdf(point + Vec3::new(0.0, 0.0, e))
            - self.sdf(point - Vec3::new(0.0, 0.0, e));
        Vec3::new(dx, dy, dz).normalized()
    }
}

/// Analytic emissive/occluder scene: spheres and axis-aligned boxes
/// with albedo + emissive, plus a uniform background radiance for
/// rays that leave the farthest cascade interval.
#[derive(Clone, Debug, Default)]
pub struct Scene3D {
    pub occluders: Vec<Occluder>,
    pub background: Vec3,
}

impl Scene3D {
    pub fn new(background: Vec3) -> Self {
        Self {
            occluders: Vec::new(),
            background,
        }
    }

    pub fn add(&mut self, occluder: Occluder) {
        self.occluders.push(occluder);
    }

    /// Emissive sphere helper.
    pub fn add_emissive_sphere(&mut self, center: Vec3, radius: f32, emissive: Vec3) {
        self.add(Occluder::sphere(center, radius).with_emissive(emissive));
    }

    /// Diffuse box helper (floor / wall / block).
    pub fn add_diffuse_box(&mut self, min: Vec3, max: Vec3, albedo: Vec3) {
        self.add(Occluder::box_min_max(min, max).with_albedo(albedo));
    }
}

impl IntervalScene for Scene3D {
    fn trace_interval(
        &self,
        origin: Vec3,
        dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<SceneHit> {
        let dir = dir.normalized();
        if dir == Vec3::ZERO || t_max <= t_min {
            return None;
        }
        let mut best: Option<SceneHit> = None;
        for occ in &self.occluders {
            if let Some(span) = ray_occluder_span(origin, dir, occ) {
                // The interval is blocked if the shape's span along
                // the ray overlaps (t_min, t_max] — including a shape
                // that already covers t_min (entry before the band,
                // exit inside it), which must not leak.
                if span.exit > t_min && span.enter <= t_max {
                    let t = span.enter.max(t_min + 1e-6);
                    if t <= t_max && best.map_or(true, |b| t < b.distance) {
                        best = Some(SceneHit {
                            distance: t,
                            point: origin + dir * t,
                            normal: span.enter_normal,
                            albedo: occ.albedo,
                            emissive: occ.emissive,
                        });
                    }
                }
            }
        }
        best
    }

    fn sdf(&self, point: Vec3) -> f32 {
        scene_sdf(&self.occluders, point).0
    }
}

/// Ray/shape span along the ray: entry and exit parameters (entry
/// may be negative when the origin is inside) and the entry face's
/// outward normal.
struct RaySpan {
    enter: f32,
    exit: f32,
    enter_normal: Vec3,
}

/// Exact ray vs one occluder span. Interval overlap is judged by the
/// caller, so a shape covering the interval start still blocks it.
fn ray_occluder_span(origin: Vec3, dir: Vec3, occ: &Occluder) -> Option<RaySpan> {
    const EPS: f32 = 1e-6;
    match occ.shape {
        OccluderShape::Sphere { center, radius } => {
            let oc = origin - center;
            let b = oc.dot(dir);
            let c = oc.dot(oc) - radius * radius;
            let disc = b * b - c;
            if disc < 0.0 {
                return None;
            }
            let s = disc.sqrt();
            let enter = -b - s;
            let exit = -b + s;
            if exit <= EPS {
                return None;
            }
            let point = origin + dir * enter.max(0.0);
            // From inside, the entry point is behind us; report the
            // normal facing back along the ray at the origin side.
            let normal = if enter > 0.0 {
                (point - center).normalized()
            } else {
                dir * -1.0
            };
            Some(RaySpan { enter, exit, enter_normal: normal })
        }
        OccluderShape::Box { min, max } => {
            // Slab method, tracking which slab gives the entry face.
            let o = origin.to_array();
            let d = dir.to_array();
            let lo = min.to_array();
            let hi = max.to_array();
            let mut t_near = f32::NEG_INFINITY;
            let mut t_far = f32::INFINITY;
            let mut near_axis = 0usize;
            for axis in 0..3 {
                if d[axis].abs() < EPS {
                    if o[axis] < lo[axis] || o[axis] > hi[axis] {
                        return None;
                    }
                    continue;
                }
                let inv = 1.0 / d[axis];
                let mut t0 = (lo[axis] - o[axis]) * inv;
                let mut t1 = (hi[axis] - o[axis]) * inv;
                if t0 > t1 {
                    std::mem::swap(&mut t0, &mut t1);
                }
                if t0 > t_near {
                    t_near = t0;
                    near_axis = axis;
                }
                if t1 < t_far {
                    t_far = t1;
                }
                if t_near > t_far {
                    return None;
                }
            }
            if t_far <= EPS {
                return None;
            }
            let mut n = [0.0f32; 3];
            n[near_axis] = if d[near_axis] > 0.0 { -1.0 } else { 1.0 };
            Some(RaySpan {
                enter: t_near,
                exit: t_far,
                enter_normal: Vec3::from_array(n),
            })
        }
    }
}

impl IntervalScene for BrickGrid {
    fn trace_interval(
        &self,
        origin: Vec3,
        dir: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<SceneHit> {
        let dir = dir.normalized();
        if dir == Vec3::ZERO || t_max <= t_min {
            return None;
        }
        // Sphere-trace only the interval's segment. Starting the
        // march at t_min means geometry before the interval (owned
        // by lower cascades) cannot block this band — but a segment
        // start already inside geometry reports an immediate hit at
        // t_min, which is the conservative choice for a band whose
        // start is buried.
        let start = origin + dir * t_min.max(0.0);
        let mut hit = sphere_trace(self, start, dir, t_max - t_min.max(0.0))?;
        if hit.distance <= 0.0 && self.sample_sdf(start) >= 0.0 && dir.dot(hit.normal) > 0.0 {
            // Segment start sits within the hit epsilon of a surface
            // the ray is leaving: not a block. Re-march past it.
            let step = self.voxel_size();
            let retry = sphere_trace(self, start + dir * step, dir, t_max - t_min.max(0.0) - step)?;
            hit = crate::trace::RayHit { distance: hit.distance + step + retry.distance, ..retry };
        }
        Some(SceneHit {
            distance: t_min.max(0.0) + hit.distance,
            point: hit.point,
            normal: hit.normal,
            albedo: hit.albedo,
            emissive: hit.emissive,
        })
    }

    fn sdf(&self, point: Vec3) -> f32 {
        self.sample_sdf(point)
    }

    fn gradient_normal(&self, point: Vec3) -> Vec3 {
        self.sample_normal(point)
    }
}
