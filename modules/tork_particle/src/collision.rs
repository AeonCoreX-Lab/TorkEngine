//! Analytic particle colliders: half-space planes and spheres
//! (outside bounce or inside containment), with restitution,
//! Coulomb friction, stick and kill responses.
//!
//! Resolution is continuous for the step segment, not just the
//! end position: a fast particle whose segment crosses a plane
//! or passes through a sphere is stopped at the contact point
//! and reflected, so it cannot tunnel through in one large
//! `dt`. The remaining fraction of the step after contact is
//! not re-integrated (the particle rests at the contact point
//! for the rest of that step) — the standard cheap trade-off
//! for VFX particles; smaller `dt` shrinks the error.
//!
//! Friction is Coulomb-style: tangential speed is reduced by
//! at most `mu * (1 + restitution) * |normal speed|`, so a
//! head-on impact grips more than a grazing one. A bounce
//! slower than `rest_speed` has its normal component zeroed,
//! which stops resting particles jittering under gravity.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    /// Solid half-space below the plane: signed distance
    /// `normal . p - offset` must stay >= particle radius.
    /// `normal` is unit length (constructors normalise).
    Plane { normal: [f32; 3], offset: f32 },
    /// Solid sphere to bounce off (`inside: false`), or a
    /// spherical container to stay within (`inside: true`).
    Sphere {
        center: [f32; 3],
        radius: f32,
        inside: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CollisionResponse {
    Bounce {
        /// Normal velocity kept, mirrored: 0 = inelastic,
        /// 1 = perfectly elastic. Clamped to [0, 1].
        restitution: f32,
        /// Coulomb friction coefficient mu (>= 0).
        friction: f32,
        /// Post-bounce normal speeds below this are zeroed
        /// (resting contact instead of jitter).
        rest_speed: f32,
    },
    /// Velocity zeroed on contact (particle stays where it hit).
    Stick,
    /// Particle is removed on contact.
    Kill,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub shape: ColliderShape,
    pub response: CollisionResponse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionOutcome {
    None,
    Hit,
    Killed,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

impl Collider {
    /// Horizontal ground plane at height `y`, bouncing.
    pub fn ground(y: f32, restitution: f32, friction: f32) -> Self {
        Self {
            shape: ColliderShape::Plane {
                normal: [0.0, 1.0, 0.0],
                offset: y,
            },
            response: CollisionResponse::Bounce {
                restitution,
                friction,
                rest_speed: 0.5,
            },
        }
    }

    /// Plane through `point` with the given normal (normalised;
    /// a near-zero normal falls back to +Y).
    pub fn plane(normal: [f32; 3], point: [f32; 3], response: CollisionResponse) -> Self {
        let len = length(normal);
        let normal = if len > 1e-9 {
            [normal[0] / len, normal[1] / len, normal[2] / len]
        } else {
            [0.0, 1.0, 0.0]
        };
        Self {
            shape: ColliderShape::Plane {
                normal,
                offset: dot(normal, point),
            },
            response,
        }
    }

    /// Solid sphere particles bounce off / stick to / die on.
    pub fn sphere(center: [f32; 3], radius: f32, response: CollisionResponse) -> Self {
        Self {
            shape: ColliderShape::Sphere {
                center,
                radius: radius.max(0.0),
                inside: false,
            },
            response,
        }
    }

    /// Spherical container particles are kept inside.
    pub fn sphere_container(
        center: [f32; 3],
        radius: f32,
        response: CollisionResponse,
    ) -> Self {
        Self {
            shape: ColliderShape::Sphere {
                center,
                radius: radius.max(0.0),
                inside: true,
            },
            response,
        }
    }

    /// Resolve one particle that moved `prev -> *pos` this step.
    /// On contact `*pos` is moved to the contact surface and
    /// `*vel` is responded to; `radius` is the particle radius.
    pub fn resolve(
        &self,
        prev: [f32; 3],
        pos: &mut [f32; 3],
        vel: &mut [f32; 3],
        radius: f32,
    ) -> CollisionOutcome {
        let radius = radius.max(0.0);
        let (normal, hit) = match self.shape {
            ColliderShape::Plane { normal, offset } => {
                let dist = dot(normal, *pos) - offset;
                if dist >= radius {
                    return CollisionOutcome::None;
                }
                let prev_dist = dot(normal, prev) - offset;
                if prev_dist > dist {
                    // Stop at the contact point along the segment
                    // (also catches full tunnelling through).
                    let t = ((prev_dist - radius) / (prev_dist - dist)).clamp(0.0, 1.0);
                    for k in 0..3 {
                        pos[k] = prev[k] + (pos[k] - prev[k]) * t;
                    }
                }
                // Project exactly onto the contact surface
                // (covers spawning already penetrating).
                let push = radius - (dot(normal, *pos) - offset);
                for k in 0..3 {
                    pos[k] += normal[k] * push;
                }
                (normal, true)
            }
            ColliderShape::Sphere {
                center,
                radius: sphere_radius,
                inside: false,
            } => {
                let limit = sphere_radius + radius;
                let d = [
                    pos[0] - center[0],
                    pos[1] - center[1],
                    pos[2] - center[2],
                ];
                let dist = length(d);
                if dist >= limit {
                    // End position is outside; the segment may
                    // still have passed through the sphere.
                    match segment_sphere_hit(prev, *pos, center, limit) {
                        Some(t) => {
                            for k in 0..3 {
                                pos[k] = prev[k] + (pos[k] - prev[k]) * t;
                            }
                        }
                        None => return CollisionOutcome::None,
                    }
                }
                let d = [
                    pos[0] - center[0],
                    pos[1] - center[1],
                    pos[2] - center[2],
                ];
                let dist = length(d);
                let normal = if dist > 1e-9 {
                    [d[0] / dist, d[1] / dist, d[2] / dist]
                } else if length(*vel) > 1e-9 {
                    // Centre exactly at sphere centre: oppose motion.
                    let vl = length(*vel);
                    [-vel[0] / vl, -vel[1] / vl, -vel[2] / vl]
                } else {
                    [0.0, 1.0, 0.0]
                };
                for k in 0..3 {
                    pos[k] = center[k] + normal[k] * limit;
                }
                (normal, true)
            }
            ColliderShape::Sphere {
                center,
                radius: sphere_radius,
                inside: true,
            } => {
                let limit = (sphere_radius - radius).max(0.0);
                let d = [
                    pos[0] - center[0],
                    pos[1] - center[1],
                    pos[2] - center[2],
                ];
                let dist = length(d);
                if dist <= limit {
                    // Segment between two inside points of a
                    // convex sphere stays inside: no tunnelling.
                    return CollisionOutcome::None;
                }
                let outward = if dist > 1e-9 {
                    [d[0] / dist, d[1] / dist, d[2] / dist]
                } else {
                    [0.0, 1.0, 0.0]
                };
                for k in 0..3 {
                    pos[k] = center[k] + outward[k] * limit;
                }
                // Contact normal points back into the container.
                ([-outward[0], -outward[1], -outward[2]], true)
            }
        };
        if !hit {
            return CollisionOutcome::None;
        }
        match self.response {
            CollisionResponse::Kill => CollisionOutcome::Killed,
            CollisionResponse::Stick => {
                *vel = [0.0; 3];
                CollisionOutcome::Hit
            }
            CollisionResponse::Bounce {
                restitution,
                friction,
                rest_speed,
            } => {
                let e = restitution.clamp(0.0, 1.0);
                let vn = dot(*vel, normal);
                if vn < 0.0 {
                    for k in 0..3 {
                        vel[k] -= (1.0 + e) * vn * normal[k];
                    }
                    // Coulomb friction on the tangential part.
                    let vn_after = dot(*vel, normal);
                    let tangent = [
                        vel[0] - vn_after * normal[0],
                        vel[1] - vn_after * normal[1],
                        vel[2] - vn_after * normal[2],
                    ];
                    let tangent_speed = length(tangent);
                    if tangent_speed > 1e-9 {
                        let reduction =
                            tangent_speed.min(friction.max(0.0) * (1.0 + e) * (-vn));
                        let scale = reduction / tangent_speed;
                        for k in 0..3 {
                            vel[k] -= tangent[k] * scale;
                        }
                    }
                    // Resting contact: kill small normal bounce.
                    let vn_rest = dot(*vel, normal);
                    if vn_rest.abs() < rest_speed.max(0.0) {
                        for k in 0..3 {
                            vel[k] -= vn_rest * normal[k];
                        }
                    }
                }
                CollisionOutcome::Hit
            }
        }
    }
}

/// Earliest `t` in [0, 1] where segment `a -> b` touches the
/// sphere `(center, radius)`, if it enters from outside.
fn segment_sphere_hit(
    a: [f32; 3],
    b: [f32; 3],
    center: [f32; 3],
    radius: f32,
) -> Option<f32> {
    let f = [a[0] - center[0], a[1] - center[1], a[2] - center[2]];
    let delta = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let qa = dot(delta, delta);
    if qa < 1e-12 {
        return None;
    }
    let qb = 2.0 * dot(f, delta);
    let qc = dot(f, f) - radius * radius;
    if qc <= 0.0 {
        return None; // started inside; end-position path handles it
    }
    let discriminant = qb * qb - 4.0 * qa * qc;
    if discriminant < 0.0 {
        return None;
    }
    let t = (-qb - discriminant.sqrt()) / (2.0 * qa);
    if (0.0..=1.0).contains(&t) {
        Some(t)
    } else {
        None
    }
}
