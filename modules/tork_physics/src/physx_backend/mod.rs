//! PhysX-style backend (feature `physx`, opt-in; default physics stays
//! Jolt).
//!
//! **Honest naming:** this is *not* upstream PhysX and links
//! no upstream code. It is TorkEngine's own impulse-solver
//! implementation following PhysX's solver concepts: temporal Gauss-Seidel (TGS) — many
//! small substeps with one solver iteration each — plus
//! speculative contacts (a small contact margin resolved before
//! penetration) and sleep counters.
//! Upstream NVIDIA PhysX `physx/` source is Apache-2.0 at the pinned tag ovphysx-0.8.1 / SDK 5.13.0 (verified 2026-12-26; prebuilt binaries under NVIDIA Omniverse terms, source build only); the real engine is the separate `physx-upstream` feature. None is linked or copied here.
//!
//! Shared limits (see `impulse_core`): translation only — no
//! rotation/angular dynamics (boxes axis-aligned, capsules
//! upright); no joints, no CCD, O(n^2) pair checks. Rigid
//! spheres/boxes/capsules, gravity, ground + pair collision
//! impulses, friction, restitution and sleep are implemented.

mod solver;

use crate::impulse_core::Bodies;
use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Vec3};

pub struct PhysXStyleWorld {
    gravity: Vec3,
    bodies: Bodies,
}

impl PhysXStyleWorld {
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity,
            bodies: Bodies::new(),
        }
    }

    pub fn earth() -> Self {
        Self::new(Vec3(0.0, -9.81, 0.0))
    }

    pub fn gravity(&self) -> Vec3 {
        self.gravity
    }

    pub fn set_gravity(&mut self, gravity: Vec3) {
        self.gravity = gravity;
    }

    /// Whether a body is asleep (deactivated). Sleeping bodies
    /// wake on impulse or a hard impact.
    pub fn is_sleeping(&self, id: BodyId) -> bool {
        self.bodies.is_sleeping(id)
    }
}

impl PhysicsWorld for PhysXStyleWorld {
    fn backend(&self) -> Backend {
        Backend::PhysX
    }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        self.bodies.add(desc)
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        self.bodies.remove(id)
    }

    fn step(&mut self, dt: f32) {
        solver::step(&mut self.bodies, [self.gravity.0, self.gravity.1, self.gravity.2], dt);
    }

    fn position(&self, id: BodyId) -> Option<Vec3> {
        self.bodies.position(id)
    }

    fn velocity(&self, id: BodyId) -> Option<Vec3> {
        self.bodies.velocity(id)
    }

    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        self.bodies.apply_impulse(id, impulse)
    }

    fn body_count(&self) -> usize {
        self.bodies.count()
    }

    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        self.bodies.raycast_down(origin, max_distance)
    }
}
