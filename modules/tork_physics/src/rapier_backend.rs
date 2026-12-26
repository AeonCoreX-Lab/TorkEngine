//! Rapier backend (Apache-2.0, dimforge) — real rigid-body physics.

use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Shape, Vec3};
use rapier3d::prelude::*;
use std::collections::HashMap;

pub struct RapierWorld {
    gravity: Vector<f32>,
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad: DefaultBroadPhase,
    narrow: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd: CCDSolver,
    params: IntegrationParameters,
    handles: HashMap<u64, RigidBodyHandle>,
    next_id: u64,
}

impl RapierWorld {
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity: vector![gravity.0, gravity.1, gravity.2],
            pipeline: PhysicsPipeline::new(),
            islands: IslandManager::new(),
            broad: DefaultBroadPhase::new(),
            narrow: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            params: IntegrationParameters::default(),
            handles: HashMap::new(),
            next_id: 1,
        }
    }
    pub fn earth() -> Self {
        Self::new(Vec3(0.0, -9.81, 0.0))
    }
}

impl PhysicsWorld for RapierWorld {
    fn backend(&self) -> Backend { Backend::Rapier }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        let builder = if desc.dynamic {
            RigidBodyBuilder::dynamic()
        } else {
            RigidBodyBuilder::fixed()
        };
        let body = builder
            .translation(vector![desc.position.0, desc.position.1, desc.position.2])
            .build();
        let handle = self.bodies.insert(body);
        let shape = match desc.shape {
            Shape::Ball { radius } => SharedShape::ball(radius),
            Shape::Box { half_extents } => {
                SharedShape::cuboid(half_extents.0, half_extents.1, half_extents.2)
            }
            Shape::Capsule { half_height, radius } => {
                SharedShape::capsule_y(half_height, radius)
            }
        };
        let collider = ColliderBuilder::new(shape)
            .density(desc.density)
            .friction(desc.friction)
            .restitution(desc.restitution)
            .build();
        self.colliders.insert_with_parent(collider, handle, &mut self.bodies);
        let id = BodyId(self.next_id);
        self.next_id += 1;
        self.handles.insert(id.0, handle);
        id
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        match self.handles.remove(&id.0) {
            Some(handle) => {
                self.bodies.remove(
                    handle, &mut self.islands, &mut self.colliders,
                    &mut self.impulse_joints, &mut self.multibody_joints, true,
                );
                true
            }
            None => false,
        }
    }

    fn step(&mut self, dt: f32) {
        self.params.dt = dt;
        self.pipeline.step(
            &self.gravity, &self.params, &mut self.islands, &mut self.broad,
            &mut self.narrow, &mut self.bodies, &mut self.colliders,
            &mut self.impulse_joints, &mut self.multibody_joints,
            &mut self.ccd, None, &(), &(),
        );
    }

    fn position(&self, id: BodyId) -> Option<Vec3> {
        let handle = self.handles.get(&id.0)?;
        let t = self.bodies[*handle].translation();
        Some(Vec3(t.x, t.y, t.z))
    }
    fn velocity(&self, id: BodyId) -> Option<Vec3> {
        let handle = self.handles.get(&id.0)?;
        let v = self.bodies[*handle].linvel();
        Some(Vec3(v.x, v.y, v.z))
    }
    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        match self.handles.get(&id.0) {
            Some(&handle) => {
                self.bodies[handle]
                    .apply_impulse(vector![impulse.0, impulse.1, impulse.2], true);
                true
            }
            None => false,
        }
    }
    fn body_count(&self) -> usize { self.handles.len() }

    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        let query = QueryPipeline::new();
        // Build a fresh query pipeline view over current colliders.
        let mut pipeline = query;
        pipeline.update(&self.colliders);
        let ray = Ray::new(
            point![origin.0, origin.1, origin.2],
            vector![0.0, -1.0, 0.0],
        );
        pipeline
            .cast_ray(&self.bodies, &self.colliders, &ray, max_distance, true, QueryFilter::default())
            .map(|(_, toi)| toi)
    }
}
