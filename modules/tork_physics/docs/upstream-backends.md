# Upstream physics backends — pins, licences, build status

Verified 2026-12-26. Default physics is always **Jolt** (Godot
built-in, MIT). Every backend below is opt-in behind its own
Cargo feature, never a default. The own-code `*StyleWorld`
backends (`avian`, `bullet`, `reactphysics3d`, `newton`,
`physx` features) remain available and dependency-free; when
both a style and an upstream feature for one engine are on,
`create_world` constructs the upstream world.

Method: each licence was read in the official repository at
the exact pinned tag (shallow clone of that tag, LICENSE file
read directly), not from aggregator sites. Bridges in
`native/` are original TorkEngine code written against each
engine's public headers; no upstream code is copied into this
repository. Upstream source is fetched at build time at the
pinned tag into Cargo's `OUT_DIR`, or supplied via
`TORK_<ENGINE>_DIR`, or vendored by the user in
`vendor/<engine>/` with its LICENSE intact (see
`build/fetch.rs`, pins in `build/pins.rs`).
`TORK_PHYSICS_OFFLINE=1` forbids the build-time fetch.

This is an engineering summary, not legal advice. Shipping a
game with any of these engines means shipping that engine's
licence notice with the game.

## Avian (avian3d) — MIT OR Apache-2.0

- Source: https://github.com/avianphysics/avian — `LICENSE-MIT`
  and `LICENSE-APACHE` at tag `v0.8.0`; crate `avian3d`
  `license = "MIT OR Apache-2.0"` in its Cargo.toml.
- Pin: `avian3d = "=0.8.0"` (exact; Avian is version-locked to
  Bevy, 0.8 ↔ Bevy 0.20), `default-features = false` with
  `3d`, `parry-f32`, `xpbd_joints` — no render/debug plugin.
  `bevy 0.20` minimal features (app/ecs/time/transform/asset).
- Integration: `avian-upstream` feature,
  `src/upstream/avian.rs` — headless Bevy `App`
  (MinimalPlugins + TransformPlugin + PhysicsPlugins) mapped
  onto the `PhysicsWorld` trait.
- Cost to know: this pulls a second ECS (Bevy) beside Godot /
  `tork_ecs`. That weight is why it is opt-in and why the
  own-code Avian-style backend exists.

## Bullet — zlib (Extras excluded)

- Source: https://github.com/bulletphysics/bullet3 —
  `LICENSE.txt` at tag `3.25`: zlib for the repository
  **except `Extras` and `examples/ThirdPartyLibs`**.
- Pin: tag `3.25` (latest upstream release tag).
- Integration: `bullet-upstream` feature,
  `native/bullet_bridge.cpp`. The build compiles only
  `src/BulletCollision`, `src/BulletDynamics`,
  `src/LinearMath`. `Extras`, `examples/ThirdPartyLibs`,
  `Bullet3*` (OpenCL) and `clew` are never compiled or
  shipped, so the excluded-licence parts cannot leak in.
- Source resolution: `TORK_BULLET_DIR`, `vendor/bullet/`, or
  pinned clone.

## ReactPhysics3D — zlib

- Source: https://github.com/DanielChappuis/reactphysics3d —
  `LICENSE` at tag `v0.10.2`: zlib, Copyright Daniel Chappuis.
- Pin: tag `v0.10.2`.
- Integration: `reactphysics3d-upstream` feature,
  `native/reactphysics3d_bridge.cpp`; compiles upstream
  `src/**/*.cpp` against `include/`.
- Source resolution: `TORK_REACTPHYSICS3D_DIR`,
  `vendor/reactphysics3d/`, or pinned clone.

## Newton Dynamics — zlib

- Source: https://github.com/MADEAPPS/newton-dynamics —
  `LICENSE` at tag `v4.02`: "Newton zlib license", Julio Jerez
  and Alain Suero. (Development continues in the author's
  `JulioJerez/newton-dynamics` fork; we pin the last stable
  MADEAPPS release tag and re-verify before moving.)
- Pin: tag `v4.02`.
- Integration: `newton-upstream` feature,
  `native/newton_bridge.cpp` over the `ndWorld` /
  `ndBodyDynamic` C++ API. The build mirrors upstream's own
  `newton-4.00/sdk/CMakeLists.txt` static-library source set
  (dTinyxml, dCore, dCollision, dNewton + dModels/dJoints/
  dIkSolver/dParticles/dVehicle/dCharacter,
  `_D_SINGLE_LIBRARY`, `-fms-extensions`). `applications/`,
  `thirdParty/`, `dProfiler` and the AVX2/CUDA/OpenCL solver
  extensions are excluded; the portable solver is used, so no
  AVX2 CPU requirement is imposed on players.
- Source resolution: `TORK_NEWTON_DIR`, `vendor/newton/`, or
  pinned clone.

## NVIDIA PhysX — Apache-2.0 source, conditional

- Source: https://github.com/NVIDIA-Omniverse/PhysX at tag
  `ovphysx-0.8.1` (PhysX SDK 5.13.0). `physx/LICENSE.md` is
  Apache-2.0 for the `physx/` source, with bundled-component
  exceptions in `physx/THIRD_PARTY_NOTICES.md`. The repo root
  `LICENSE.md` still carries the older BSD-3 text and the
  README's component-licence section points at
  `physx/LICENSE.md` as authoritative for `physx/`.
- **Condition:** prebuilt binaries and SDK distributions
  (`ovphysx` wheels/packages) are under NVIDIA Omniverse
  terms, not Apache-2.0. TorkEngine therefore builds PhysX
  **from source only**, never ships NVIDIA binaries, and
  keeps it optional-only, never a default. A shipped game
  must include the Apache-2.0 notice and the third-party
  notices for the components it uses.
- Pin: tag `ovphysx-0.8.1` (SDK 5.13.0). Do not float to
  `main`: the licence changed at SDK 5.11 (BSD-3 → Apache-2.0
  for public source), so the pin and its licence are a pair.
- Integration: `physx-upstream` feature,
  `native/physx_bridge.cpp`. The SDK build (CMake presets +
  Packman-downloaded dependencies) is too heavy and
  network-dependent to run inside a Cargo build script, so
  the build requires `TORK_PHYSX_DIR` pointing at an SDK the
  user built from the pinned source (source checkout with
  `physx/bin/<platform>/<config>/libPhysX*.a`, or an install
  tree with `include/` + `lib/`). Only our bridge is compiled
  here; it links the user's static libraries.
- Build the SDK from source (upstream's own flow, Linux):
  clone the pinned tag, then in `physx/` run
  `./buildtools/cmake_generate_projects.py linux` (or the
  preset for your platform) and build the generated project
  in `checked` or `release` config. Then
  `TORK_PHYSX_DIR=<checkout> cargo test --features physx-upstream`.

## Build verification status (2026-12-26, this environment)

Honest per-engine status; "verified" means the upstream code
was compiled here and the contract tests in
`tests/upstream.rs` passed against the real engine.

| Backend | Status |
|---|---|
| Avian upstream | **build-verified**: avian3d 0.8.0 + Bevy 0.20 compiled, 5/5 contract tests pass |
| Bullet upstream | **build-verified**: tag 3.25 compiled (core only), 5/5 contract tests pass |
| ReactPhysics3D upstream | **build-verified**: tag v0.10.2 compiled, 5/5 contract tests pass |
| Newton upstream | **build-verified**: tag v4.02 compiled (portable solver), 5/5 contract tests pass |
| PhysX upstream | **not build-verified**: bridge compiled against the pinned tag's headers and the Rust FFI type-checks (`cargo check --features physx-upstream` with a header tree, clean; missing-SDK error path also verified), but the SDK itself was not built/linked/run here — that needs the source SDK build above. Do not claim PhysX works until `TORK_PHYSX_DIR` build + tests pass on a real machine. |
| Default (Jolt + Rapier, no upstream feature) | `cargo test` passes; build script is a no-op, nothing fetched or compiled |

## Sources

- Bullet: https://github.com/bulletphysics/bullet3 (tag 3.25,
  `LICENSE.txt`)
- Avian: https://github.com/avianphysics/avian (tag v0.8.0,
  `LICENSE-MIT`, `LICENSE-APACHE`, `crates/avian3d/Cargo.toml`)
- ReactPhysics3D: https://github.com/DanielChappuis/reactphysics3d
  (tag v0.10.2, `LICENSE`, `VERSION`)
- Newton Dynamics: https://github.com/MADEAPPS/newton-dynamics
  (tag v4.02, `LICENSE`, `newton-4.00/sdk/CMakeLists.txt`)
- NVIDIA PhysX: https://github.com/NVIDIA-Omniverse/PhysX
  (tag ovphysx-0.8.1, `physx/LICENSE.md`,
  `physx/THIRD_PARTY_NOTICES.md`, README component licences)
