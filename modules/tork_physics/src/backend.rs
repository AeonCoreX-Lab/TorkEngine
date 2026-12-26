//! Runtime backend selection over Cargo feature flags.
//!
//! Every physics backend sits behind its own Cargo feature so a game
//! ships only the engines it uses:
//!
//! | Feature | Backend | State |
//! |---|---|---|
//! | `jolt` (default) | Jolt | Godot built-in; marker feature, no code in this crate |
//! | `rapier` (default) | Rapier | implemented here (`RapierWorld`) |
//! | `bullet` | Bullet | queued (C++ FFI via tork_bridge) |
//! | `avian` | Avian-style XPBD | implemented here (`AvianStyleWorld`); own ECS-style solver following Avian's API concepts, **not** the upstream `avian3d` crate / Bevy (see `avian_backend` module docs) |
//! | `reactphysics3d` | ReactPhysics3D | queued (C++ FFI; licence to verify) |
//! | `newton` | Newton Dynamics | queued (C++ FFI; licence to verify) |
//! | `physx` | NVIDIA PhysX | queued (C++/GPU FFI; pin version + licence) |
//!
//! `rapier` is in the default set because it is the one backend this
//! crate implements today; dropping it (`--no-default-features
//! --features jolt`) removes the Rapier dependency entirely. The
//! default *runtime* backend stays **Jolt** regardless (user rule
//! 2026-12-26) — feature defaults decide what is compiled, not what
//! a game runs.
//!
//! Selecting a backend whose feature is off, or which is not
//! implemented yet, is a typed [`BackendError`], never a silent
//! fallback to a different engine: a game that asked for Bullet and
//! quietly got Jolt would simulate differently and nobody would know.

use crate::{PhysicsWorld, Vec3};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    fn default() -> Self {
        Backend::Jolt
    }
}

/// Why a backend cannot be used in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendError {
    /// The backend's Cargo feature is not enabled in this build.
    FeatureDisabled(Backend),
    /// Feature enabled, but the backend itself is not implemented
    /// yet (queued work — see the module table).
    NotImplemented(Backend),
    /// The backend lives outside this crate (Jolt is Godot's
    /// built-in, selected by project setting), so this crate cannot
    /// construct a world for it.
    External(Backend),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BackendError::FeatureDisabled(b) => write!(
                f,
                "physics backend {} is not compiled in: enable the `{}` Cargo feature",
                b.name(),
                b.feature_name()
            ),
            BackendError::NotImplemented(b) => write!(
                f,
                "physics backend {} is queued, not implemented yet",
                b.name()
            ),
            BackendError::External(b) => write!(
                f,
                "physics backend {} runs outside this crate (Godot built-in, \
                 project setting physics/3d/physics_engine)",
                b.name()
            ),
        }
    }
}

impl std::error::Error for BackendError {}

impl Backend {
    pub const ALL: [Backend; 7] = [
        Backend::Jolt,
        Backend::Rapier,
        Backend::Avian,
        Backend::Bullet,
        Backend::ReactPhysics3D,
        Backend::Newton,
        Backend::PhysX,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            Backend::Jolt => "Jolt",
            Backend::Rapier => "Rapier",
            Backend::Avian => "Avian",
            Backend::Bullet => "Bullet",
            Backend::ReactPhysics3D => "ReactPhysics3D",
            Backend::Newton => "Newton",
            Backend::PhysX => "PhysX",
        }
    }

    /// Cargo feature that gates this backend.
    pub fn feature_name(&self) -> &'static str {
        match self {
            Backend::Jolt => "jolt",
            Backend::Rapier => "rapier",
            Backend::Avian => "avian",
            Backend::Bullet => "bullet",
            Backend::ReactPhysics3D => "reactphysics3d",
            Backend::Newton => "newton",
            Backend::PhysX => "physx",
        }
    }

    /// Parse a backend name (case-insensitive; common aliases
    /// accepted) for config files / project settings.
    pub fn from_name(name: &str) -> Option<Backend> {
        match name.trim().to_ascii_lowercase().as_str() {
            "jolt" | "jolt physics" => Some(Backend::Jolt),
            "rapier" => Some(Backend::Rapier),
            "avian" => Some(Backend::Avian),
            "bullet" => Some(Backend::Bullet),
            "reactphysics3d" | "react" | "rp3d" => Some(Backend::ReactPhysics3D),
            "newton" | "newton dynamics" => Some(Backend::Newton),
            "physx" | "nvidia physx" => Some(Backend::PhysX),
            _ => None,
        }
    }

    /// Whether this backend's Cargo feature is enabled in the
    /// current build. Compile-time fact, reported at runtime so
    /// tools/UIs can grey out unavailable choices.
    pub fn feature_enabled(&self) -> bool {
        match self {
            Backend::Jolt => cfg!(feature = "jolt"),
            Backend::Rapier => cfg!(feature = "rapier"),
            Backend::Avian => cfg!(feature = "avian"),
            Backend::Bullet => cfg!(feature = "bullet"),
            Backend::ReactPhysics3D => cfg!(feature = "reactphysics3d"),
            Backend::Newton => cfg!(feature = "newton"),
            Backend::PhysX => cfg!(feature = "physx"),
        }
    }

    /// Whether [`create_world`] can actually construct this backend
    /// in the current build.
    pub fn is_available(&self) -> bool {
        self.ensure_available().is_ok()
    }

    /// `Ok` if usable here, otherwise the precise reason it is not.
    pub fn ensure_available(&self) -> Result<(), BackendError> {
        if !self.feature_enabled() {
            return Err(BackendError::FeatureDisabled(*self));
        }
        match self {
            // Implemented in this crate.
            Backend::Rapier | Backend::Avian => Ok(()),
            // Godot's built-in engine; the `jolt` feature is a
            // marker recording that the game targets it.
            Backend::Jolt => Err(BackendError::External(*self)),
            Backend::Bullet
            | Backend::ReactPhysics3D
            | Backend::Newton
            | Backend::PhysX => Err(BackendError::NotImplemented(*self)),
        }
    }

    /// Backends usable in this build, in [`Backend::ALL`] order.
    pub fn available() -> impl Iterator<Item = Backend> {
        Backend::ALL.into_iter().filter(|b| b.is_available())
    }

    /// Recommendation by game type (documented in README). This is
    /// advice, not availability: check [`Backend::is_available`]
    /// before constructing.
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

/// Construct a physics world for `backend` at runtime.
///
/// Fails with [`BackendError`] when the backend's feature is off,
/// when it is queued but unimplemented, or when it runs outside this
/// crate (Jolt). Never silently substitutes another engine.
pub fn create_world(
    backend: Backend,
    gravity: Vec3,
) -> Result<Box<dyn PhysicsWorld>, BackendError> {
    backend.ensure_available()?;
    #[cfg(not(any(feature = "rapier", feature = "avian")))]
    let _ = gravity;
    match backend {
        #[cfg(feature = "rapier")]
        Backend::Rapier => Ok(Box::new(crate::RapierWorld::new(gravity))),
        #[cfg(feature = "avian")]
        Backend::Avian => {
            Ok(Box::new(crate::AvianStyleWorld::new(gravity)))
        }
        // ensure_available() above already rejected every other
        // backend; this arm exists for exhaustiveness when the
        // rapier feature is off.
        other => Err(other.ensure_available().unwrap_err()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_backend_is_jolt_and_names_roundtrip() {
        assert_eq!(Backend::default(), Backend::Jolt);
        for backend in Backend::ALL {
            assert_eq!(Backend::from_name(backend.name()), Some(backend));
            assert_eq!(Backend::from_name(backend.feature_name()), Some(backend));
        }
        assert_eq!(Backend::from_name("  JOLT Physics "), Some(Backend::Jolt));
        assert_eq!(Backend::from_name("rp3d"), Some(Backend::ReactPhysics3D));
        assert_eq!(Backend::from_name("havok"), None);
    }

    #[test]
    fn feature_flags_gate_availability() {
        // Jolt is the default feature (marker) and external.
        #[cfg(feature = "jolt")]
        assert_eq!(
            Backend::Jolt.ensure_available(),
            Err(BackendError::External(Backend::Jolt))
        );
        #[cfg(not(feature = "jolt"))]
        assert_eq!(
            Backend::Jolt.ensure_available(),
            Err(BackendError::FeatureDisabled(Backend::Jolt))
        );

        // Avian-style backend: implemented here, gated only by
        // its feature.
        #[cfg(feature = "avian")]
        assert_eq!(Backend::Avian.ensure_available(), Ok(()));
        #[cfg(not(feature = "avian"))]
        assert_eq!(
            Backend::Avian.ensure_available(),
            Err(BackendError::FeatureDisabled(Backend::Avian))
        );

        // Queued backends: feature off -> FeatureDisabled, on ->
        // NotImplemented. Never silently available.
        for backend in [
            Backend::Bullet,
            Backend::ReactPhysics3D,
            Backend::Newton,
            Backend::PhysX,
        ] {
            let expected = if backend.feature_enabled() {
                BackendError::NotImplemented(backend)
            } else {
                BackendError::FeatureDisabled(backend)
            };
            assert_eq!(backend.ensure_available(), Err(expected));
            assert!(!backend.is_available());
        }
    }

    #[test]
    fn create_world_matches_feature_state() {
        let gravity = Vec3(0.0, -9.81, 0.0);
        // Jolt never constructs in-crate.
        assert!(create_world(Backend::Jolt, gravity).is_err());
        // Bullet is queued either way.
        assert!(create_world(Backend::Bullet, gravity).is_err());

        #[cfg(feature = "rapier")]
        {
            let world = create_world(Backend::Rapier, gravity).unwrap();
            assert_eq!(world.backend(), Backend::Rapier);
            assert!(Backend::available().any(|b| b == Backend::Rapier));
        }
        #[cfg(not(feature = "rapier"))]
        assert_eq!(
            create_world(Backend::Rapier, gravity).err(),
            Some(BackendError::FeatureDisabled(Backend::Rapier))
        );

        #[cfg(feature = "avian")]
        {
            let world = create_world(Backend::Avian, gravity).unwrap();
            assert_eq!(world.backend(), Backend::Avian);
            assert!(Backend::available().any(|b| b == Backend::Avian));
        }
        #[cfg(not(feature = "avian"))]
        assert_eq!(
            create_world(Backend::Avian, gravity).err(),
            Some(BackendError::FeatureDisabled(Backend::Avian))
        );

        #[cfg(not(any(feature = "rapier", feature = "avian")))]
        assert_eq!(Backend::available().count(), 0);
    }
}
