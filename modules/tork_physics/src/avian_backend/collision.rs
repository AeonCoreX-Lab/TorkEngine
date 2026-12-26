//! Contact generation for the Avian-style XPBD backend.
//!
//! Every collider is a *core* plus a radius: a sphere is a point
//! core, a capsule is a vertical segment core, a cuboid is a box
//! core with radius 0. A contact is `(normal, penetration)` with
//! the normal pointing from body A to body B. No rotation, so
//! cuboids are axis-aligned and capsule segments stay vertical.

use super::components::Collider;
use crate::Vec3;

pub type V = [f32; 3];

pub fn to_v(p: Vec3) -> V {
    [p.0, p.1, p.2]
}
pub fn to_vec3(p: V) -> Vec3 {
    Vec3(p[0], p[1], p[2])
}
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn length(a: V) -> f32 {
    dot(a, a).sqrt()
}

enum Core {
    Point(V),
    Segment(V, V),
    Box { center: V, half: V },
}

fn core(collider: &Collider, pos: V) -> (Core, f32) {
    match *collider {
        Collider::Sphere { radius } => (Core::Point(pos), radius),
        Collider::Capsule { half_height, radius } => (
            Core::Segment(
                [pos[0], pos[1] - half_height, pos[2]],
                [pos[0], pos[1] + half_height, pos[2]],
            ),
            radius,
        ),
        Collider::Cuboid { half_extents } => (
            Core::Box { center: pos, half: to_v(half_extents) },
            0.0,
        ),
    }
}

fn closest_on_segment(p: V, a: V, b: V) -> V {
    let ab = sub(b, a);
    let denom = dot(ab, ab);
    if denom <= f32::EPSILON {
        return a;
    }
    let t = (dot(sub(p, a), ab) / denom).clamp(0.0, 1.0);
    add(a, scale(ab, t))
}

/// Closest points between two segments (standard clamped
/// parametric solution; segments here are short and near-vertical).
fn segment_segment(a1: V, a2: V, b1: V, b2: V) -> (V, V) {
    let mut pa = closest_on_segment(b1, a1, a2);
    let mut pb = closest_on_segment(pa, b1, b2);
    // A few alternating projections converge for our shapes and
    // stay exact for parallel vertical capsules.
    for _ in 0..4 {
        pa = closest_on_segment(pb, a1, a2);
        pb = closest_on_segment(pa, b1, b2);
    }
    (pa, pb)
}

/// Contact between a point core (radius `r`) and a box core.
/// Returns `(normal from box to point, penetration)`.
fn point_box(p: V, r: f32, center: V, half: V) -> Option<(V, f32)> {
    let local = sub(p, center);
    let clamped = [
        local[0].clamp(-half[0], half[0]),
        local[1].clamp(-half[1], half[1]),
        local[2].clamp(-half[2], half[2]),
    ];
    if clamped != local {
        // Point outside the box.
        let delta = sub(local, clamped);
        let dist = length(delta);
        let pen = r - dist;
        if pen <= 0.0 {
            return None;
        }
        let normal = if dist > f32::EPSILON {
            scale(delta, 1.0 / dist)
        } else {
            [0.0, 1.0, 0.0]
        };
        return Some((normal, pen));
    }
    // Point inside the box: push out through the nearest face.
    let mut axis = 0;
    let mut best = f32::INFINITY;
    for i in 0..3 {
        let d = half[i] - local[i].abs();
        if d < best {
            best = d;
            axis = i;
        }
    }
    let mut normal = [0.0; 3];
    normal[axis] = if local[axis] >= 0.0 { 1.0 } else { -1.0 };
    Some((normal, r + best))
}

fn box_box(ca: V, ha: V, cb: V, hb: V) -> Option<(V, f32)> {
    let delta = sub(cb, ca);
    let mut axis = 0;
    let mut pen = f32::INFINITY;
    for i in 0..3 {
        let overlap = ha[i] + hb[i] - delta[i].abs();
        if overlap <= 0.0 {
            return None;
        }
        if overlap < pen {
            pen = overlap;
            axis = i;
        }
    }
    let mut normal = [0.0; 3];
    normal[axis] = if delta[axis] >= 0.0 { 1.0 } else { -1.0 };
    Some((normal, pen))
}

/// Contact between two colliders at positions `pa`/`pb`.
/// Normal points from A to B; penetration is positive on overlap.
pub fn contact(
    a: &Collider,
    pa: V,
    b: &Collider,
    pb: V,
) -> Option<(V, f32)> {
    let (core_a, ra) = core(a, pa);
    let (core_b, rb) = core(b, pb);
    match (&core_a, &core_b) {
        (Core::Box { center, half }, Core::Box { center: cb, half: hb }) => {
            box_box(*center, *half, *cb, *hb)
        }
        (Core::Box { center, half }, Core::Point(p)) => {
            // point_box normal is box->point, i.e. A->B here.
            point_box(*p, rb, *center, *half)
        }
        (Core::Point(p), Core::Box { center, half }) => {
            point_box(*p, ra, *center, *half)
                .map(|(n, pen)| (scale(n, -1.0), pen))
        }
        (Core::Box { center, half }, Core::Segment(s1, s2)) => {
            // Approximate with the segment point nearest the box
            // centre; exact for a capsule resting on a flat top.
            let p = closest_on_segment(*center, *s1, *s2);
            point_box(p, rb, *center, *half)
        }
        (Core::Segment(s1, s2), Core::Box { center, half }) => {
            let p = closest_on_segment(*center, *s1, *s2);
            point_box(p, ra, *center, *half)
                .map(|(n, pen)| (scale(n, -1.0), pen))
        }
        _ => {
            let (qa, qb) = match (&core_a, &core_b) {
                (Core::Point(p), Core::Point(q)) => (*p, *q),
                (Core::Point(p), Core::Segment(s1, s2)) => {
                    (*p, closest_on_segment(*p, *s1, *s2))
                }
                (Core::Segment(s1, s2), Core::Point(q)) => {
                    (closest_on_segment(*q, *s1, *s2), *q)
                }
                (Core::Segment(a1, a2), Core::Segment(b1, b2)) => {
                    segment_segment(*a1, *a2, *b1, *b2)
                }
                _ => unreachable!("box cores handled above"),
            };
            let delta = sub(qb, qa);
            let dist = length(delta);
            let pen = ra + rb - dist;
            if pen <= 0.0 {
                return None;
            }
            let normal = if dist > f32::EPSILON {
                scale(delta, 1.0 / dist)
            } else {
                [0.0, 1.0, 0.0]
            };
            Some((normal, pen))
        }
    }
}

/// Distance from `origin` straight down to the top of a collider,
/// if the vertical line hits it within `max_distance`.
pub fn raycast_down(
    collider: &Collider,
    pos: V,
    origin: V,
    max_distance: f32,
) -> Option<f32> {
    let dx = origin[0] - pos[0];
    let dz = origin[2] - pos[2];
    let top = match *collider {
        Collider::Sphere { radius } => {
            let d2 = dx * dx + dz * dz;
            if d2 > radius * radius {
                return None;
            }
            pos[1] + (radius * radius - d2).sqrt()
        }
        Collider::Cuboid { half_extents } => {
            if dx.abs() > half_extents.0 || dz.abs() > half_extents.2 {
                return None;
            }
            pos[1] + half_extents.1
        }
        Collider::Capsule { half_height, radius } => {
            let d2 = dx * dx + dz * dz;
            if d2 > radius * radius {
                return None;
            }
            pos[1] + half_height + (radius * radius - d2).sqrt()
        }
    };
    let dist = origin[1] - top;
    if (0.0..=max_distance).contains(&dist) {
        Some(dist)
    } else {
        None
    }
}
