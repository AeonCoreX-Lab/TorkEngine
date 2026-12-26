# tork_physics — modular physics backends (Rust trait)

**Default physics: Jolt.** Other backends are chosen per game type
when needed (user rule 2026-12-26). One `PhysicsWorld` trait is the
contract, so game code does not change when the backend does.

| Backend | Licence | Status | Best for |
|---|---|---|---|
| Jolt (default) | MIT | Godot built-in, project setting `physics/3d/physics_engine="Jolt Physics"` | scene-tree action, vehicles |
| Rapier | Apache-2.0 | **Implemented here** (`RapierWorld`), 3 tests | simulation-heavy, deterministic |
| Avian-style XPBD | own code, MIT (this crate) | **Implemented here** (`AvianStyleWorld`, feature `avian`), 5 tests — see below | ECS-driven |
| Bullet-style | own code, MIT (this crate); upstream Bullet zlib (Extras excluded) | **Implemented here** (`BulletStyleWorld`, feature `bullet`), 7 tests | soft-body/robotics-style solver concepts |
| ReactPhysics3D-style | own code, MIT; upstream zlib expected (verify) | **Implemented here** (`ReactPhysics3DStyleWorld`, feature `reactphysics3d`), 7 tests | lightweight rigid-body |
| Newton-style | own code, MIT; upstream zlib expected (verify) | **Implemented here** (`NewtonStyleWorld`, feature `newton`), 7 tests | stack/joint-heavy solver concepts |
| PhysX-style | own code, MIT; upstream BSD-3 expected (verify + pin) | **Implemented here** (`PhysXStyleWorld`, feature `physx`), 7 tests | large-scale/TGS solver concepts |

Rapier bench (`examples/bench.rs`, 2026-12-26): 1,001 bodies,
120 steps, 2.07 ms/step. Honest status: Rapier, the Avian-style
XPBD backend and the four impulse style backends (Bullet /
ReactPhysics3D / Newton / PhysX-style) are implemented in this
crate as own code; Jolt works through Godot. The style backends
are **not** the upstream engines and link no upstream code —
upstream licences in the table are for reference and must be
verified from source before linking any upstream code.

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
implemented opt-in as own solvers, no dependency).
`create_world(backend, gravity)` selects at runtime; a disabled
feature returns a typed `FeatureDisabled` error, never a silent
fallback. Verified combinations: default, `--no-default-features
--features jolt`, each style backend alone, `avian` alone, and
`--all-features` (39 tests).

Verified feature combinations (2026-12-26): default
(jolt+rapier), `--no-default-features --features jolt`,
`--no-default-features --features avian`, `--all-features` —
all tests pass in each.
