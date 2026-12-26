# tork_physics — modular physics backends (Rust trait)

**Default physics: Jolt.** Other backends are chosen per game type
when needed (user rule 2026-12-26). One `PhysicsWorld` trait is the
contract, so game code does not change when the backend does.

| Backend | Licence | Status | Best for |
|---|---|---|---|
| Jolt (default) | MIT | Godot built-in, project setting `physics/3d/physics_engine="Jolt Physics"` | scene-tree action, vehicles |
| Rapier | Apache-2.0 | **Implemented here** (`RapierWorld`), 3 tests | simulation-heavy, deterministic |
| Avian | MIT OR Apache-2.0 | Queued (Bevy ECS-native; needs adapter over tork_ecs) | ECS-driven |
| Bullet | zlib (Extras/ThirdPartyLibs excluded) | Queued (C++ FFI build in CI) | soft-body, robotics |
| ReactPhysics3D | to verify from source before use | Queued (C++ FFI) | lightweight rigid-body |
| Newton Dynamics | to verify from source before use | Queued (C++ FFI) | joint/vehicle-heavy |
| NVIDIA PhysX | BSD-3 historically; SDK 5.11+ source Apache-2.0 (pin version) | Queued (C++/GPU FFI) | destruction, cloth, fluids, large scale |

Rapier bench (`examples/bench.rs`, 2026-12-26): 1,001 bodies,
120 steps, 2.07 ms/step. Honest status: only Rapier is implemented
in this crate today; Jolt works through Godot; the rest are queued
backends behind the same trait — not claimed as working.
