// TorkEngine's own C ABI over the optional upstream physics engines.
//
// Each bridge translation unit (bullet_bridge.cpp,
// reactphysics3d_bridge.cpp, newton_bridge.cpp, physx_bridge.cpp,
// mujoco_bridge.cpp) implements this same shape of API under its
// own symbol prefix (tork_bullet_*, tork_reactphysics3d_*,
// tork_newton_*, tork_physx_*, tork_mujoco_*), so several
// upstream backends can be linked into
// one binary without symbol collisions. The bridges are original
// TorkEngine code written against each engine's public headers;
// no upstream code is copied into this repository. Upstream
// sources are fetched at build time at a pinned tag (see
// build/pins.rs) or supplied by the user, and stay under their
// own licences (see docs/upstream-backends.md).
//
// Shape encoding (dims are interpreted per shape):
//   0 = ball    dims = { radius, 0, 0 }
//   1 = box     dims = { half_extent_x, half_extent_y, half_extent_z }
//   2 = capsule dims = { half_height, radius, 0 }  (Y axis up,
//       half_height excludes the hemispherical caps)
//
// All functions are null-safe: a null world / unknown id yields
// 0 / -1 instead of crashing. Positions and velocities are world
// space, metres and metres/second, Y up.

#pragma once

#include <cstddef>
#include <cstdint>

#define TORK_UPSTREAM_DECLARE(prefix, WorldType)                                     \
    extern "C" {                                                          \
    struct WorldType;                                             \
    WorldType* prefix##_world_create(const float gravity[3]);     \
    void prefix##_world_destroy(WorldType* world);                \
    std::uint64_t prefix##_add_body(WorldType* world,             \
                                    int shape, const float dims[3],       \
                                    const float position[3], int dynamic, \
                                    float density, float friction,        \
                                    float restitution);                   \
    int prefix##_remove_body(WorldType* world,                    \
                             std::uint64_t id);                           \
    void prefix##_step(WorldType* world, float dt);               \
    int prefix##_position(WorldType* world, std::uint64_t id,     \
                          float out[3]);                                  \
    int prefix##_velocity(WorldType* world, std::uint64_t id,     \
                          float out[3]);                                  \
    int prefix##_apply_impulse(WorldType* world,                  \
                               std::uint64_t id,                          \
                               const float impulse[3]);                   \
    std::size_t prefix##_body_count(WorldType* world);            \
    float prefix##_raycast_down(WorldType* world,                 \
                                const float origin[3],                    \
                                float max_distance);                      \
    }
