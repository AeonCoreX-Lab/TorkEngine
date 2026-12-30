//! Pinned upstream physics engines: exact repo + tag + licence.
//!
//! Verified against each official repository's
//! LICENSE file at the pinned tag (see
//! `docs/upstream-backends.md` for sources). Bumping a pin is a
//! deliberate change: re-read that tag's LICENSE first, update
//! this table and the docs in the same commit. Nothing here is
//! ever a default backend — Jolt (Godot built-in) is.

// feature/licence are documentation fields: they record why
// each pin is allowed, next to the tag they apply to.
#[allow(dead_code)]
pub struct Pin {
 /// Feature suffix / directory name, e.g. `bullet`.
 pub name: &'static str,
 /// Cargo feature that enables this engine.
 pub feature: &'static str,
 pub repo: &'static str,
 pub tag: &'static str,
 /// Env var pointing at a user-supplied source checkout.
 pub env_dir: &'static str,
 /// File that must exist in a valid source checkout.
 pub marker: &'static str,
 pub licence: &'static str,
}

pub const PINS: &[Pin] = &[
 Pin {
 name: "bullet",
 feature: "bullet-upstream",
 repo: "https://github.com/bulletphysics/bullet3.git",
 tag: "3.25",
 env_dir: "TORK_BULLET_DIR",
 marker: "src/btBulletDynamicsCommon.h",
 // LICENSE.txt at tag 3.25: zlib for the repository
 // except Extras and examples/ThirdPartyLibs, which we
 // never compile or ship.
 licence: "zlib (Extras and examples/ThirdPartyLibs excluded)",
 },
 Pin {
 name: "reactphysics3d",
 feature: "reactphysics3d-upstream",
 repo: "https://github.com/DanielChappuis/reactphysics3d.git",
 tag: "v0.10.2",
 env_dir: "TORK_REACTPHYSICS3D_DIR",
 marker: "include/reactphysics3d/reactphysics3d.h",
 // LICENSE at tag v0.10.2: zlib, Copyright Daniel Chappuis.
 licence: "zlib",
 },
 Pin {
 name: "newton",
 feature: "newton-upstream",
 repo: "https://github.com/MADEAPPS/newton-dynamics.git",
 tag: "v4.02",
 env_dir: "TORK_NEWTON_DIR",
 marker: "newton-4.00/sdk/dNewton/ndNewton.h",
 // LICENSE at tag v4.02: zlib. Development continues in
 // the author's JulioJerez/newton-dynamics fork; we pin
 // the last stable MADEAPPS release tag.
 licence: "zlib",
 },
 Pin {
 name: "physx",
 feature: "physx-upstream",
 repo: "https://github.com/NVIDIA-Omniverse/PhysX.git",
 tag: "ovphysx-0.8.1",
 env_dir: "TORK_PHYSX_DIR",
 marker: "physx/include/PxPhysicsAPI.h",
 // physx/LICENSE.md at this tag (SDK 5.13.0): Apache-2.0
 // for the physx/ source, with bundled-component
 // exceptions in physx/THIRD_PARTY_NOTICES.md. Prebuilt
 // binaries/SDK distributions are under NVIDIA Omniverse
 // terms instead, so TorkEngine builds PhysX from source
 // only and never ships NVIDIA binaries. Optional only,
 // never a default.
 licence: "Apache-2.0 (physx/ source; binaries excluded)",
 },
 Pin {
 name: "mujoco",
 feature: "mujoco-upstream",
 repo: "https://github.com/google-deepmind/mujoco.git",
 tag: "4.2.0",
 env_dir: "TORK_MUJOCO_DIR",
 marker: "include/mujoco/mujoco.h",
 // LICENSE at tag 4.2.0: Apache License 2.0,
 // Copyright 2021 DeepMind Technologies Limited.
 // Docs under doc/ are CC BY 4.0 and are not used.
 // Menagerie robot models carry per-model licences
 // and are not included. Ship the Apache notice
 // with games that enable this backend.
 licence: "Apache-2.0",
 },
];

pub fn feature_enabled(feature: &str) -> bool {
 let key = format!("CARGO_FEATURE_{}",
 feature.to_ascii_uppercase().replace('-', "_"));
 std::env::var_os(key).is_some()
}
