//! Shared FFI plumbing for the C/C++ upstream bridges.
//!
//! Every bridge in `native/` implements the same C ABI shape
//! (`native/tork_upstream_capi.h`) under its own symbol prefix.
//! A per-engine module declares its `extern "C"` functions and
//! hands them to [`FfiWorld`] as an [`FfiVtable`]; the trait
//! implementation, shape encoding and safety checks live here
//! exactly once.
//!
//! Safety contract with the bridges: world pointers are created
//! and destroyed only through the vtable, body ids are opaque
//! `u64`s issued by the bridge, and every bridge function is
//! null-safe. `FfiWorld` is `Send` (a world may move between
//! threads) but not `Sync` (no concurrent stepping).

use crate::{Backend, BodyDesc, BodyId, PhysicsWorld, Shape, Vec3};
use std::ffi::c_void;

/// Function table matching `native/tork_upstream_capi.h`.
#[derive(Clone, Copy)]
pub struct FfiVtable {
    pub create: unsafe extern "C" fn(*const f32) -> *mut c_void,
    pub destroy: unsafe extern "C" fn(*mut c_void),
    pub add_body: unsafe extern "C" fn(
        *mut c_void,
        i32,
        *const f32,
        *const f32,
        i32,
        f32,
        f32,
        f32,
    ) -> u64,
    pub remove_body: unsafe extern "C" fn(*mut c_void, u64) -> i32,
    pub step: unsafe extern "C" fn(*mut c_void, f32),
    pub position: unsafe extern "C" fn(*mut c_void, u64, *mut f32) -> i32,
    pub velocity: unsafe extern "C" fn(*mut c_void, u64, *mut f32) -> i32,
    pub apply_impulse:
        unsafe extern "C" fn(*mut c_void, u64, *const f32) -> i32,
    pub body_count: unsafe extern "C" fn(*mut c_void) -> usize,
    pub raycast_down:
        unsafe extern "C" fn(*mut c_void, *const f32, f32) -> f32,
}

pub struct FfiWorld {
    backend: Backend,
    vtable: FfiVtable,
    world: *mut c_void,
}

// The bridge world is only ever touched through &mut self
// methods (or &self reads while no step is running), so moving
// it between threads is sound; sharing it concurrently is not,
// hence Send but not Sync.
unsafe impl Send for FfiWorld {}

impl FfiWorld {
    pub fn new(backend: Backend, vtable: FfiVtable, gravity: Vec3) -> Self {
        let g = [gravity.0, gravity.1, gravity.2];
        // SAFETY: g is a valid [f32; 3] for the call; the bridge
        // copies the values and returns an owned world pointer
        // (or null on allocation failure, handled below).
        let world = unsafe { (vtable.create)(g.as_ptr()) };
        assert!(
            !world.is_null(),
            "upstream physics world creation failed for {}",
            backend.name()
        );
        Self { backend, vtable, world }
    }

    fn read_vec3(
        &self,
        f: unsafe extern "C" fn(*mut c_void, u64, *mut f32) -> i32,
        id: BodyId,
    ) -> Option<Vec3> {
        let mut out = [0.0f32; 3];
        // SAFETY: world is live (created in new, destroyed in
        // Drop); out is a valid [f32; 3] buffer.
        let ok = unsafe { f(self.world, id.0, out.as_mut_ptr()) };
        (ok != 0).then_some(Vec3(out[0], out[1], out[2]))
    }
}

impl Drop for FfiWorld {
    fn drop(&mut self) {
        // SAFETY: world came from vtable.create and is destroyed
        // exactly once, here.
        unsafe { (self.vtable.destroy)(self.world) };
    }
}

impl PhysicsWorld for FfiWorld {
    fn backend(&self) -> Backend {
        self.backend
    }

    fn add_body(&mut self, desc: BodyDesc) -> BodyId {
        let (shape, dims) = match desc.shape {
            Shape::Ball { radius } => (0, [radius, 0.0, 0.0]),
            Shape::Box { half_extents } => {
                (1, [half_extents.0, half_extents.1, half_extents.2])
            }
            Shape::Capsule { half_height, radius } => {
                (2, [half_height, radius, 0.0])
            }
        };
        let pos = [desc.position.0, desc.position.1, desc.position.2];
        // SAFETY: dims/pos are valid [f32; 3] for the call; the
        // bridge copies them. Returns 0 only on invalid shape,
        // which the match above cannot produce.
        let id = unsafe {
            (self.vtable.add_body)(
                self.world,
                shape,
                dims.as_ptr(),
                pos.as_ptr(),
                desc.dynamic as i32,
                desc.density,
                desc.friction,
                desc.restitution,
            )
        };
        BodyId(id)
    }

    fn remove_body(&mut self, id: BodyId) -> bool {
        // SAFETY: world is live; unknown ids return 0.
        unsafe { (self.vtable.remove_body)(self.world, id.0) != 0 }
    }

    fn step(&mut self, dt: f32) {
        if dt > 0.0 {
            // SAFETY: world is live; bridges substep internally.
            unsafe { (self.vtable.step)(self.world, dt) }
        }
    }

    fn position(&self, id: BodyId) -> Option<Vec3> {
        self.read_vec3(self.vtable.position, id)
    }

    fn velocity(&self, id: BodyId) -> Option<Vec3> {
        self.read_vec3(self.vtable.velocity, id)
    }

    fn apply_impulse(&mut self, id: BodyId, impulse: Vec3) -> bool {
        let v = [impulse.0, impulse.1, impulse.2];
        // SAFETY: v is a valid [f32; 3] for the call.
        unsafe {
            (self.vtable.apply_impulse)(self.world, id.0, v.as_ptr()) != 0
        }
    }

    fn body_count(&self) -> usize {
        // SAFETY: world is live.
        unsafe { (self.vtable.body_count)(self.world) }
    }

    fn raycast_down(&self, origin: Vec3, max_distance: f32) -> Option<f32> {
        let o = [origin.0, origin.1, origin.2];
        // SAFETY: o is a valid [f32; 3] for the call; bridges
        // return -1 for no hit.
        let hit =
            unsafe { (self.vtable.raycast_down)(self.world, o.as_ptr(), max_distance) };
        (hit >= 0.0).then_some(hit)
    }
}
