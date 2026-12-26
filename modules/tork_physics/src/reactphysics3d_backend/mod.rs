//! ReactPhysics3D-style backend (feature `reactphysics3d`, opt-in; default physics stays
//! Jolt).
//!
//! **Honest naming:** this is *not* upstream ReactPhysics3D and links
//! no upstream code. It is TorkEngine's own impulse-solver
//! implementation following ReactPhysics3D's solver concepts: sequential impulses with
//! warm starting (accumulated impulses carried across steps) and
//! a Baumgarte-style penetration bias velocity.
//! Upstream ReactPhysics3D is zlib-licensed (tag v0.10.2, verified 2026-12-26); the real engine is the separate `reactphysics3d-upstream` feature — none is linked or copied here.
//!
//! Shared limits (see `impulse_core`): translation only — no
//! rotation/angular dynamics (boxes axis-aligned, capsules
//! upright); no joints, no CCD, O(n^2) pair checks. Rigid
//! spheres/boxes/capsules, gravity, ground + pair collision
//! impulses, friction, restitution and sleep are implemented.

mod solver;

use crate::impulse_core::Bodies;
use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Vec3};

pub struct ReactPhysics3DStyleWorld {
    gravity: Vec3,
    bodies: Bodies,
    warm_start: solver::WarmStartCache,
}

impl ReactPhysics3DStyleWorld {
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity,
            bodies: Bodies::new(),
            warm_start: std::collections::HashMap::new(),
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

impl PhysicsWorld for ReactPhysics3DStyleWorld {
    fn backend(&self) -> Backend {
        Backend::ReactPhysics3D
    }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        self.bodies.add(desc)
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        self.bodies.remove(id)
    }

    fn step(&mut self, dt: f32) {
        solver::step(&mut self.bodies, &mut self.warm_start, [self.gravity.0, self.gravity.1, self.gravity.2], dt);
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
