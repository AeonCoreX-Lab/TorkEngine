//! Active balance: centre of mass, support polygon, and the
//! Linear Inverted Pendulum capture point. The capture point is
//! where a recovery step must land for the character to come to
//! rest over its feet; if it lies outside the support polygon the
//! character is falling and must step (or go down).

use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalanceState {
    /// Capture point inside support: can stand still.
    Balanced,
    /// Capture point outside support but within step reach.
    Staggering,
    /// Beyond step reach or CoM too low: going down.
    Fallen,
    /// No ground contact.
    Airborne,
}

#[derive(Clone, Copy, Debug)]
pub struct Balance {
    pub com: Vec3,
    pub com_vel: Vec3,
    pub capture_point: Vec3,
    /// Signed margin: positive = capture point inside support
    /// polygon by this many metres, negative = outside.
    pub margin: f32,
    pub state: BalanceState,
    /// Where a recovery step should land (ground plane).
    pub step_target: Vec3,
}

/// Capture point of an inverted pendulum of height `h`:
/// ξ = x + v·sqrt(h/g).
pub fn capture_point(com: Vec3, com_vel: Vec3, gravity: f32) -> Vec3 {
    let h = com.y.max(0.05);
    let omega = (gravity.max(0.1) / h).sqrt();
    let mut cp = com + com_vel.xz() * (1.0 / omega);
    cp.y = 0.0;
    cp
}

/// Signed distance from point `p` (XZ) to a convex polygon given
/// as XZ points in either winding: positive inside.
pub fn polygon_margin(p: Vec3, poly: &[Vec3]) -> f32 {
    if poly.is_empty() {
        return f32::NEG_INFINITY;
    }
    if poly.len() == 1 {
        return -p.xz().distance_xz(poly[0]);
    }
    if poly.len() == 2 {
        return -point_segment_distance_xz(p, poly[0], poly[1]);
    }
    // Winding sign from signed area.
    let mut area = 0.0f32;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        area += a.x * b.z - b.x * a.z;
    }
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut worst = f32::INFINITY;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let edge = (b - a).xz();
        let n = Vec3::new(-edge.z, 0.0, edge.x).normalized() * sign;
        // For CCW polygon (area>0 in XZ with Y-up right-handed,
        // interior is to the... ) — use signed distance to edge
        // line, positive on the interior side.
        let d = (p - a).xz().dot(n);
        worst = worst.min(d);
    }
    worst
}

fn point_segment_distance_xz(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = (b - a).xz();
    let t = if ab.dot(ab) > 1e-9 {
        ((p - a).xz().dot(ab) / ab.dot(ab)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.xz().distance_xz(a + ab * t)
}

impl Vec3 {
    pub fn distance_xz(self, o: Vec3) -> f32 {
        let d = (self - o).xz();
        d.length()
    }
}

/// Convex hull (XZ) of contact points, Andrew monotone chain.
/// Returns points in CCW order in the XZ plane.
pub fn support_polygon(points: &[Vec3]) -> Vec<Vec3> {
    let mut pts: Vec<Vec3> = points.iter().map(|p| Vec3::new(p.x, 0.0, p.z)).collect();
    pts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap().then(a.z.partial_cmp(&b.z).unwrap()));
    pts.dedup_by(|a, b| a.distance_xz(*b) < 1e-6);
    if pts.len() <= 2 {
        return pts;
    }
    let cross = |o: Vec3, a: Vec3, b: Vec3| (a.x - o.x) * (b.z - o.z) - (a.z - o.z) * (b.x - o.x);
    let mut lower: Vec<Vec3> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<Vec3> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Full balance evaluation. `contacts` are ground contact points
/// (feet), `step_reach` the furthest a recovery step can land
/// from the CoM ground projection, `standing_height` the rest
/// CoM height (below ~45% of it the character counts as down).
pub fn evaluate(
    com: Vec3,
    com_vel: Vec3,
    contacts: &[Vec3],
    gravity: f32,
    step_reach: f32,
    standing_height: f32,
) -> Balance {
    let cp = capture_point(com, com_vel, gravity);
    if contacts.is_empty() {
        return Balance {
            com,
            com_vel,
            capture_point: cp,
            margin: f32::NEG_INFINITY,
            state: BalanceState::Airborne,
            step_target: cp,
        };
    }
    let poly = support_polygon(contacts);
    // polygon_margin sign convention verified by tests; interior
    // distance for a 2-point support is negative (a line has no
    // interior) unless the capture point is near the segment.
    let margin = if poly.len() >= 3 {
        polygon_margin(cp, &poly)
    } else {
        // Feet side by side: treat support as a capsule of foot
        // radius around the segment.
        0.09 - point_segment_distance_xz(cp, poly[0], *poly.last().unwrap())
    };
    let down = com.y < standing_height * 0.45;
    let reach = cp.distance_xz(com);
    let state = if down || reach > step_reach {
        BalanceState::Fallen
    } else if margin >= 0.0 {
        BalanceState::Balanced
    } else {
        BalanceState::Staggering
    };
    Balance { com, com_vel, capture_point: cp, margin, state, step_target: cp }
}
