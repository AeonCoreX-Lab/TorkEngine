# tork_physics — modular physics backends (Rust trait)

**Default physics: Jolt** for general rigid bodies, **ARSA**
(`modules/tork_arsa`) for characters/active ragdolls alongside it.
Other backends are chosen per game type when needed. One
`PhysicsWorld` trait is the contract, so game code does not change
when the backend does.

| Backend | Licence | Status | Best for |
|---|---|---|---|
| Jolt (default) | MIT | Godot built-in, project setting `physics/3d/physics_engine="Jolt Physics"` | scene-tree action, vehicles |
| ARSA (default, characters) | own code, MIT (concepts from thecapibara/ARSA, Apache-2.0 verified, no code copied) | **Implemented** in `modules/tork_arsa` (13 tests), standalone XPBD + Jolt host-motor mode | active ragdoll, balance, reflexes |
| Rapier | Apache-2.0 | **Implemented here** (`RapierWorld`), 3 tests | simulation-heavy, deterministic |
| Avian-style XPBD | own code, MIT (this crate) | **Implemented here** (`AvianStyleWorld`, feature `avian`), 5 tests — see below | ECS-driven |
| Bullet-style | own code, MIT (this crate) | **Implemented here** (`BulletStyleWorld`, feature `bullet`), 7 tests | soft-body/robotics-style solver concepts |
| ReactPhysics3D-style | own code, MIT | **Implemented here** (`ReactPhysics3DStyleWorld`, feature `reactphysics3d`), 7 tests | lightweight rigid-body |
| Newton-style | own code, MIT | **Implemented here** (`NewtonStyleWorld`, feature `newton`), 7 tests | stack/joint-heavy solver concepts |
| PhysX-style | own code, MIT | **Implemented here** (`PhysXStyleWorld`, feature `physx`), 7 tests | large-scale/TGS solver concepts |
| Avian upstream | MIT OR Apache-2.0 | **Real engine** (`AvianUpstreamWorld`, feature `avian-upstream`, avian3d =0.8.0 + Bevy 0.20) | ECS-driven, full Avian solver |
| Bullet upstream | zlib (Extras/ThirdPartyLibs excluded) | **Real engine** (`BulletUpstreamWorld`, feature `bullet-upstream`, tag 3.25, C++ FFI) | soft-body/robotics |
| ReactPhysics3D upstream | zlib | **Real engine** (`ReactPhysics3DUpstreamWorld`, feature `reactphysics3d-upstream`, tag v0.10.2, C++ FFI) | lightweight rigid-body |
| Newton upstream | zlib | **Real engine** (`NewtonUpstreamWorld`, feature `newton-upstream`, tag v4.02, C++ FFI) | stack/joint-heavy |
| PhysX upstream | Apache-2.0 (`physx/` source; binaries under NVIDIA Omniverse terms — source build only) | **Real engine, conditional** (`PhysXUpstreamWorld`, feature `physx-upstream`, tag ovphysx-0.8.1 / SDK 5.13.0, needs `TORK_PHYSX_DIR` SDK built from source; optional only, never default) | large-scale/TGS |
| MuJoCo upstream | Apache-2.0 (Google DeepMind; ship the Apache notice) | **Real engine** (`MuJoCoUpstreamWorld`, feature `mujoco-upstream`, tag 4.2.0, C FFI bridge, needs `TORK_MUJOCO_DIR` install tree built from source; optional only, never default) | articulated bodies, robotics, active ragdoll, contact-rich control |

Upstream pins, licences, source resolution
(`TORK_<ENGINE>_DIR` / `vendor/<engine>/` / pinned clone) and
per-engine build-verification status:
[`docs/upstream-backends.md`](docs/upstream-backends.md).
When both a style and an upstream feature for one engine are
on, `create_world` constructs the upstream world.

Rapier bench (`examples/bench.rs`): 1,001 bodies,
120 steps, 2.07 ms/step. Honest status: Rapier, the Avian-style
XPBD backend and the four impulse style backends (Bullet /
ReactPhysics3D / Newton / PhysX-style) are implemented in this
crate as own code; Jolt works through Godot. The style backends
are **not** the upstream engines and link no upstream code.
The `*-upstream` features link the real engines at pinned
versions with licences verified from each official repo; see `docs/upstream-backends.md` for which are
build-verified here and which are not (PhysX).

## Avian-style backend: what it is and is not

Checked: the upstream `avian3d` crate (MIT OR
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

## Impulse style backends: what they are and are not

Following the Avian-style pattern, each is TorkEngine's own
impulse solver implementing the named engine's solver concepts,
in its own subfolder (`src/bullet_backend/`,
`src/reactphysics3d_backend/`, `src/newton_backend/`,
`src/physx_backend/`), over a shared core (`src/impulse_core/`:
body storage, sphere/box/capsule contact generation, impulse
primitives, sleep tracking):

- **Bullet-style**: sequential impulses (10 iterations),
 split-impulse positional correction, deactivation sleep.
- **ReactPhysics3D-style**: sequential impulses (8 iterations)
 with warm starting (accumulated impulses cached per pair across
 steps) and Baumgarte penetration bias.
- **Newton-style**: 2 substeps x 12 iterations, island-aware
 sleep (sleeps only when touched bodies are also slow).
- **PhysX-style**: temporal Gauss-Seidel (8 substeps x 1
 iteration) with speculative contacts (2 cm margin).

All four: rigid spheres/boxes/capsules, gravity, ground + pair
collision impulses, Coulomb friction, restitution, sleep with
wake on impulse/hard impact. Shared honest limits: translation
only (no rotation/angular dynamics; boxes axis-aligned, capsules
upright), no joints, no CCD, O(n^2) pair checks (no broadphase),
sleeping bodies wake on body removal rather than support
tracking. Tests (`tests/style_backends.rs`, 7 per backend):
gravity fall, bounce, ground rest + sleep + impulse wake,
3-box stack, friction slide, head-on pair momentum exchange,
`create_world` selection.

## Feature flags

Every backend sits behind a Cargo feature; only the selected
backend is compiled. Runtime default backend is **Jolt** (Godot
built-in, external). Features: `jolt` (default marker), `rapier`
(implemented, in default set so existing tests/benches run),
`avian`, `bullet`, `reactphysics3d`, `newton`, `physx` (all
implemented opt-in as own solvers, no dependency), plus
`avian-upstream`, `bullet-upstream`, `reactphysics3d-upstream`,
`newton-upstream`, `physx-upstream` (real engines, opt-in,
never default).
`create_world(backend, gravity)` selects at runtime; a disabled
feature returns a typed `FeatureDisabled` error, never a silent
fallback.

Verified feature combinations: default
(jolt+rapier), `--no-default-features --features jolt`, each
upstream backend alone (`avian-upstream`, `bullet-upstream`,
`reactphysics3d-upstream`, `newton-upstream` — 5 contract
tests each against the real engine), and all style + upstream
backends together except PhysX (59 tests). `--all-features`
additionally enables `physx-upstream`, which requires a
PhysX SDK built from source via `TORK_PHYSX_DIR` and is not
build-verified here; see `docs/upstream-backends.md`.
