//! Sphere-tracing ray queries against the brick SDF, plus an
//! SDF ambient-occlusion estimate.

use crate::brick::BrickGrid;
use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Distance along the ray to the surface.
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
    pub albedo: Vec3,
    pub emissive: Vec3,
    /// Sphere-trace steps taken (cost diagnostic).
    pub steps: u32,
}

/// Sphere-trace `origin + t * dir` through the brick grid.
/// `dir` need not be normalised; distances are in world units along
/// the normalised direction. Returns `None` on miss within
/// `max_distance`.
///
/// Steps use 90% of the sampled distance to stay safe against
/// trilinear interpolation error, with a floor of a quarter voxel so
/// grazing rays still make progress.
pub fn sphere_trace(
    grid: &BrickGrid,
    origin: Vec3,
    dir: Vec3,
    max_distance: f32,
) -> Option<RayHit> {
    let dir = dir.normalized();
    if dir == Vec3::ZERO || max_distance <= 0.0 {
        return None;
    }
    let hit_eps = grid.voxel_size() * 0.5;
    let min_step = grid.voxel_size() * 0.25;
    let mut t = 0.0f32;
    let mut steps = 0u32;
    // Hard cap so a pathological ray always terminates.
    let max_steps = 4096;
    while t <= max_distance && steps < max_steps {
        let p = origin + dir * t;
        let d = grid.sample_sdf(p);
        steps += 1;
        if d < hit_eps {
            // Refine: if we started (or stepped) inside, report the
            // current point; the normal still comes from the gradient.
            let (albedo, emissive) = grid.sample_material(p);
            return Some(RayHit {
                distance: t,
                point: p,
                normal: grid.sample_normal(p),
                albedo,
                emissive,
                steps,
            });
        }
        t += (d * 0.9).max(min_step);
    }
    None
}

/// Ambient occlusion from the SDF: march along the normal in
/// `samples` steps of `step_size` and accumulate how much geometry
/// intrudes into the free space each step expects. Returns 1.0 for
/// fully open, approaching 0.0 in a tight corner. `strength` scales
/// the darkening.
pub fn ambient_occlusion(
    grid: &BrickGrid,
    point: Vec3,
    normal: Vec3,
    samples: u32,
    step_size: f32,
    strength: f32,
) -> f32 {
    let normal = normal.normalized();
    if normal == Vec3::ZERO || samples == 0 || step_size <= 0.0 {
        return 1.0;
    }
    let mut occlusion = 0.0f32;
    let mut weight = 1.0f32;
    for i in 1..=samples {
        let dist = step_size * i as f32;
        let d = grid.sample_sdf(point + normal * dist);
        // Intrusion: how much closer the surface is than the march
        // distance. Zero when the way is clear.
        occlusion += (dist - d).max(0.0) * weight;
        weight *= 0.7;
    }
    (1.0 - strength * occlusion / step_size).clamp(0.0, 1.0)
}

/// Convenience defaults: 5 steps of two voxels, strength 0.35.
pub fn ambient_occlusion_default(grid: &BrickGrid, point: Vec3, normal: Vec3) -> f32 {
    ambient_occlusion(grid, point, normal, 5, grid.voxel_size() * 2.0, 0.35)
}
