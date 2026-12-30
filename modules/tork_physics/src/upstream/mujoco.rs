//! Real upstream MuJoCo (tag 4.2.0, Apache-2.0), via the FFI bridge in
//! `native/mujoco_bridge.cpp`. Opt-in feature
//! `mujoco-upstream`; default physics stays Jolt.

use super::{upstream_world, FfiVtable};
use crate::Backend;
use std::ffi::c_void;

extern "C" {
    fn tork_mujoco_world_create(gravity: *const f32) -> *mut c_void;
    fn tork_mujoco_world_destroy(world: *mut c_void);
    fn tork_mujoco_add_body(
        world: *mut c_void,
        shape: i32,
        dims: *const f32,
        position: *const f32,
        dynamic: i32,
        density: f32,
        friction: f32,
        restitution: f32,
    ) -> u64;
    fn tork_mujoco_remove_body(world: *mut c_void, id: u64) -> i32;
    fn tork_mujoco_step(world: *mut c_void, dt: f32);
    fn tork_mujoco_position(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_mujoco_velocity(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_mujoco_apply_impulse(
        world: *mut c_void,
        id: u64,
        impulse: *const f32,
    ) -> i32;
    fn tork_mujoco_body_count(world: *mut c_void) -> usize;
    fn tork_mujoco_raycast_down(
        world: *mut c_void,
        origin: *const f32,
        max_distance: f32,
    ) -> f32;
}

const VTABLE: FfiVtable = FfiVtable {
    create: tork_mujoco_world_create,
    destroy: tork_mujoco_world_destroy,
    add_body: tork_mujoco_add_body,
    remove_body: tork_mujoco_remove_body,
    step: tork_mujoco_step,
    position: tork_mujoco_position,
    velocity: tork_mujoco_velocity,
    apply_impulse: tork_mujoco_apply_impulse,
    body_count: tork_mujoco_body_count,
    raycast_down: tork_mujoco_raycast_down,
};

upstream_world!(MuJoCoUpstreamWorld, Backend::MuJoCo, VTABLE);
