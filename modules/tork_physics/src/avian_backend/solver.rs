//! XPBD solver: small substeps, position-level contact
//! projection weighted by inverse mass, then a velocity pass for
//! friction and restitution. This mirrors Avian's solver shape
//! (XPBD with substeps) at a much smaller scale: translation
//! only, O(n^2) pair checks, no joints, no CCD.

use super::collision::{add, contact, dot, scale, sub, to_v, V};
use super::components::{
    Collider, Friction, Gravity, LinearVelocity, Position, Restitution,
    RigidBody,
};

/// Component stores: one column per component type, indexed by
/// entity slot. Dead slots (`alive == false`) are skipped.
pub struct Stores {
    pub alive: Vec<bool>,
    pub rigid_body: Vec<RigidBody>,
    pub collider: Vec<Collider>,
    pub position: Vec<Position>,
    pub linear_velocity: Vec<LinearVelocity>,
    pub friction: Vec<Friction>,
    pub restitution: Vec<Restitution>,
    pub inverse_mass: Vec<f32>,
}

impl Stores {
    pub fn new() -> Self {
        Self {
            alive: Vec::new(),
            rigid_body: Vec::new(),
            collider: Vec::new(),
            position: Vec::new(),
            linear_velocity: Vec::new(),
            friction: Vec::new(),
            restitution: Vec::new(),
            inverse_mass: Vec::new(),
        }
    }

    fn is_dynamic(&self, i: usize) -> bool {
        self.alive[i] && self.rigid_body[i] == RigidBody::Dynamic
    }
}

struct Contact {
    a: usize,
    b: usize,
    normal: V, // from a to b
    /// Relative normal velocity before projection (for restitution).
    pre_normal_velocity: f32,
}

/// Advance the world by `dt`, split into `substeps` XPBD substeps.
pub fn step(stores: &mut Stores, gravity: Gravity, dt: f32, substeps: u32) {
    if dt <= 0.0 || !dt.is_finite() {
        return;
    }
    let substeps = substeps.max(1);
    let h = dt / substeps as f32;
    let g = to_v(gravity.0);
    let n = stores.alive.len();
    let mut prev: Vec<V> = vec![[0.0; 3]; n];

    for _ in 0..substeps {
        // Integrate forces, predict positions.
        for i in 0..n {
            if !stores.is_dynamic(i) {
                continue;
            }
            let v = add(to_v(stores.linear_velocity[i].0), scale(g, h));
            stores.linear_velocity[i].0 = super::collision::to_vec3(v);
            prev[i] = to_v(stores.position[i].0);
            let p = add(prev[i], scale(v, h));
            stores.position[i].0 = super::collision::to_vec3(p);
        }

        // Solve contact constraints (Gauss-Seidel position
        // projection). A few iterations per substep keep stacks
        // from sinking; XPBD substeps do most of the work.
        let mut contacts: Vec<Contact> = Vec::new();
        for _ in 0..4 {
            contacts.clear();
            for a in 0..n {
                if !stores.alive[a] {
                    continue;
                }
                for b in (a + 1)..n {
                    if !stores.alive[b] {
                        continue;
                    }
                    let wa = stores.inverse_mass[a];
                    let wb = stores.inverse_mass[b];
                    if wa + wb <= 0.0 {
                        continue; // two static bodies never move
                    }
                    let pa = to_v(stores.position[a].0);
                    let pb = to_v(stores.position[b].0);
                    let Some((normal, pen)) = contact(
                        &stores.collider[a],
                        pa,
                        &stores.collider[b],
                        pb,
                    ) else {
                        continue;
                    };
                    let rel_v = sub(
                        to_v(stores.linear_velocity[b].0),
                        to_v(stores.linear_velocity[a].0),
                    );
                    contacts.push(Contact {
                        a,
                        b,
                        normal,
                        pre_normal_velocity: dot(rel_v, normal),
                    });
                    let total = wa + wb;
                    let pa = sub(pa, scale(normal, pen * wa / total));
                    let pb = add(pb, scale(normal, pen * wb / total));
                    stores.position[a].0 = super::collision::to_vec3(pa);
                    stores.position[b].0 = super::collision::to_vec3(pb);
                }
            }
        }

        // Velocity update from positions (the XPBD step that makes
        // resting contact stable: projected-out motion does not
        // come back as velocity).
        for i in 0..n {
            if !stores.is_dynamic(i) {
                continue;
            }
            let v = scale(sub(to_v(stores.position[i].0), prev[i]), 1.0 / h);
            stores.linear_velocity[i].0 = super::collision::to_vec3(v);
        }

        // Velocity pass: restitution + friction per contact.
        for c in &contacts {
            let wa = stores.inverse_mass[c.a];
            let wb = stores.inverse_mass[c.b];
            let total = wa + wb;
            if total <= 0.0 {
                continue;
            }
            let va = to_v(stores.linear_velocity[c.a].0);
            let vb = to_v(stores.linear_velocity[c.b].0);
            let rel = sub(vb, va);
            let vn = dot(rel, c.normal);

            // Restitution only for real impacts, so resting bodies
            // do not jitter.
            let e = stores.restitution[c.a]
                .0
                .max(stores.restitution[c.b].0);
            let mut dvn = 0.0;
            if c.pre_normal_velocity < -0.5 && e > 0.0 {
                dvn = -e * c.pre_normal_velocity - vn;
            } else if vn < 0.0 {
                dvn = -vn; // never keep approaching after projection
            }
            if dvn != 0.0 {
                let impulse = scale(c.normal, dvn / total);
                stores.linear_velocity[c.a].0 =
                    super::collision::to_vec3(sub(va, scale(impulse, wa)));
                stores.linear_velocity[c.b].0 =
                    super::collision::to_vec3(add(vb, scale(impulse, wb)));
            }

            // Friction: damp relative tangential velocity by the
            // combined coefficient each substep.
            let mu = (stores.friction[c.a].0 * stores.friction[c.b].0)
                .sqrt()
                .clamp(0.0, 1.0);
            if mu > 0.0 {
                let va = to_v(stores.linear_velocity[c.a].0);
                let vb = to_v(stores.linear_velocity[c.b].0);
                let rel = sub(vb, va);
                let tangent = sub(rel, scale(c.normal, dot(rel, c.normal)));
                let impulse = scale(tangent, -mu / total);
                stores.linear_velocity[c.a].0 =
                    super::collision::to_vec3(sub(va, scale(impulse, wa)));
                stores.linear_velocity[c.b].0 =
                    super::collision::to_vec3(add(vb, scale(impulse, wb)));
            }
        }

        // Sleep: a dynamic body in contact and nearly still stops
        // accumulating gravity jitter.
        for c in &contacts {
            for i in [c.a, c.b] {
                if stores.is_dynamic(i) {
                    let v = to_v(stores.linear_velocity[i].0);
                    if dot(v, v) < 0.0025 {
                        stores.linear_velocity[i].0 = crate::Vec3(0.0, 0.0, 0.0);
                    }
                }
            }
        }
    }
}
