//! C ABI: the one-crossing-per-batch surface a C/C++ backend links.
//!
//! ```c
//! TorkBridge *b = tork_bridge_create(8192, 1024, 1024, 512, 64);
//! // per frame, producers queue whole batches (still cheap: memcpy
//! // into preallocated arenas, no allocation once sized):
//! tork_bridge_push_transforms(b, handles, floats, count);
//! tork_bridge_push_audio(b, events, event_count);
//! // one crossing hands the backend everything:
//! tork_bridge_submit(b, backend_consume, backend_state);
//! ```
//!
//! Contract:
//!
//! * Pointers passed to `push_*` are only read during the call; the
//!   bridge copies into its own arenas.
//! * Pointers inside [`TorkBatchView`] are valid only during the
//!   submit callback. Copy anything that must outlive it.
//! * Handles cross as packed `uint64_t` (see [`Handle::to_bits`]).
//! * Transform floats are stride-10: `px py pz qx qy qz qw sx sy sz`.
//! * Every function returns a `TORK_BRIDGE_*` status code; null
//!   pointers and bad counts are reported, never dereferenced.
//! * A bridge is single-threaded: use one per producer thread or
//!   synchronise externally. It is not `Sync` by design — the frame
//!   model is "fill, submit, reuse".
//!
//! The matching header is `include/tork_bridge.h`; keep the two in
//! sync when adding entry points.

use crate::bridge::{BatchView, Bridge, FrameSummary};
use crate::buffer::BufferCapacities;
use crate::command::{AudioEvent, BridgeError, BufferUpload, CommandHeader};
use crate::handle::Handle;
use crate::transform::Transform;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Status codes returned by every `tork_bridge_*` function.
pub const TORK_BRIDGE_OK: i32 = 0;
pub const TORK_BRIDGE_ERR_NULL: i32 = 1;
pub const TORK_BRIDGE_ERR_LENGTH: i32 = 2;
pub const TORK_BRIDGE_ERR_CAPACITY: i32 = 3;
pub const TORK_BRIDGE_ERR_INVALID_HANDLE: i32 = 4;
pub const TORK_BRIDGE_ERR_PANIC: i32 = 5;

/// Opaque bridge handle for C. Actually a boxed [`Bridge`].
pub enum TorkBridge {}

/// Everything a backend needs for one frame, as raw arena pointers.
/// Mirrors `TorkBatchView` in `include/tork_bridge.h` field for
/// field; do not reorder.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TorkBatchView {
    pub frame: u64,
    pub commands: *const CommandHeader,
    pub command_count: u32,
    pub transform_handles: *const Handle,
    pub transform_floats: *const f32,
    pub transform_count: u32,
    pub spawn_handles: *const Handle,
    pub spawn_archetypes: *const u32,
    pub spawn_floats: *const f32,
    pub spawn_count: u32,
    pub despawn_handles: *const Handle,
    pub despawn_count: u32,
    pub audio_events: *const AudioEvent,
    pub audio_event_count: u32,
    /// Appended fields (buffer-upload batches): records plus the
    /// byte arena their `src_offset`s index into.
    pub uploads: *const BufferUpload,
    pub upload_count: u32,
    pub upload_bytes: *const u8,
    pub upload_byte_count: u32,
}

/// Backend consume callback: called once per submit with the whole
/// frame. `user_data` is whatever was passed to
/// [`tork_bridge_submit`].
pub type TorkSubmitCallback =
    Option<extern "C" fn(view: *const TorkBatchView, user_data: *mut c_void)>;

fn view_of(batch: BatchView<'_>) -> TorkBatchView {
    let b = batch.buffer();
    TorkBatchView {
        frame: batch.frame,
        commands: b.headers().as_ptr(),
        command_count: b.command_count() as u32,
        transform_handles: b.transform_handles().as_ptr(),
        transform_floats: b.transform_floats().as_ptr(),
        transform_count: b.transform_count() as u32,
        spawn_handles: b.spawn_handles().as_ptr(),
        spawn_archetypes: b.spawn_archetypes().as_ptr(),
        spawn_floats: b.spawn_floats().as_ptr(),
        spawn_count: b.spawn_count() as u32,
        despawn_handles: b.despawn_handles().as_ptr(),
        despawn_count: b.despawn_count() as u32,
        audio_events: b.audio_events().as_ptr(),
        audio_event_count: b.audio_event_count() as u32,
        uploads: b.uploads().as_ptr(),
        upload_count: b.upload_count() as u32,
        upload_bytes: b.upload_bytes().as_ptr(),
        upload_byte_count: b.upload_byte_count() as u32,
    }
}

fn status(result: Result<(), BridgeError>) -> i32 {
    match result {
        Ok(()) => TORK_BRIDGE_OK,
        Err(BridgeError::LengthMismatch { .. }) => TORK_BRIDGE_ERR_LENGTH,
        Err(BridgeError::CapacityExceeded { .. }) => TORK_BRIDGE_ERR_CAPACITY,
    }
}

/// Run `f`, converting a Rust panic into a status code instead of
/// unwinding across the C boundary (which would be UB).
fn guard(f: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(TORK_BRIDGE_ERR_PANIC)
}

unsafe fn bridge_mut<'a>(ptr: *mut TorkBridge) -> Option<&'a mut Bridge> {
    if ptr.is_null() {
        None
    } else {
        // SAFETY: ptr came from tork_bridge_create (Box::into_raw)
        // and the caller promises not to use it after destroy, nor
        // concurrently from multiple threads.
        Some(unsafe { &mut *(ptr as *mut Bridge) })
    }
}

/// Create a bridge with preallocated arenas. Capacities are in
/// entities/events per batch kind; `commands` bounds batch headers.
/// Buffer-upload arenas get the default sizing (1024 records /
/// 1 MiB payload); use [`tork_bridge_create_ex`] to size them.
/// Returns null only on allocation failure inside Rust (panic guard).
#[no_mangle]
pub extern "C" fn tork_bridge_create(
    transform_capacity: u32,
    spawn_capacity: u32,
    despawn_capacity: u32,
    audio_capacity: u32,
    command_capacity: u32,
) -> *mut TorkBridge {
    tork_bridge_create_ex(
        transform_capacity,
        spawn_capacity,
        despawn_capacity,
        audio_capacity,
        command_capacity,
        BufferCapacities::DEFAULT_FRAME.uploads as u32,
        BufferCapacities::DEFAULT_FRAME.upload_bytes as u32,
    )
}

/// Like [`tork_bridge_create`], with explicit buffer-upload arena
/// capacities (records and payload bytes).
#[no_mangle]
pub extern "C" fn tork_bridge_create_ex(
    transform_capacity: u32,
    spawn_capacity: u32,
    despawn_capacity: u32,
    audio_capacity: u32,
    command_capacity: u32,
    upload_capacity: u32,
    upload_byte_capacity: u32,
) -> *mut TorkBridge {
    let caps = BufferCapacities {
        commands: command_capacity as usize,
        transforms: transform_capacity as usize,
        spawns: spawn_capacity as usize,
        despawns: despawn_capacity as usize,
        audio_events: audio_capacity as usize,
        uploads: upload_capacity as usize,
        upload_bytes: upload_byte_capacity as usize,
    };
    match catch_unwind(|| Bridge::with_capacity(caps, transform_capacity as usize)) {
        Ok(bridge) => Box::into_raw(Box::new(bridge)) as *mut TorkBridge,
        Err(_) => std::ptr::null_mut(),
    }
}

/// Destroy a bridge created by [`tork_bridge_create`]. Null is a
/// no-op. Using the pointer afterwards is the caller's bug.
#[no_mangle]
pub extern "C" fn tork_bridge_destroy(ptr: *mut TorkBridge) {
    if !ptr.is_null() {
        // SAFETY: inverse of Box::into_raw in tork_bridge_create.
        drop(unsafe { Box::from_raw(ptr as *mut Bridge) });
    }
}

/// Issue a generational handle; returns its packed `u64` bits, or 0
/// for a null bridge (0 is never a valid handle: generation 0).
#[no_mangle]
pub extern "C" fn tork_bridge_alloc_handle(ptr: *mut TorkBridge) -> u64 {
    match catch_unwind(AssertUnwindSafe(|| unsafe { bridge_mut(ptr) })) {
        Ok(Some(bridge)) => bridge.alloc_handle().to_bits(),
        _ => 0,
    }
}

/// Retire a handle by its packed bits.
#[no_mangle]
pub extern "C" fn tork_bridge_free_handle(ptr: *mut TorkBridge, handle_bits: u64) -> i32 {
    guard(|| match unsafe { bridge_mut(ptr) } {
        None => TORK_BRIDGE_ERR_NULL,
        Some(bridge) => {
            if bridge.free_handle(Handle::from_bits(handle_bits)) {
                TORK_BRIDGE_OK
            } else {
                TORK_BRIDGE_ERR_INVALID_HANDLE
            }
        }
    })
}

/// 1 if the packed handle still refers to a live entity, else 0.
#[no_mangle]
pub extern "C" fn tork_bridge_handle_is_alive(ptr: *mut TorkBridge, handle_bits: u64) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| unsafe { bridge_mut(ptr) })) {
        Ok(Some(bridge)) => bridge.handles().is_alive(Handle::from_bits(handle_bits)) as i32,
        _ => 0,
    }
}

/// Queue one transform batch. `handles` is `count` packed `u64`s,
/// `floats` is `count * 10` stride-10 transform floats. Fails with
/// `TORK_BRIDGE_ERR_CAPACITY` rather than allocating when the batch
/// exceeds preallocated capacity.
#[no_mangle]
pub extern "C" fn tork_bridge_push_transforms(
    ptr: *mut TorkBridge,
    handles: *const u64,
    floats: *const f32,
    count: u32,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        if count > 0 && (handles.is_null() || floats.is_null()) {
            return TORK_BRIDGE_ERR_NULL;
        }
        let n = count as usize;
        // SAFETY: caller guarantees both arrays hold `count` /
        // `count * 10` readable elements for the call's duration.
        let handle_bits = unsafe { std::slice::from_raw_parts(handles, n) };
        let packed = unsafe { std::slice::from_raw_parts(floats, n * Transform::FLOATS) };
        // Raw push is capacity-checked and writes straight into the
        // preallocated arenas: no scratch allocation on this path.
        status(bridge.buffer_mut().push_transform_batch_raw(handle_bits, packed))
    })
}

/// Queue one spawn batch: packed handles, archetype ids, and
/// stride-10 initial transform floats, `count` of each.
#[no_mangle]
pub extern "C" fn tork_bridge_push_spawns(
    ptr: *mut TorkBridge,
    handles: *const u64,
    archetypes: *const u32,
    floats: *const f32,
    count: u32,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        if count > 0 && (handles.is_null() || archetypes.is_null() || floats.is_null()) {
            return TORK_BRIDGE_ERR_NULL;
        }
        let n = count as usize;
        // SAFETY: as tork_bridge_push_transforms.
        let handle_bits = unsafe { std::slice::from_raw_parts(handles, n) };
        let archetypes = unsafe { std::slice::from_raw_parts(archetypes, n) };
        let packed = unsafe { std::slice::from_raw_parts(floats, n * Transform::FLOATS) };
        status(bridge.buffer_mut().push_spawn_batch_raw(handle_bits, archetypes, packed))
    })
}

/// Queue one despawn batch of packed handles.
#[no_mangle]
pub extern "C" fn tork_bridge_push_despawns(
    ptr: *mut TorkBridge,
    handles: *const u64,
    count: u32,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        if count > 0 && handles.is_null() {
            return TORK_BRIDGE_ERR_NULL;
        }
        let n = count as usize;
        // SAFETY: caller guarantees `count` readable u64s.
        let handle_bits = unsafe { std::slice::from_raw_parts(handles, n) };
        status(bridge.buffer_mut().push_despawn_batch_raw(handle_bits))
    })
}

/// Queue one audio event batch. `events` points to `count`
/// `TorkAudioEvent` records (layout = [`AudioEvent`]).
#[no_mangle]
pub extern "C" fn tork_bridge_push_audio(
    ptr: *mut TorkBridge,
    events: *const AudioEvent,
    count: u32,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        if count > 0 && events.is_null() {
            return TORK_BRIDGE_ERR_NULL;
        }
        // SAFETY: caller guarantees `count` readable records.
        let events = unsafe { std::slice::from_raw_parts(events, count as usize) };
        status(bridge.buffer_mut().try_push_audio_batch(events))
    })
}

/// Queue one buffer-upload batch. `records` is `record_count`
/// `TorkBufferUpload` records whose `src_offset`s index into the
/// `byte_count`-byte `bytes` payload arena. Records outside the
/// payload return `TORK_BRIDGE_ERR_LENGTH`; exceeding preallocated
/// capacity returns `TORK_BRIDGE_ERR_CAPACITY`. Nothing is queued
/// on error.
#[no_mangle]
pub extern "C" fn tork_bridge_push_uploads(
    ptr: *mut TorkBridge,
    records: *const BufferUpload,
    record_count: u32,
    bytes: *const u8,
    byte_count: u32,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        if (record_count > 0 && records.is_null()) || (byte_count > 0 && bytes.is_null()) {
            return TORK_BRIDGE_ERR_NULL;
        }
        // SAFETY: caller guarantees both arrays are readable for
        // the call's duration at the stated counts.
        let records = unsafe { std::slice::from_raw_parts(records, record_count as usize) };
        let payload = unsafe { std::slice::from_raw_parts(bytes, byte_count as usize) };
        status(bridge.buffer_mut().push_upload_batch_raw(records, payload))
    })
}

/// Submit the frame: invoke `callback` once with the whole batch
/// view, then clear the buffer for reuse. A null callback is legal
/// (frame is counted and discarded). This is the single crossing a
/// backend pays per frame.
#[no_mangle]
pub extern "C" fn tork_bridge_submit(
    ptr: *mut TorkBridge,
    callback: TorkSubmitCallback,
    user_data: *mut c_void,
) -> i32 {
    guard(|| {
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        bridge.submit(|batch| {
            if let Some(cb) = callback {
                let view = view_of(batch);
                cb(&view, user_data);
            }
        });
        TORK_BRIDGE_OK
    })
}

/// Discard queued batches without submitting (allocations kept).
#[no_mangle]
pub extern "C" fn tork_bridge_clear(ptr: *mut TorkBridge) -> i32 {
    guard(|| match unsafe { bridge_mut(ptr) } {
        None => TORK_BRIDGE_ERR_NULL,
        Some(bridge) => {
            bridge.buffer_mut().clear();
            TORK_BRIDGE_OK
        }
    })
}

/// Batches currently queued (0 for a null bridge).
#[no_mangle]
pub extern "C" fn tork_bridge_command_count(ptr: *mut TorkBridge) -> u32 {
    match catch_unwind(AssertUnwindSafe(|| unsafe { bridge_mut(ptr) })) {
        Ok(Some(bridge)) => bridge.buffer().command_count() as u32,
        _ => 0,
    }
}

/// Copy the most recent submitted frame's summary into `out`.
/// Returns `TORK_BRIDGE_ERR_LENGTH` if no frame was submitted yet.
#[no_mangle]
pub extern "C" fn tork_bridge_last_frame(ptr: *mut TorkBridge, out: *mut FrameSummary) -> i32 {
    guard(|| {
        if out.is_null() {
            return TORK_BRIDGE_ERR_NULL;
        }
        let Some(bridge) = (unsafe { bridge_mut(ptr) }) else {
            return TORK_BRIDGE_ERR_NULL;
        };
        match bridge.last_frame() {
            Some(summary) => {
                // SAFETY: caller guarantees `out` is writable.
                unsafe { *out = summary };
                TORK_BRIDGE_OK
            }
            None => TORK_BRIDGE_ERR_LENGTH,
        }
    })
}
