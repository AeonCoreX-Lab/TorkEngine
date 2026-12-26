//! Balance estimation: centre of mass from body segments, support
//! polygon (convex hull of ground contact points, ground plane
//! XZ), and the signed margin of the COM projection inside that
//! polygon. Positive margin = balanced, negative = falling.

#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub mass_kg: f32,
    /// World position of the segment centre (x, y up, z).
    pub position: [f32; 3],
}

pub fn centre_of_mass(segments: &[Segment]) -> [f32; 3] {
    let total: f32 = segments.iter().map(|s| s.mass_kg).sum();
    if total <= 0.0 {
        return [0.0; 3];
    }
    let mut com = [0.0f32; 3];
    for s in segments {
        for axis in 0..3 {
            com[axis] += s.position[axis] * s.mass_kg / total;
        }
    }
    com
}

/// Convex hull (Andrew's monotone chain), points as [x, z].
/// Returns hull vertices counter-clockwise, no repeated last
/// point. Degenerate inputs (0/1/2 points) return as-is.
pub fn convex_hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = points.to_vec();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if pts.len() <= 2 {
        return pts;
    }
    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut lower: Vec<[f32; 2]> = Vec::new();
    for p in &pts {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0
        {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<[f32; 2]> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0
        {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Signed distance from the COM ground projection to the support
/// polygon edge: positive inside (stable, value = distance to
/// nearest edge), negative outside (falling, value = -distance
/// to polygon). With <3 contact points the polygon degenerates:
/// margin is -distance to the point/segment (never "inside").
pub fn support_margin(com: [f32; 3], contacts_xz: &[[f32; 2]]) -> f32 {
    if contacts_xz.is_empty() {
        return f32::NEG_INFINITY; // airborne
    }
    let p = [com[0], com[2]];
    let hull = convex_hull(contacts_xz);
    if hull.len() == 1 {
        return -dist(p, hull[0]);
    }
    if hull.len() == 2 {
        return -point_segment_distance(p, hull[0], hull[1]);
    }
    // Inside test + nearest edge distance (hull is CCW).
    let mut inside = true;
    let mut nearest = f32::INFINITY;
    for i in 0..hull.len() {
        let a = hull[i];
        let b = hull[(i + 1) % hull.len()];
        let edge = [b[0] - a[0], b[1] - a[1]];
        let to_p = [p[0] - a[0], p[1] - a[1]];
        if edge[0] * to_p[1] - edge[1] * to_p[0] < 0.0 {
            inside = false;
        }
        nearest = nearest.min(point_segment_distance(p, a, b));
    }
    if inside {
        nearest
    } else {
        -nearest
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn point_segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 < 1e-12 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
    dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalanceState {
    Balanced,
    /// COM near/outside the edge but recoverable.
    Staggering,
    /// COM far outside support or body too low: fallen.
    Fallen,
    Airborne,
}

/// Classify balance from margin + COM height + COM speed.
/// `recoverable_margin_m` is how far outside the polygon the
/// character can still catch itself (stepping range).
pub fn classify(
    margin_m: f32,
    com_height_m: f32,
    com_speed_m_s: f32,
    recoverable_margin_m: f32,
    min_standing_height_m: f32,
) -> BalanceState {
    if margin_m == f32::NEG_INFINITY {
        return BalanceState::Airborne;
    }
    if com_height_m < min_standing_height_m {
        return BalanceState::Fallen;
    }
    if margin_m >= 0.02 && com_speed_m_s < 2.5 {
        BalanceState::Balanced
    } else if margin_m >= -recoverable_margin_m {
        BalanceState::Staggering
    } else {
        BalanceState::Fallen
    }
}

/// Recovery strength 0..1: how hard the muscles should fight.
/// Full when balanced, fading as the margin goes unrecoverable
/// (a fallen character goes limp instead of jittering).
pub fn recovery_strength(margin_m: f32, recoverable_margin_m: f32) -> f32 {
    if margin_m >= 0.0 {
        1.0
    } else if margin_m <= -recoverable_margin_m.max(0.01) {
        0.08
    } else {
        1.0 + margin_m / recoverable_margin_m.max(0.01) * 0.92
    }
}
