//! Body storage for the impulse backends: one struct per body,
//! stable `BodyId`s, sleep state, integration and raycast.

use super::contact::raycast_down_shape;
use super::{add, dot, scale, V};
use crate::{BodyDesc, BodyId, Shape, Vec3};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    Sphere { radius: f32 },
    Box { half_extents: V },
    Capsule { half_height: f32, radius: f32 },
}

impl ShapeKind {
    pub fn from_shape(shape: Shape) -> ShapeKind {
        match shape {
            Shape::Ball { radius } => ShapeKind::Sphere { radius: radius.max(0.001) },
            Shape::Box { half_extents } => ShapeKind::Box {
                half_extents: [
                    half_extents.0.abs().max(0.001),
                    half_extents.1.abs().max(0.001),
                    half_extents.2.abs().max(0.001),
                ],
            },
            Shape::Capsule { half_height, radius } => ShapeKind::Capsule {
                half_height: half_height.abs(),
                radius: radius.max(0.001),
            },
        }
    }

    pub fn volume(&self) -> f32 {
        use std::f32::consts::PI;
        match *self {
            ShapeKind::Sphere { radius } => 4.0 / 3.0 * PI * radius.powi(3),
            ShapeKind::Box { half_extents } => {
                8.0 * half_extents[0] * half_extents[1] * half_extents[2]
            }
            ShapeKind::Capsule { half_height, radius } => {
                PI * radius * radius * 2.0 * half_height
                    + 4.0 / 3.0 * PI * radius.powi(3)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Body {
    pub shape: ShapeKind,
    pub position: V,
    pub velocity: V,
    /// 0 for static bodies.
    pub inverse_mass: f32,
    pub friction: f32,
    pub restitution: f32,
    pub alive: bool,
    pub sleeping: bool,
    pub sleep_timer: f32,
}

impl Body {
    pub fn is_dynamic(&self) -> bool {
        self.alive && self.inverse_mass > 0.0
    }

    /// Inverse mass as the solver sees it: a sleeping body acts
    /// static until woken (by an impulse or a hard impact).
    pub fn effective_inverse_mass(&self) -> f32 {
        if self.sleeping {
            0.0
        } else {
            self.inverse_mass
        }
    }

    pub fn speed_sq(&self) -> f32 {
        dot(self.velocity, self.velocity)
    }
}

pub struct Bodies {
    pub bodies: Vec<Body>,
    slots: HashMap<u64, usize>,
    next_id: u64,
}

impl Default for Bodies {
    fn default() -> Self {
        Self::new()
    }
}

impl Bodies {
    pub fn new() -> Bodies {
        Bodies { bodies: Vec::new(), slots: HashMap::new(), next_id: 1 }
    }

    pub fn add(&mut self, desc: BodyDesc) -> BodyId {
        let shape = ShapeKind::from_shape(desc.shape);
        let inverse_mass = if desc.dynamic {
            let mass = (desc.density.max(0.001) * shape.volume()).max(1e-6);
            1.0 / mass
        } else {
            0.0
        };
        self.bodies.push(Body {
            shape,
            position: [desc.position.0, desc.position.1, desc.position.2],
            velocity: [0.0; 3],
            inverse_mass,
            friction: desc.friction.max(0.0),
            restitution: desc.restitution.clamp(0.0, 1.0),
            alive: true,
            sleeping: false,
            sleep_timer: 0.0,
        });
        let id = BodyId(self.next_id);
        self.next_id += 1;
        self.slots.insert(id.0, self.bodies.len() - 1);
        id
    }

    pub fn remove(&mut self, id: BodyId) -> bool {
        match self.slots.remove(&id.0) {
            Some(slot) => {
                self.bodies[slot].alive = false;
                // A removed support can drop sleepers; wake all
                // (simple and safe at this scale).
                self.wake_all();
                true
            }
            None => false,
        }
    }

    pub fn count(&self) -> usize {
        self.slots.len()
    }

    pub fn slot(&self, id: BodyId) -> Option<usize> {
        self.slots.get(&id.0).copied()
    }

    pub fn position(&self, id: BodyId) -> Option<Vec3> {
        self.slot(id).map(|s| {
            let p = self.bodies[s].position;
            Vec3(p[0], p[1], p[2])
        })
    }

    pub fn velocity(&self, id: BodyId) -> Option<Vec3> {
        self.slot(id).map(|s| {
            let v = self.bodies[s].velocity;
            Vec3(v[0], v[1], v[2])
        })
    }

    pub fn is_sleeping(&self, id: BodyId) -> bool {
        self.slot(id).map_or(false, |s| self.bodies[s].sleeping)
    }

    pub fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        match self.slot(id) {
            Some(slot) => {
                let body = &mut self.bodies[slot];
                if body.inverse_mass > 0.0 {
                    body.sleeping = false;
                    body.sleep_timer = 0.0;
                    body.velocity = add(
                        body.velocity,
                        scale([impulse.0, impulse.1, impulse.2], body.inverse_mass),
                    );
                }
                true
            }
            None => false,
        }
    }

    pub fn wake_all(&mut self) {
        for body in &mut self.bodies {
            body.sleeping = false;
            body.sleep_timer = 0.0;
        }
    }

    /// Semi-implicit Euler: gravity, optional linear damping,
    /// then position. Sleeping and static bodies are skipped.
    pub fn integrate(&mut self, gravity: V, h: f32, linear_damping: f32) {
        let damp = (1.0 - linear_damping * h).clamp(0.0, 1.0);
        for body in &mut self.bodies {
            if !body.is_dynamic() || body.sleeping {
                continue;
            }
            body.velocity = scale(add(body.velocity, scale(gravity, h)), damp);
            body.position = add(body.position, scale(body.velocity, h));
        }
    }

    /// Apply impulse `j` along the pair: A gets -j, B gets +j,
    /// weighted by effective inverse mass.
    pub fn apply_pair_impulse(&mut self, a: usize, b: usize, impulse: V) {
        let wa = self.bodies[a].effective_inverse_mass();
        let wb = self.bodies[b].effective_inverse_mass();
        if wa > 0.0 {
            self.bodies[a].velocity =
                add(self.bodies[a].velocity, scale(impulse, -wa));
        }
        if wb > 0.0 {
            self.bodies[b].velocity =
                add(self.bodies[b].velocity, scale(impulse, wb));
        }
    }

    pub fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        let origin = [origin.0, origin.1, origin.2];
        let mut best: Option<f32> = None;
        for body in &self.bodies {
            if !body.alive {
                continue;
            }
            if let Some(d) =
                raycast_down_shape(&body.shape, body.position, origin, max_distance)
            {
                best = Some(best.map_or(d, |b: f32| b.min(d)));
            }
        }
        best
    }

    /// Sleep update: a dynamic body in contact and slower than
    /// `speed_threshold` for `time_needed` seconds sleeps (zero
    /// velocity, skipped by integration, acts static). With
    /// `island` set, a body only sleeps when every dynamic body it
    /// touches is also slow or already sleeping (a cheap island
    /// approximation). Returns how many bodies fell asleep.
    pub fn update_sleep(
        &mut self,
        contacts: &[(usize, usize)],
        dt: f32,
        speed_threshold: f32,
        time_needed: f32,
        island: bool,
    ) -> usize {
        let n = self.bodies.len();
        let mut in_contact = vec![false; n];
        let mut partner_awake_fast = vec![false; n];
        for &(a, b) in contacts {
            in_contact[a] = true;
            in_contact[b] = true;
            for (i, j) in [(a, b), (b, a)] {
                let partner = &self.bodies[j];
                if partner.is_dynamic()
                    && !partner.sleeping
                    && partner.speed_sq() > speed_threshold * speed_threshold
                {
                    partner_awake_fast[i] = true;
                }
            }
        }
        let mut slept = 0;
        for i in 0..n {
            let body = &mut self.bodies[i];
            if !body.is_dynamic() || body.sleeping {
                continue;
            }
            let slow = body.speed_sq() < speed_threshold * speed_threshold;
            if in_contact[i] && slow && (!island || !partner_awake_fast[i]) {
                body.sleep_timer += dt;
                if body.sleep_timer >= time_needed {
                    body.sleeping = true;
                    body.velocity = [0.0; 3];
                    slept += 1;
                }
            } else {
                body.sleep_timer = 0.0;
            }
        }
        slept
    }
}
