//! tork_physics — modular physics backends, chosen per game type.
//!
//! Backends (default: **Jolt**, choose per game type as needed):
//! - **Jolt** (MIT, DEFAULT): Godot's built-in 3D physics; selected
//!   via project setting `physics/3d/physics_engine="Jolt Physics"`.
//! - **Rapier** (Rust, Apache-2.0): implemented here, deterministic
//!   option, best for simulation-heavy / ECS-driven games.
//! - **Avian** (Rust, MIT OR Apache-2.0): Bevy ECS-native physics;
//!   design reference for ECS-physics integration, backend queued
//!   (needs Bevy ECS or an adapter over tork_ecs).
//! - **Bullet** (zlib, Extras excluded): C++ backend for soft-body /
//!   robotics-style games; FFI build queued (C++ toolchain in CI).
//! - **ReactPhysics3D** (C++): lightweight rigid-body backend, queued;
//!   licence to verify from source before any code use.
//! - **Newton Dynamics** (C++): vehicle/joint-heavy backend, queued;
//!   licence to verify from source before any code use.
//! - **NVIDIA PhysX** (C++/GPU): large-scale destruction/cloth/fluid
//!   backend, queued. Licence BSD-3 historically; SDK 5.11+ source
//!   Apache-2.0 per component licences — pin a version and record
//!   its licence before use.
//!
//! The trait is the contract every backend implements, so game code
//! does not change when the backend does.

mod rapier_backend;
pub use rapier_backend::RapierWorld;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Jolt,
    Rapier,
    Avian,
    Bullet,
    ReactPhysics3D,
    Newton,
    PhysX,
}

impl Default for Backend {
    /// Default physics is Jolt (user rule 2026-12-26); other backends
    /// are chosen per game type when needed.
    fn default() -> Self { Backend::Jolt }
}

impl Backend {
    /// Recommendation by game type (documented in README).
    pub fn recommended(game: GameType) -> Backend {
        match game {
            GameType::SimulationHeavy | GameType::Deterministic => Backend::Rapier,
            GameType::EcsDriven => Backend::Avian,
            GameType::SceneTreeAction | GameType::Vehicle => Backend::Jolt,
            GameType::SoftBody | GameType::Robotics => Backend::Bullet,
        }
    }
    pub fn licence(&self) -> &'static str {
        match self {
            Backend::Jolt => "MIT",
            Backend::Rapier => "Apache-2.0",
            Backend::Avian => "MIT OR Apache-2.0",
            Backend::Bullet => "zlib (Extras/ThirdPartyLibs excluded)",
            Backend::ReactPhysics3D => "to verify from source before use",
            Backend::Newton => "to verify from source before use",
            Backend::PhysX => "BSD-3 (SDK 5.11+ source Apache-2.0; pin version)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameType {
    SimulationHeavy,
    Deterministic,
    EcsDriven,
    SceneTreeAction,
    Vehicle,
    SoftBody,
    Robotics,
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
