# tork_physics — modular physics backends (Rust trait)

**Default physics: Jolt.** Other backends are chosen per game type
when needed (user rule 2026-12-26). One `PhysicsWorld` trait is the
contract, so game code does not change when the backend does.

| Backend | Licence | Status | Best for |
|---|---|---|---|
| Jolt (default) | MIT | Godot built-in, project setting `physics/3d/physics_engine="Jolt Physics"` | scene-tree action, vehicles |
| Rapier | Apache-2.0 | **Implemented here** (`RapierWorld`), 3 tests | simulation-heavy, deterministic |
| Avian-style XPBD | own code, MIT (this crate) | **Implemented here** (`AvianStyleWorld`, feature `avian`), 5 tests — see below | ECS-driven |
| Bullet | zlib (Extras/ThirdPartyLibs excluded) | Queued (C++ FFI build in CI) | soft-body, robotics |
| ReactPhysics3D | to verify from source before use | Queued (C++ FFI) | lightweight rigid-body |
| Newton Dynamics | to verify from source before use | Queued (C++ FFI) | joint/vehicle-heavy |
| NVIDIA PhysX | BSD-3 historically; SDK 5.11+ source Apache-2.0 (pin version) | Queued (C++/GPU FFI) | destruction, cloth, fluids, large scale |

Rapier bench (`examples/bench.rs`, 2026-12-26): 1,001 bodies,
120 steps, 2.07 ms/step. Honest status: Rapier and the
Avian-style XPBD backend are implemented in this crate; Jolt
works through Godot; the rest are queued backends behind the
same trait — not claimed as working.

## Avian-style backend: what it is and is not

Checked 2026-12-26: the upstream `avian3d` crate (MIT OR
Apache-2.0; 0.8 targets Bevy 0.20) is built on the Bevy ECS —
`bevy_app`/`bevy_ecs`/`bevy_math`/`bevy_transform` are mandatory
and version-locked to Bevy releases. TorkEngine already has
Godot's scene tree plus its own `tork_ecs`; a second ECS just
for physics was judged too heavy.

So feature `avian` enables **TorkEngine's own ECS-style XPBD
rigid-body solver** (`AvianStyleWorld`, `src/avian_backend/`),
following Avian's API concepts: entities carrying `RigidBody` /
`Collider` (`sphere`/`cuboid`/`capsule`) / `Position` /
`LinearVelocity` / `Friction` / `Restitution` components in
separate component stores, a `Gravity` resource, and an XPBD
solver with substeps (default 8), position-level contact
projection, and a friction/restitution velocity pass. It is
**not** upstream Avian and does not use Bevy; no Avian code is
copied.

Honest limits: translation only — no rotation/angular dynamics
(cuboids stay axis-aligned, capsules upright); no joints, no
CCD, no sleeping islands; O(n^2) pair checks (no broadphase).
Tests (`tests/avian.rs`): gravity fall/acceleration, ball and
capsule ground collision + rest, 3-box stacking/rest,
impulse/remove/raycast, `create_world(Backend::Avian)`.

## Feature flags

Every backend sits behind a Cargo feature; only the selected
backend is compiled. Runtime default backend is **Jolt** (Godot
built-in, external). Features: `jolt` (default marker), `rapier`
(implemented, in default set so existing tests/benches run),
`avian` (implemented, opt-in, no dependency), `bullet`,
`reactphysics3d`, `newton`, `physx` (queued — enabling one
today returns a typed `NotImplemented` error, never a silent
fallback). `create_world(backend, gravity)` selects at runtime;
a disabled feature returns `FeatureDisabled`.

Verified feature combinations (2026-12-26): default
(jolt+rapier), `--no-default-features --features jolt`,
`--no-default-features --features avian`, `--all-features` —
all tests pass in each.
