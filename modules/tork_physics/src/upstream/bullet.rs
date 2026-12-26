//! Real upstream Bullet (tag 3.25, zlib; Extras/ThirdPartyLibs excluded), via the FFI bridge in
//! `native/bullet_bridge.cpp`. Opt-in feature
//! `bullet-upstream`; default physics stays Jolt.

use super::{upstream_world, FfiVtable};
use crate::Backend;
use std::ffi::c_void;

extern "C" {
    fn tork_bullet_world_create(gravity: *const f32) -> *mut c_void;
    fn tork_bullet_world_destroy(world: *mut c_void);
    fn tork_bullet_add_body(
        world: *mut c_void,
        shape: i32,
        dims: *const f32,
        position: *const f32,
        dynamic: i32,
        density: f32,
        friction: f32,
        restitution: f32,
    ) -> u64;
    fn tork_bullet_remove_body(world: *mut c_void, id: u64) -> i32;
    fn tork_bullet_step(world: *mut c_void, dt: f32);
    fn tork_bullet_position(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_bullet_velocity(world: *mut c_void, id: u64, out: *mut f32) -> i32;
    fn tork_bullet_apply_impulse(
        world: *mut c_void,
        id: u64,
        impulse: *const f32,
    ) -> i32;
    fn tork_bullet_body_count(world: *mut c_void) -> usize;
    fn tork_bullet_raycast_down(
        world: *mut c_void,
        origin: *const f32,
        max_distance: f32,
    ) -> f32;
}

const VTABLE: FfiVtable = FfiVtable {
    create: tork_bullet_world_create,
    destroy: tork_bullet_world_destroy,
    add_body: tork_bullet_add_body,
    remove_body: tork_bullet_remove_body,
    step: tork_bullet_step,
    position: tork_bullet_position,
    velocity: tork_bullet_velocity,
    apply_impulse: tork_bullet_apply_impulse,
    body_count: tork_bullet_body_count,
    raycast_down: tork_bullet_raycast_down,
};

upstream_world!(BulletUpstreamWorld, Backend::Bullet, VTABLE);
