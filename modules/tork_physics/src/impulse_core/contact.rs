//! Contact generation and impulse primitives for the impulse
//! backends. Every shape is a core plus a radius (sphere = point
//! core, capsule = vertical segment core, box = box core with
//! radius 0); a contact is `(normal, penetration)` with the normal
//! pointing from body A to body B. No rotation, so boxes are
//! axis-aligned and capsule segments stay vertical.

use super::bodies::{Bodies, ShapeKind};
use super::{add, dot, length, scale, sub, V};

enum Core {
    Point(V),
    Segment(V, V),
    Box { center: V, half: V },
}

fn core(shape: &ShapeKind, pos: V) -> (Core, f32) {
    match *shape {
        ShapeKind::Sphere { radius } => (Core::Point(pos), radius),
        ShapeKind::Capsule { half_height, radius } => (
            Core::Segment(
                [pos[0], pos[1] - half_height, pos[2]],
                [pos[0], pos[1] + half_height, pos[2]],
            ),
            radius,
        ),
        ShapeKind::Box { half_extents } => {
            (Core::Box { center: pos, half: half_extents }, 0.0)
        }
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

fn segment_segment(a1: V, a2: V, b1: V, b2: V) -> (V, V) {
    let mut pa = closest_on_segment(b1, a1, a2);
    let mut pb = closest_on_segment(pa, b1, b2);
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

/// Contact between two shapes; penetration may be negative down
/// to `-margin` (speculative contact). Normal points A -> B.
pub fn contact_shapes(
    a: &ShapeKind,
    pa: V,
    b: &ShapeKind,
    pb: V,
    margin: f32,
) -> Option<(V, f32)> {
    let (core_a, ra) = core(a, pa);
    let (core_b, rb) = core(b, pb);
    let found = match (&core_a, &core_b) {
        (Core::Box { center, half }, Core::Box { center: cb, half: hb }) => {
            box_box(*center, *half, *cb, *hb)
        }
        (Core::Box { center, half }, Core::Point(p)) => {
            point_box(*p, rb + margin, *center, *half)
                .map(|(n, pen)| (n, pen - margin))
        }
        (Core::Point(p), Core::Box { center, half }) => {
            point_box(*p, ra + margin, *center, *half)
                .map(|(n, pen)| (scale(n, -1.0), pen - margin))
        }
        (Core::Box { center, half }, Core::Segment(s1, s2)) => {
            let p = closest_on_segment(*center, *s1, *s2);
            point_box(p, rb + margin, *center, *half)
                .map(|(n, pen)| (n, pen - margin))
        }
        (Core::Segment(s1, s2), Core::Box { center, half }) => {
            let p = closest_on_segment(*center, *s1, *s2);
            point_box(p, ra + margin, *center, *half)
                .map(|(n, pen)| (scale(n, -1.0), pen - margin))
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
            if pen <= -margin {
                return None;
            }
            let normal = if dist > f32::EPSILON {
                scale(delta, 1.0 / dist)
            } else {
                [0.0, 1.0, 0.0]
            };
            Some((normal, pen))
        }
    };
    found.filter(|(_, pen)| *pen > -margin)
}

/// One contact being solved, with accumulated impulses for
/// clamping (and warm starting, where the backend keeps them).
#[derive(Clone, Debug)]
pub struct Contact {
    pub a: usize,
    pub b: usize,
    /// Normal from A to B.
    pub normal: V,
    pub penetration: f32,
    /// Relative normal velocity when the contact was collected
    /// (negative = approaching); drives restitution.
    pub pre_normal_velocity: f32,
    pub accumulated_normal: f32,
    pub accumulated_tangent: V,
}

/// Collect all pair contacts (O(n^2)). A sleeping body hit hard
/// enough wakes before the contact is recorded.
pub fn collect_contacts(bodies: &mut Bodies, margin: f32) -> Vec<Contact> {
    let n = bodies.bodies.len();
    let mut contacts = Vec::new();
    for a in 0..n {
        if !bodies.bodies[a].alive {
            continue;
        }
        for b in (a + 1)..n {
            if !bodies.bodies[b].alive {
                continue;
            }
            if bodies.bodies[a].inverse_mass + bodies.bodies[b].inverse_mass <= 0.0 {
                continue;
            }
            let (shape_a, pos_a) = (bodies.bodies[a].shape, bodies.bodies[a].position);
            let (shape_b, pos_b) = (bodies.bodies[b].shape, bodies.bodies[b].position);
            let Some((normal, penetration)) =
                contact_shapes(&shape_a, pos_a, &shape_b, pos_b, margin)
            else {
                continue;
            };
            let rel = sub(bodies.bodies[b].velocity, bodies.bodies[a].velocity);
            let pre_normal_velocity = dot(rel, normal);
            // Wake a sleeper on a real impact.
            if pre_normal_velocity < -0.75 {
                for i in [a, b] {
                    if bodies.bodies[i].sleeping {
                        bodies.bodies[i].sleeping = false;
                        bodies.bodies[i].sleep_timer = 0.0;
                    }
                }
            }
            if bodies.bodies[a].effective_inverse_mass()
                + bodies.bodies[b].effective_inverse_mass()
                <= 0.0
                && penetration <= 0.001
            {
                // Both static/sleeping and not meaningfully
                // penetrating: nothing to solve. A penetrating
                // sleeper is kept so positional correction can
                // push it out instead of freezing it sunk.
                continue;
            }
            contacts.push(Contact {
                a,
                b,
                normal,
                penetration,
                pre_normal_velocity,
                accumulated_normal: 0.0,
                accumulated_tangent: [0.0; 3],
            });
        }
    }
    contacts
}

/// One sequential-impulse velocity iteration for a contact:
/// normal impulse toward the restitution/bias target (accumulated
/// impulse clamped non-negative, so contacts never pull), then
/// Coulomb friction clamped by `mu * accumulated_normal`.
///
/// `bias_velocity` is a separation-velocity target from
/// penetration (Baumgarte-style backends); pass 0 when positional
/// correction handles penetration instead.
pub fn solve_contact_velocity(bodies: &mut Bodies, contact: &mut Contact, bias_velocity: f32) {
    let wa = bodies.bodies[contact.a].effective_inverse_mass();
    let wb = bodies.bodies[contact.b].effective_inverse_mass();
    let total = wa + wb;
    if total <= 0.0 {
        return;
    }
    let restitution = bodies.bodies[contact.a]
        .restitution
        .max(bodies.bodies[contact.b].restitution);
    // Restitution only for real impacts, so resting bodies do not
    // jitter; bias only pushes apart, never into the contact.
    let mut target_vn = bias_velocity.max(0.0);
    if contact.pre_normal_velocity < -1.0 && restitution > 0.0 {
        target_vn = target_vn.max(-restitution * contact.pre_normal_velocity);
    }

    let rel = sub(
        bodies.bodies[contact.b].velocity,
        bodies.bodies[contact.a].velocity,
    );
    let vn = dot(rel, contact.normal);
    let lambda = (target_vn - vn) / total;
    let new_accumulated = (contact.accumulated_normal + lambda).max(0.0);
    let applied = new_accumulated - contact.accumulated_normal;
    contact.accumulated_normal = new_accumulated;
    if applied != 0.0 {
        bodies.apply_pair_impulse(contact.a, contact.b, scale(contact.normal, applied));
    }

    // Friction: cancel relative tangential velocity, clamped by
    // the Coulomb cone mu * Jn (accumulated, like the normal).
    let mu = (bodies.bodies[contact.a].friction
        * bodies.bodies[contact.b].friction)
        .sqrt();
    if mu <= 0.0 || contact.accumulated_normal <= 0.0 {
        return;
    }
    let rel = sub(
        bodies.bodies[contact.b].velocity,
        bodies.bodies[contact.a].velocity,
    );
    let tangent = sub(rel, scale(contact.normal, dot(rel, contact.normal)));
    let desired = scale(tangent, -1.0 / total);
    let mut new_tangent = add(contact.accumulated_tangent, desired);
    let max_friction = mu * contact.accumulated_normal;
    let tangent_len = length(new_tangent);
    if tangent_len > max_friction {
        new_tangent = scale(new_tangent, max_friction / tangent_len);
    }
    let applied_tangent = sub(new_tangent, contact.accumulated_tangent);
    contact.accumulated_tangent = new_tangent;
    if length(applied_tangent) > 0.0 {
        bodies.apply_pair_impulse(contact.a, contact.b, applied_tangent);
    }
}

/// Split-impulse style positional correction: move the pair apart
/// by `percent` of the penetration beyond `slop`, weighted by
/// inverse mass. Positions only — no velocity is invented.
pub fn positional_correction(
    bodies: &mut Bodies,
    contact: &Contact,
    percent: f32,
    slop: f32,
) {
    // Real inverse mass, not effective: a sleeping body must
    // still be pushable out of penetration, or it can freeze
    // sunk into the ground under a stack.
    let wa = bodies.bodies[contact.a].inverse_mass;
    let wb = bodies.bodies[contact.b].inverse_mass;
    let total = wa + wb;
    if total <= 0.0 {
        return;
    }
    let depth = (contact.penetration - slop).max(0.0);
    if depth <= 0.0 {
        return;
    }
    let correction = scale(contact.normal, depth * percent / total);
    bodies.bodies[contact.a].position =
        sub(bodies.bodies[contact.a].position, scale(correction, wa));
    bodies.bodies[contact.b].position =
        add(bodies.bodies[contact.b].position, scale(correction, wb));
}

/// Distance from `origin` straight down to the top of a shape.
pub fn raycast_down_shape(
    shape: &ShapeKind,
    pos: V,
    origin: V,
    max_distance: f32,
) -> Option<f32> {
    let dx = origin[0] - pos[0];
    let dz = origin[2] - pos[2];
    let top = match *shape {
        ShapeKind::Sphere { radius } => {
            let d2 = dx * dx + dz * dz;
            if d2 > radius * radius {
                return None;
            }
            pos[1] + (radius * radius - d2).sqrt()
        }
        ShapeKind::Box { half_extents } => {
            if dx.abs() > half_extents[0] || dz.abs() > half_extents[2] {
                return None;
            }
            pos[1] + half_extents[1]
        }
        ShapeKind::Capsule { half_height, radius } => {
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
