//! Avian-style backend (feature `avian`, opt-in; default physics
//! stays Jolt).
//!
//! **Honest naming:** this is *not* the upstream
//! [`avian3d`](https://crates.io/crates/avian3d) crate and it does
//! not use Bevy. Upstream Avian (MIT OR Apache-2.0, checked
//! 2026-12-26: avian3d 0.8 targets Bevy 0.20) is built on the
//! Bevy ECS — `bevy_app`/`bevy_ecs`/`bevy_math`/`bevy_transform`
//! are mandatory dependencies, version-locked to Bevy releases.
//! TorkEngine already has Godot's scene tree plus its own
//! `tork_ecs`; pulling in a second ECS just for physics was
//! judged too heavy, so this backend is TorkEngine's own
//! ECS-style XPBD rigid-body solver that follows Avian's API
//! concepts: entities with `RigidBody` / `Collider` / `Position`
//! / `LinearVelocity` / `Friction` / `Restitution` components, a
//! `Gravity` resource, and an XPBD solver with substeps.
//!
//! Limits (not claimed otherwise): translation only — no
//! rotation or angular dynamics, so cuboids stay axis-aligned and
//! capsules upright; no joints, no CCD, no sleeping islands;
//! O(n^2) pair checks (no broadphase). For full rigid-body
//! fidelity use Rapier (implemented here) or Jolt (Godot
//! built-in, the default).

pub mod components;
mod collision;
mod solver;

pub use components::{
    Collider, Friction, Gravity, LinearVelocity, Position, Restitution,
    RigidBody,
};

use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Vec3};
use components::BodyBundle;
use solver::Stores;
use std::collections::HashMap;

/// ECS-style XPBD world behind the `avian` feature. See module
/// docs for what this is and is not.
pub struct AvianStyleWorld {
    gravity: Gravity,
    stores: Stores,
    slots: HashMap<u64, usize>,
    next_id: u64,
    substeps: u32,
}

impl AvianStyleWorld {
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity: Gravity(gravity),
            stores: Stores::new(),
            slots: HashMap::new(),
            next_id: 1,
            // Avian's default solver substep count is in this
            // range; more substeps = stiffer stacks, more cost.
            substeps: 8,
        }
    }

    pub fn earth() -> Self {
        Self::new(Vec3(0.0, -9.81, 0.0))
    }

    pub fn gravity(&self) -> Gravity {
        self.gravity
    }

    pub fn set_gravity(&mut self, gravity: Gravity) {
        self.gravity = gravity;
    }

    pub fn substeps(&self) -> u32 {
        self.substeps
    }

    pub fn set_substeps(&mut self, substeps: u32) {
        self.substeps = substeps.max(1);
    }
}

impl PhysicsWorld for AvianStyleWorld {
    fn backend(&self) -> Backend {
        Backend::Avian
    }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        let bundle = BodyBundle::from_desc(desc);
        let slot = self.stores.alive.len();
        self.stores.alive.push(true);
        self.stores.rigid_body.push(bundle.rigid_body);
        self.stores.collider.push(bundle.collider);
        self.stores.position.push(bundle.position);
        self.stores.linear_velocity.push(bundle.linear_velocity);
        self.stores.friction.push(bundle.friction);
        self.stores.restitution.push(bundle.restitution);
        self.stores.inverse_mass.push(bundle.inverse_mass);
        let id = BodyId(self.next_id);
        self.next_id += 1;
        self.slots.insert(id.0, slot);
        id
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        match self.slots.remove(&id.0) {
            Some(slot) => {
                self.stores.alive[slot] = false;
                true
            }
            None => false,
        }
    }

    fn step(&mut self, dt: f32) {
        solver::step(&mut self.stores, self.gravity, dt, self.substeps);
    }

    fn position(&self, id: BodyId) -> Option<Vec3> {
        self.slots.get(&id.0).map(|&s| self.stores.position[s].0)
    }

    fn velocity(&self, id: BodyId) -> Option<Vec3> {
        self.slots
            .get(&id.0)
            .map(|&s| self.stores.linear_velocity[s].0)
    }

    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        match self.slots.get(&id.0) {
            Some(&slot) => {
                let w = self.stores.inverse_mass[slot];
                if w > 0.0 {
                    let v = self.stores.linear_velocity[slot].0;
                    self.stores.linear_velocity[slot].0 = Vec3(
                        v.0 + impulse.0 * w,
                        v.1 + impulse.1 * w,
                        v.2 + impulse.2 * w,
                    );
                }
                true
            }
            None => false,
        }
    }

    fn body_count(&self) -> usize {
        self.slots.len()
    }

    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for slot in 0..self.stores.alive.len() {
            if !self.stores.alive[slot] {
                continue;
            }
            if let Some(d) = collision::raycast_down(
                &self.stores.collider[slot],
                collision::to_v(self.stores.position[slot].0),
                collision::to_v(origin),
                max_distance,
            ) {
                best = Some(best.map_or(d, |b: f32| b.min(d)));
            }
        }
        best
    }
}
