//! Real upstream ReactPhysics3D (tag v0.10.2, zlib), via the FFI bridge in
//! `native/reactphysics3d_bridge.cpp`. Opt-in feature
//! `reactphysics3d-upstream`; default physics stays Jolt.

use super::{upstream_world, FfiVtable};
use crate::Backend;
use std::ffi::c_void;

extern "C" {
    fn tork_reactphysics3d_world_create(gravity: *const f32) -> *mut c_void;
    fn tork_reactphysics3d_world_destroy(world: *mut c_void);
    fn tork_reactphysics3d_add_body(
        world: *mut c_void,
        shape: i32,
        dims: *const f32,
        position: *const f32,
        dynamic: i32,
        density: f32,
        friction: f32,
        restitution: f32,
    ) -> u64;
    fn tork_reactphysics3d_remove_body(world: *mut c_void, id: u64) -> i32;
    fn tork_reactphysics3d_step(world: *mut c_void, dt: f32);
    fn tork_reactphysics3d_position(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_reactphysics3d_velocity(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_reactphysics3d_apply_impulse(
        world: *mut c_void,
        id: u64,
        impulse: *const f32,
    ) -> i32;
    fn tork_reactphysics3d_body_count(world: *mut c_void) -> usize;
    fn tork_reactphysics3d_raycast_down(
        world: *mut c_void,
        origin: *const f32,
        max_distance: f32,
    ) -> f32;
}

const VTABLE: FfiVtable = FfiVtable {
    create: tork_reactphysics3d_world_create,
    destroy: tork_reactphysics3d_world_destroy,
    add_body: tork_reactphysics3d_add_body,
    remove_body: tork_reactphysics3d_remove_body,
    step: tork_reactphysics3d_step,
    position: tork_reactphysics3d_position,
    velocity: tork_reactphysics3d_velocity,
    apply_impulse: tork_reactphysics3d_apply_impulse,
    body_count: tork_reactphysics3d_body_count,
    raycast_down: tork_reactphysics3d_raycast_down,
};

upstream_world!(ReactPhysics3DUpstreamWorld, Backend::ReactPhysics3D, VTABLE);
