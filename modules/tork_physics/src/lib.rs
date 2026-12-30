//! tork_physics — modular physics backends, chosen per game type.
//!
//! Backends (default: **Jolt**, choose per game type as needed):
//! - **Jolt** (MIT, DEFAULT): Godot's built-in 3D physics; selected
//!   via project setting `physics/3d/physics_engine="Jolt Physics"`.
//! - **Rapier** (Rust, Apache-2.0): implemented here, deterministic
//!   option, best for simulation-heavy / ECS-driven games.
//! - **Avian-style XPBD** (feature `avian`, opt-in): TorkEngine's
//!   own ECS-style XPBD rigid-body solver following Avian's API
//!   concepts (components + substep XPBD). **Not** the upstream
//!   `avian3d` crate: upstream Avian (MIT OR Apache-2.0) requires
//!   the Bevy ECS, a second ECS beside Godot/`tork_ecs`, so it is
//!   not pulled in. See `avian_backend` module docs for limits
//!   (translation only, no joints/CCD/broadphase).
//! - **Bullet-style** (feature `bullet`, opt-in): TorkEngine's own
//!   sequential-impulse solver with split-impulse positional
//!   correction and deactivation, following Bullet's solver
//!   concepts. **Not** upstream Bullet; no code copied.
//! - **ReactPhysics3D-style** (feature `reactphysics3d`, opt-in):
//!   own sequential-impulse solver with warm starting and
//!   Baumgarte bias, following ReactPhysics3D's concepts. Not
//!   upstream.
//! - **Newton-style** (feature `newton`, opt-in): own
//!   high-iteration substepped impulse solver with island-aware
//!   sleep, following Newton Dynamics' concepts. Not upstream.
//! - **PhysX-style** (feature `physx`, opt-in): own temporal
//!   Gauss-Seidel (TGS) substep solver with speculative contacts,
//!   following NVIDIA PhysX's concepts. Not upstream.
//! - **Real upstream engines** (features `avian-upstream`,
//!   `bullet-upstream`, `reactphysics3d-upstream`,
//!   `newton-upstream`, `physx-upstream`, `mujoco-upstream`,
//!   all opt-in, never default): the actual Avian crate /
//!   Bullet / ReactPhysics3D / Newton Dynamics / NVIDIA PhysX /
//!   MuJoCo (articulated contact dynamics, Apache-2.0) at
//!   pinned versions, licences
//!   verified from each official repo (see [`upstream`] and
//!   `docs/upstream-backends.md`). When both a style and an
//!   upstream feature for one engine are on, [`create_world`]
//!   constructs the upstream world.
//!
//! The four style backends share an impulse core (body storage,
//! contact generation, impulse primitives, sleep) and differ in
//! solver orchestration; shared limits: translation only, no
//! joints/CCD/broadphase. See each backend module's docs.
//!
//! The trait is the contract every backend implements, so game code
//! does not change when the backend does.
//!
//! Each backend is behind a Cargo feature (`jolt` and `rapier` by
//! default; `avian`, `bullet`, `reactphysics3d`, `newton`,
//! `physx` implemented opt-in, own implementations) with runtime
//! selection through [`create_world`]:
//! selecting a backend whose feature is off is a typed
//! [`BackendError::FeatureDisabled`], never a silent fallback. See
//! the `backend` module for the full table.

pub mod backend;
pub use backend::{create_world, Backend, BackendError, GameType};

#[cfg(feature = "rapier")]
mod rapier_backend;
#[cfg(feature = "rapier")]
pub use rapier_backend::RapierWorld;

#[cfg(feature = "avian")]
pub mod avian_backend;
#[cfg(feature = "avian")]
pub use avian_backend::AvianStyleWorld;

// Shared core for the four impulse style backends below.
#[cfg(any(
    feature = "bullet",
    feature = "reactphysics3d",
    feature = "newton",
    feature = "physx"
))]
mod impulse_core;

#[cfg(feature = "bullet")]
pub mod bullet_backend;
#[cfg(feature = "bullet")]
pub use bullet_backend::BulletStyleWorld;

#[cfg(feature = "reactphysics3d")]
pub mod reactphysics3d_backend;
#[cfg(feature = "reactphysics3d")]
pub use reactphysics3d_backend::ReactPhysics3DStyleWorld;

#[cfg(feature = "newton")]
pub mod newton_backend;
#[cfg(feature = "newton")]
pub use newton_backend::NewtonStyleWorld;

#[cfg(feature = "physx")]
pub mod physx_backend;
#[cfg(feature = "physx")]
pub use physx_backend::PhysXStyleWorld;

#[cfg(any(
    feature = "avian-upstream",
    feature = "bullet-upstream",
    feature = "reactphysics3d-upstream",
    feature = "newton-upstream",
    feature = "physx-upstream",
    feature = "mujoco-upstream"
))]
pub mod upstream;
#[cfg(feature = "avian-upstream")]
pub use upstream::avian::AvianUpstreamWorld;
#[cfg(feature = "bullet-upstream")]
pub use upstream::bullet::BulletUpstreamWorld;
#[cfg(feature = "newton-upstream")]
pub use upstream::newton::NewtonUpstreamWorld;
#[cfg(feature = "physx-upstream")]
pub use upstream::physx::PhysXUpstreamWorld;
#[cfg(feature = "reactphysics3d-upstream")]
pub use upstream::reactphysics3d::ReactPhysics3DUpstreamWorld;
#[cfg(feature = "mujoco-upstream")]
pub use upstream::mujoco::MuJoCoUpstreamWorld;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3(pub f32, pub f32, pub f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId(pub u64);

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Ball { radius: f32 },
    Box { half_extents: Vec3 },
    Capsule { half_height: f32, radius: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct BodyDesc {
    pub shape: Shape,
    pub position: Vec3,
    pub dynamic: bool,
    pub density: f32,
    pub friction: f32,
    pub restitution: f32,
}

impl BodyDesc {
    pub fn dynamic(shape: Shape, position: Vec3) -> Self {
        Self { shape, position, dynamic: true, density: 1.0, friction: 0.5, restitution: 0.0 }
    }
    pub fn fixed(shape: Shape, position: Vec3) -> Self {
        Self { shape, position, dynamic: false, density: 1.0, friction: 0.5, restitution: 0.0 }
    }
}

/// Contract implemented by every physics backend.
pub trait PhysicsWorld {
    fn backend(&self) -> Backend;
    fn add_body(&mut self, desc: BodyDesc) -> BodyId;
    fn remove_body(&mut self, id: BodyId) -> bool;
    fn step(&mut self, dt: f32);
    fn position(&self, id: BodyId) -> Option<Vec3>;
    fn velocity(&self, id: BodyId) -> Option<Vec3>;
    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool;
    fn body_count(&self) -> usize;
    /// Raycast straight down from origin; returns hit distance.
    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32>;
}
