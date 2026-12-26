//! Real upstream physics engines, opt-in behind `*-upstream`
//! Cargo features. Default physics stays **Jolt** (Godot
//! built-in); nothing here is compiled unless its feature is on.
//!
//! | Feature | Upstream | Pin | Licence (verified 2026-12-26) |
//! |---|---|---|---|
//! | `avian-upstream` | avian3d crate (Bevy ECS) | `=0.8.0` | MIT OR Apache-2.0 |
//! | `bullet-upstream` | Bullet C++ via FFI bridge | tag `3.25` | zlib (Extras/ThirdPartyLibs excluded) |
//! | `reactphysics3d-upstream` | ReactPhysics3D C++ via FFI bridge | tag `v0.10.2` | zlib |
//! | `newton-upstream` | Newton Dynamics C++ via FFI bridge | tag `v4.02` | zlib |
//! | `physx-upstream` | NVIDIA PhysX C++ via FFI bridge | tag `ovphysx-0.8.1` (SDK 5.13.0) | `physx/` source Apache-2.0; prebuilt binaries under NVIDIA Omniverse terms — source build only, never default |
//!
//! The C/C++ bridges in `native/` are original TorkEngine code
//! against each engine's public headers; no upstream code is
//! copied into this repository. `build/` fetches the pinned
//! upstream source at build time (or uses `TORK_<ENGINE>_DIR` /
//! a user-vendored `vendor/<engine>/`) and compiles only the
//! licence-clean core libraries. See `docs/upstream-backends.md`
//! in this module for sources, build verification status and
//! the exact conditions per engine.
//!
//! These upstream worlds are distinct from the own-code
//! `*StyleWorld` backends (`bullet`, `avian`, ... features),
//! which remain available and dependency-free. When both the
//! style and upstream feature for an engine are enabled,
//! [`crate::create_world`] constructs the upstream world.

#[cfg(feature = "avian-upstream")]
pub mod avian;
#[cfg(feature = "bullet-upstream")]
pub mod bullet;
#[cfg(feature = "newton-upstream")]
pub mod newton;
#[cfg(feature = "physx-upstream")]
pub mod physx;
#[cfg(feature = "reactphysics3d-upstream")]
pub mod reactphysics3d;

#[cfg(any(
    feature = "bullet-upstream",
    feature = "reactphysics3d-upstream",
    feature = "newton-upstream",
    feature = "physx-upstream"
))]
mod ffi_world;
#[cfg(any(
    feature = "bullet-upstream",
    feature = "reactphysics3d-upstream",
    feature = "newton-upstream",
    feature = "physx-upstream"
))]
pub use ffi_world::{FfiVtable, FfiWorld};

/// Generate a typed upstream world wrapper (e.g.
/// `BulletUpstreamWorld`) delegating [`crate::PhysicsWorld`] to
/// the shared [`FfiWorld`], so each engine keeps its own type
/// while the FFI plumbing exists exactly once.
#[cfg(any(
    feature = "bullet-upstream",
    feature = "reactphysics3d-upstream",
    feature = "newton-upstream",
    feature = "physx-upstream"
))]
macro_rules! upstream_world {
    ($name:ident, $backend:expr, $vtable:expr) => {
        pub struct $name {
            inner: crate::upstream::FfiWorld,
        }

        impl $name {
            pub fn new(gravity: crate::Vec3) -> Self {
                Self {
                    inner: crate::upstream::FfiWorld::new(
                        $backend, $vtable, gravity,
                    ),
                }
            }
            pub fn earth() -> Self {
                Self::new(crate::Vec3(0.0, -9.81, 0.0))
            }
        }

        impl crate::PhysicsWorld for $name {
            fn backend(&self) -> crate::Backend {
                crate::PhysicsWorld::backend(&self.inner)
            }
            fn add_body(&mut self, desc: crate::BodyDesc) -> crate::BodyId {
                crate::PhysicsWorld::add_body(&mut self.inner, desc)
            }
            fn remove_body(&mut self, id: crate::BodyId) -> bool {
                crate::PhysicsWorld::remove_body(&mut self.inner, id)
            }
            fn step(&mut self, dt: f32) {
                crate::PhysicsWorld::step(&mut self.inner, dt)
            }
            fn position(&self, id: crate::BodyId) -> Option<crate::Vec3> {
                crate::PhysicsWorld::position(&self.inner, id)
            }
            fn velocity(&self, id: crate::BodyId) -> Option<crate::Vec3> {
                crate::PhysicsWorld::velocity(&self.inner, id)
            }
            fn apply_impulse(
                &mut self,
                id: crate::BodyId,
                impulse: crate::Vec3,
            ) -> bool {
                crate::PhysicsWorld::apply_impulse(&mut self.inner, id, impulse)
            }
            fn body_count(&self) -> usize {
                crate::PhysicsWorld::body_count(&self.inner)
            }
            fn raycast_down(
                &self,
                origin: crate::Vec3,
                max_distance: f32,
            ) -> Option<f32> {
                crate::PhysicsWorld::raycast_down(
                    &self.inner, origin, max_distance,
                )
            }
        }
    };
}
#[cfg(any(
    feature = "bullet-upstream",
    feature = "reactphysics3d-upstream",
    feature = "newton-upstream",
    feature = "physx-upstream"
))]
pub(crate) use upstream_world;
