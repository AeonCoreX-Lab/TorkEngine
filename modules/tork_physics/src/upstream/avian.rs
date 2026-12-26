//! Real upstream Avian (`avian3d =0.8.0`, MIT OR Apache-2.0)
//! behind the `avian-upstream` feature. Opt-in only; default
//! physics stays Jolt.
//!
//! Avian is ECS-driven on Bevy, so this world owns a headless
//! Bevy `App` (MinimalPlugins + TransformPlugin +
//! PhysicsPlugins, no render/window) and maps the
//! [`PhysicsWorld`] trait onto entities. That Bevy dependency
//! weight is exactly why the own-code `avian` style backend
//! also exists; choose this one when a game wants the real
//! Avian solver (joints, CCD, sleeping islands, spatial query)
//! and accepts the second ECS.

use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Shape, Vec3};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::time::TimeUpdateStrategy;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

pub struct AvianUpstreamWorld {
    // RefCell because the trait's read methods take &self while
    // Bevy spatial queries need &mut World; the world is
    // single-threaded (App is not Sync), so this cannot race.
    app: RefCell<App>,
    entities: HashMap<u64, (Entity, f32)>,
    next_id: u64,
}

impl AvianUpstreamWorld {
    pub fn new(gravity: Vec3) -> Self {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::asset::AssetPlugin::default(),
        ))
        .insert_resource(Gravity(bevy::math::Vec3::new(
            gravity.0, gravity.1, gravity.2,
        )))
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(1.0 / 60.0),
        ));
        app.finish();
        // One update so plugin startup systems and the physics
        // schedule are initialised before bodies are spawned.
        app.update();
        Self { app: RefCell::new(app), entities: HashMap::new(), next_id: 1 }
    }

    pub fn earth() -> Self {
        Self::new(Vec3(0.0, -9.81, 0.0))
    }

    fn entity(&self, id: BodyId) -> Option<Entity> {
        self.entities.get(&id.0).map(|(entity, _)| *entity)
    }
}

impl PhysicsWorld for AvianUpstreamWorld {
    fn backend(&self) -> Backend {
        Backend::Avian
    }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        let collider = match desc.shape {
            Shape::Ball { radius } => Collider::sphere(radius),
            Shape::Box { half_extents } => Collider::cuboid(
                2.0 * half_extents.0,
                2.0 * half_extents.1,
                2.0 * half_extents.2,
            ),
            // Avian capsule length is the cylinder part.
            Shape::Capsule { half_height, radius } => {
                Collider::capsule(radius, 2.0 * half_height)
            }
        };
        let entity = self
            .app
            .borrow_mut()
            .world_mut()
            .spawn((
                if desc.dynamic {
                    RigidBody::Dynamic
                } else {
                    RigidBody::Static
                },
                collider,
                Position(bevy::math::Vec3::new(
                    desc.position.0,
                    desc.position.1,
                    desc.position.2,
                )),
                Transform::from_xyz(
                    desc.position.0,
                    desc.position.1,
                    desc.position.2,
                ),
                ColliderDensity(desc.density),
                Friction::new(desc.friction),
                Restitution::new(desc.restitution),
            ))
            .id();
        // Mass from density x volume, matching the FFI bridges;
        // Avian computes its own Mass component from
        // ColliderDensity, this copy is for impulse conversion
        // before the first physics step has run.
        let volume = match desc.shape {
            Shape::Ball { radius } => {
                4.0 / 3.0 * std::f32::consts::PI * radius.powi(3)
            }
            Shape::Box { half_extents } => {
                8.0 * half_extents.0 * half_extents.1 * half_extents.2
            }
            Shape::Capsule { half_height, radius } => {
                std::f32::consts::PI * radius * radius * 2.0 * half_height
                    + 4.0 / 3.0 * std::f32::consts::PI * radius.powi(3)
            }
        };
        let mass = if desc.dynamic { desc.density * volume } else { 0.0 };
        let id = BodyId(self.next_id);
        self.next_id += 1;
        self.entities.insert(id.0, (entity, mass));
        id
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        match self.entities.remove(&id.0) {
            Some((entity, _)) => {
                self.app.borrow_mut().world_mut().despawn(entity);
                true
            }
            None => false,
        }
    }

    fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        // Avian steps on Bevy's fixed timestep; drive it with a
        // manual duration in fixed substeps so a large frame dt
        // stays stable and deterministic.
        let fixed = 1.0 / 240.0;
        let mut remaining = dt;
        while remaining > 0.0 {
            let h = remaining.min(fixed);
            let mut app = self.app.borrow_mut();
            app.insert_resource(TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f32(h),
            ));
            app.update();
            remaining -= h;
        }
    }

    fn position(&self, id: BodyId) -> Option<Vec3> {
        let entity = self.entity(id)?;
        let app = self.app.borrow();
        let pos = app.world().get::<Position>(entity)?;
        Some(Vec3(pos.0.x, pos.0.y, pos.0.z))
    }

    fn velocity(&self, id: BodyId) -> Option<Vec3> {
        let entity = self.entity(id)?;
        let app = self.app.borrow();
        match app.world().get::<LinearVelocity>(entity) {
            Some(v) => Some(Vec3(v.0.x, v.0.y, v.0.z)),
            // Static bodies may not carry the component yet.
            None => Some(Vec3(0.0, 0.0, 0.0)),
        }
    }

    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let mass = self.entities.get(&id.0).map(|(_, m)| *m).unwrap_or(0.0);
        let mut app = self.app.borrow_mut();
        let world = app.world_mut();
        if mass > 0.0 {
            if let Some(mut velocity) =
                world.get_mut::<LinearVelocity>(entity)
            {
                velocity.0 +=
                    bevy::math::Vec3::new(impulse.0, impulse.1, impulse.2)
                        / mass;
            }
            // Wake a sleeping body so the impulse takes effect.
            world.entity_mut(entity).remove::<Sleeping>();
        }
        true
    }

    fn body_count(&self) -> usize {
        self.entities.len()
    }

    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        // SpatialQuery is a Bevy system parameter; run it as a
        // one-shot system against the app world.
        let mut app = self.app.borrow_mut();
        let result = app.world_mut().run_system_once(
            move |spatial_query: SpatialQuery| {
                spatial_query
                    .cast_ray(
                        bevy::math::Vec3::new(origin.0, origin.1, origin.2),
                        Dir3::NEG_Y,
                        max_distance,
                        true,
                        &SpatialQueryFilter::default(),
                    )
                    .map(|hit| hit.distance)
            },
        );
        result.ok().flatten()
    }
}
