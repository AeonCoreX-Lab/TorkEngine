//! Sight: view cone + range + line-of-sight against occluders,
//! with an awareness build-up rate (closer / more central targets
//! are noticed faster — the standard stealth-game model).

use crate::geometry::{segments_intersect, Segment, Vec2};

#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub range_m: f32,
    /// Half-angle of the view cone, radians.
    pub half_fov_rad: f32,
    /// Peripheral range where targets are seen regardless of cone
    /// (very close = felt/heard movement).
    pub proximity_radius_m: f32,
}

impl Default for Sight {
    fn default() -> Self {
        Sight {
            range_m: 40.0,
            half_fov_rad: 1.05, // ~60 degrees each side
            proximity_radius_m: 2.0,
        }
    }
}

/// Unobstructed straight line between two points?
pub fn line_of_sight(from: Vec2, to: Vec2, occluders: &[Segment]) -> bool {
    !occluders
        .iter()
        .any(|seg| segments_intersect(from, to, seg.a, seg.b))
}

/// Can the observer see the target right now?
/// `facing` need not be normalised.
pub fn can_see(
    sight: &Sight,
    observer: Vec2,
    facing: Vec2,
    target: Vec2,
    occluders: &[Segment],
) -> bool {
    visibility(sight, observer, facing, target, occluders) > 0.0
}

/// Visibility strength 0..1: 0 = unseen, 1 = close and centred.
/// Falls off with distance and cone angle; use as awareness
/// build-up rate (awareness += visibility * dt / notice_time).
pub fn visibility(
    sight: &Sight,
    observer: Vec2,
    facing: Vec2,
    target: Vec2,
    occluders: &[Segment],
) -> f32 {
    let to_target = target - observer;
    let dist = to_target.length();
    if dist > sight.range_m {
        return 0.0;
    }
    if !line_of_sight(observer, target, occluders) {
        return 0.0;
    }
    if dist <= sight.proximity_radius_m {
        return 1.0;
    }
    let cos_angle = facing.normalized().dot(to_target.normalized());
    let cos_half_fov = sight.half_fov_rad.cos();
    if cos_angle < cos_half_fov {
        return 0.0;
    }
    // Centre-weighted, distance-weighted.
    let angle_factor = (cos_angle - cos_half_fov) / (1.0 - cos_half_fov).max(1e-6);
    let dist_factor = 1.0 - (dist / sight.range_m).powi(2);
    (0.25 + 0.75 * angle_factor) * dist_factor.clamp(0.0, 1.0)
}
