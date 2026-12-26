//! ORCA half-plane construction and the 2D linear program that picks
//! a new velocity.
//!
//! Concept (van den Berg et al., "Reciprocal n-Body Collision
//! Avoidance", 2011 — the algorithm behind RVO2): for each neighbour,
//! the set of relative velocities that would cause a collision within
//! a time horizon tau forms a truncated velocity obstacle. The
//! smallest change `u` that moves the current relative velocity out of
//! that obstacle is split between the two agents (each takes half),
//! giving one linear constraint — a half-plane — on this agent's new
//! velocity. The new velocity is the point closest to the preferred
//! velocity that satisfies every half-plane and the max-speed disk.
//!
//! This is an independent implementation of that published concept;
//! no RVO2 code was copied (see README licence note).

use crate::vec2::Vec2;

/// One linear velocity constraint: `(v - point) . normal >= 0`.
#[derive(Clone, Copy, Debug)]
pub struct HalfPlane {
    pub point: Vec2,
    pub normal: Vec2, // unit length
}

impl HalfPlane {
    pub fn violation(&self, v: Vec2) -> f32 {
        // Positive when v is on the forbidden side, by that distance.
        -((v - self.point).dot(self.normal))
    }
}

/// Build the ORCA half-plane for one neighbour (or obstacle).
///
/// * `rel_pos` = other.pos - self.pos
/// * `rel_vel` = self.vel - other.vel
/// * `combined_radius` = self.radius + other.radius
/// * `responsibility` = 0.5 for a reciprocal agent, 1.0 for a static
///   obstacle (we do all the avoiding).
/// * `time_horizon` = how far ahead collisions are prevented (tau).
/// * `dt` = step length, used only when already overlapping: then the
///   constraint demands separation within one step.
pub fn orca_half_plane(
    self_vel: Vec2,
    rel_pos: Vec2,
    rel_vel: Vec2,
    combined_radius: f32,
    responsibility: f32,
    time_horizon: f32,
    dt: f32,
) -> Option<HalfPlane> {
    let dist_sq = rel_pos.length_sq();
    let r = combined_radius;
    let (u, normal) = if dist_sq > r * r {
        // Not colliding: truncated velocity obstacle.
        let w = rel_vel - rel_pos * (1.0 / time_horizon);
        let w_len_sq = w.length_sq();
        let dot = w.dot(rel_pos);
        if dot < 0.0 && dot * dot > r * r * w_len_sq {
            // Closest point is on the cutoff circle (the "cap" of the
            // truncated obstacle): head-on-ish approach.
            let w_len = w_len_sq.sqrt();
            if w_len < 1e-9 {
                return None;
            }
            let unit_w = w * (1.0 / w_len);
            let u = unit_w * (r / time_horizon - w_len);
            (u, unit_w)
        } else {
            // Closest point is on one of the cone legs (tangents from
            // the origin to the cutoff disk). Pick the leg on the side
            // the relative velocity is heading; exact head-on
            // (cross == 0) deterministically takes the right-hand leg
            // so both agents veer to their own right and pass.
            let leg = (dist_sq - r * r).sqrt();
            let direction = if rel_pos.cross(w) > 0.0 {
                Vec2::new(
                    (rel_pos.x * leg - rel_pos.y * r) / dist_sq,
                    (rel_pos.x * r + rel_pos.y * leg) / dist_sq,
                )
            } else {
                Vec2::new(
                    (rel_pos.x * leg + rel_pos.y * r) / dist_sq,
                    (-rel_pos.x * r + rel_pos.y * leg) / dist_sq,
                )
            };
            // Project relative velocity onto the leg line; u is the
            // perpendicular correction to reach the boundary.
            let proj = direction * rel_vel.dot(direction);
            let u = proj - rel_vel;
            // The half-plane normal must point *away from the cone
            // interior*, which is not always the direction of u: when
            // the relative velocity is already outside the cone (the
            // common case — no collision course), u points into the
            // cone, and using it as the normal would force the agent
            // toward a collision instead of forbidding one.
            let n = direction.perp();
            let n = if n.dot(rel_pos) < 0.0 { n } else { -n };
            (u, n)
        }
    } else {
        // Already overlapping: demand separation within one step.
        // (This is a recovery constraint, not a guarantee — see README.)
        let inv_dt = 1.0 / dt.max(1e-6);
        let w = rel_vel - rel_pos * inv_dt;
        let w_len = w.length();
        if w_len < 1e-9 {
            // Dead-centre overlap with matching velocity: push apart
            // along the centre line (or +x if centres coincide).
            let n = if dist_sq > 1e-12 {
                rel_pos.normalized()
            } else {
                Vec2::new(1.0, 0.0)
            };
            (n * (r * inv_dt), n)
        } else {
            let unit_w = w * (1.0 / w_len);
            (unit_w * (r * inv_dt - w_len), unit_w)
        }
    };
    Some(HalfPlane {
        point: self_vel + u * responsibility,
        normal,
    })
}

/// Solve: velocity closest to `preferred`, inside the max-speed disk,
/// satisfying every half-plane. Incremental 2D LP: walk constraints,
/// and whenever the current answer violates one, re-solve along that
/// constraint's boundary line against all previous constraints.
pub fn solve_velocity(preferred: Vec2, max_speed: f32, planes: &[HalfPlane]) -> Vec2 {
    let mut v = preferred.clamp_length(max_speed);
    for i in 0..planes.len() {
        if planes[i].violation(v) > 1e-6 {
            match solve_on_line(&planes[i], &planes[..i], preferred, max_speed) {
                Some(new_v) => v = new_v,
                None => return fallback(preferred, max_speed, planes),
            }
        }
    }
    v
}

/// Closest point to `preferred` on `line`'s boundary that also
/// satisfies `previous` planes and the speed disk. Parametrised as
/// v = point + t * direction, so every constraint becomes a t-range.
fn solve_on_line(
    line: &HalfPlane,
    previous: &[HalfPlane],
    preferred: Vec2,
    max_speed: f32,
) -> Option<Vec2> {
    let dir = line.normal.perp();
    // Speed disk: |point + t*dir|^2 <= max_speed^2 (dir is unit).
    let b = line.point.dot(dir);
    let c = line.point.length_sq() - max_speed * max_speed;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let (mut t_min, mut t_max) = (-b - root, -b + root);
    for p in previous {
        // (point + t*dir - p.point) . p.normal >= 0
        let denom = dir.dot(p.normal);
        let numer = (p.point - line.point).dot(p.normal);
        if denom.abs() < 1e-9 {
            if numer > 0.0 {
                return None; // parallel and unsatisfiable
            }
        } else if denom > 0.0 {
            t_min = t_min.max(numer / denom);
        } else {
            t_max = t_max.min(numer / denom);
        }
        if t_min > t_max {
            return None;
        }
    }
    let t_pref = (preferred - line.point).dot(dir);
    let t = t_pref.clamp(t_min, t_max);
    Some(line.point + dir * t)
}

/// Infeasible constraint set (crush density): pick the candidate that
/// minimises total violation, breaking ties toward the preferred
/// velocity. Deterministic candidate set — no randomness, no
/// iteration-count dependence.
fn fallback(preferred: Vec2, max_speed: f32, planes: &[HalfPlane]) -> Vec2 {
    let mut candidates: Vec<Vec2> = vec![Vec2::ZERO, preferred.clamp_length(max_speed)];
    for p in planes {
        // Projection of preferred onto this boundary, clamped to disk.
        let proj = preferred - p.normal * (preferred - p.point).dot(p.normal);
        candidates.push(proj.clamp_length(max_speed));
        candidates.push(p.point.clamp_length(max_speed));
    }
    for i in 0..planes.len() {
        for j in (i + 1)..planes.len() {
            if let Some(v) = intersect(&planes[i], &planes[j]) {
                candidates.push(v.clamp_length(max_speed));
            }
        }
    }
    // Disk boundary samples, in case the least-bad velocity is fast.
    for k in 0..16 {
        let a = k as f32 * std::f32::consts::TAU / 16.0;
        candidates.push(Vec2::new(a.cos(), a.sin()) * max_speed);
    }
    let mut best = Vec2::ZERO;
    let mut best_cost = f32::INFINITY;
    for v in candidates {
        let violation: f32 = planes.iter().map(|p| p.violation(v).max(0.0)).sum();
        let cost = violation * 1000.0 + (v - preferred).length();
        if cost < best_cost {
            best_cost = cost;
            best = v;
        }
    }
    best
}

fn intersect(a: &HalfPlane, b: &HalfPlane) -> Option<Vec2> {
    // Solve (v-a.point).a.normal = 0 and (v-b.point).b.normal = 0.
    let det = a.normal.cross(b.normal);
    if det.abs() < 1e-9 {
        return None;
    }
    let rhs_a = a.point.dot(a.normal);
    let rhs_b = b.point.dot(b.normal);
    Some(Vec2::new(
        (rhs_a * b.normal.y - rhs_b * a.normal.y) / det,
        (rhs_b * a.normal.x - rhs_a * b.normal.x) / det,
    ))
}
