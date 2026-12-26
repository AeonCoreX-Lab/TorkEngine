//! ECS-style components, following the API concepts of Avian
//! (the Bevy physics engine): a body is an entity carrying
//! [`RigidBody`], [`Collider`], [`Position`], [`LinearVelocity`],
//! [`Friction`] and [`Restitution`] components, and the world
//! carries a [`Gravity`] resource. The solver runs over separate
//! component stores (one `Vec` per component type), like an ECS
//! archetype column layout, instead of one struct per body.
//!
//! This is **not** the upstream `avian3d` crate and does not use
//! Bevy: see the module docs in `mod.rs` for why, and for the
//! honest limits of this backend.

use crate::{BodyDesc, Shape, Vec3};

/// World gravity resource (Avian: `Gravity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gravity(pub Vec3);

impl Default for Gravity {
    fn default() -> Self {
        Gravity(Vec3(0.0, -9.81, 0.0))
    }
}

/// Body kind component (Avian: `RigidBody::Dynamic` / `Static`).
/// Kinematic bodies are not implemented yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RigidBody {
    Dynamic,
    Static,
}

/// Position component (Avian: `Position`). Translation only:
/// this backend has no rotation/angular dynamics yet, so boxes
/// stay axis-aligned and capsules stay upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position(pub Vec3);

/// Linear velocity component (Avian: `LinearVelocity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearVelocity(pub Vec3);

/// Friction coefficient component (Avian: `Friction`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friction(pub f32);

/// Restitution (bounciness) component (Avian: `Restitution`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Restitution(pub f32);

/// Collider component (Avian: `Collider::sphere` / `cuboid` /
/// `capsule`). Constructors mirror Avian's argument conventions:
/// `cuboid` takes full side lengths, `capsule` takes radius and
/// the length of the cylindrical section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Collider {
    Sphere { radius: f32 },
    Cuboid { half_extents: Vec3 },
    Capsule { half_height: f32, radius: f32 },
}

impl Collider {
    pub fn sphere(radius: f32) -> Self {
        Collider::Sphere { radius }
    }

    /// Full side lengths, as in Avian.
    pub fn cuboid(x: f32, y: f32, z: f32) -> Self {
        Collider::Cuboid { half_extents: Vec3(x / 2.0, y / 2.0, z / 2.0) }
    }

    /// Radius and cylindrical-section length, as in Avian.
    pub fn capsule(radius: f32, length: f32) -> Self {
        Collider::Capsule { half_height: length / 2.0, radius }
    }

    pub fn from_shape(shape: Shape) -> Self {
        match shape {
            Shape::Ball { radius } => Collider::Sphere { radius },
            Shape::Box { half_extents } => Collider::Cuboid { half_extents },
            Shape::Capsule { half_height, radius } => {
                Collider::Capsule { half_height, radius }
            }
        }
    }

    /// Approximate volume, for mass from density.
    pub fn volume(&self) -> f32 {
        use std::f32::consts::PI;
        match *self {
            Collider::Sphere { radius } => 4.0 / 3.0 * PI * radius.powi(3),
            Collider::Cuboid { half_extents } => {
                8.0 * half_extents.0 * half_extents.1 * half_extents.2
            }
            Collider::Capsule { half_height, radius } => {
                PI * radius * radius * 2.0 * half_height
                    + 4.0 / 3.0 * PI * radius.powi(3)
            }
        }
    }

    /// Half height of the whole shape (for rest-height checks).
    pub fn half_height(&self) -> f32 {
        match *self {
            Collider::Sphere { radius } => radius,
            Collider::Cuboid { half_extents } => half_extents.1,
            Collider::Capsule { half_height, radius } => half_height + radius,
        }
    }
}

/// One entity's spawn bundle, built from the shared
/// [`BodyDesc`] contract.
pub struct BodyBundle {
    pub rigid_body: RigidBody,
    pub collider: Collider,
    pub position: Position,
    pub linear_velocity: LinearVelocity,
    pub friction: Friction,
    pub restitution: Restitution,
    /// Inverse mass; 0 for static bodies.
    pub inverse_mass: f32,
}

impl BodyBundle {
    pub fn from_desc(desc: BodyDesc) -> Self {
        let collider = Collider::from_shape(desc.shape);
        let inverse_mass = if desc.dynamic {
            let mass = (desc.density.max(0.001) * collider.volume()).max(1e-6);
            1.0 / mass
        } else {
            0.0
        };
        Self {
            rigid_body: if desc.dynamic {
                RigidBody::Dynamic
            } else {
                RigidBody::Static
            },
            collider,
            position: Position(desc.position),
            linear_velocity: LinearVelocity(Vec3(0.0, 0.0, 0.0)),
            friction: Friction(desc.friction.max(0.0)),
            restitution: Restitution(desc.restitution.clamp(0.0, 1.0)),
            inverse_mass,
        }
    }
}
