//! tork_bridge — FFI batch bridge for TorkEngine.
//!
//! Native backends (Bullet, PhysX, Steam Audio, SoLoud, libpd, ...)
//! must not pay one FFI crossing per entity. This crate is the
//! batching layer between engine systems and those backends:
//!
//! * Producers queue **whole system batches** into a
//!   [`CommandBuffer`]: transform updates, spawn/despawn sets,
//!   audio events, and GPU buffer-upload ranges (the BufferedVRAM
//!   dirty-range path from `tork_vram`), each as one command over
//!   contiguous arenas.
//! * Transforms pack into one flat `f32` array (position +
//!   quaternion + scale, stride 10) a C/C++ backend can consume
//!   directly — see [`Transform`].
//! * Entities are referenced by **generational [`Handle`]s**, so a
//!   stale reference is detected instead of aliasing a recycled
//!   entity.
//! * Buffers are **preallocated and reused**: `clear` keeps capacity,
//!   and the `try_push_*` / C ABI push paths refuse to exceed the
//!   preallocated size rather than allocating mid-frame. Steady-state
//!   frames allocate nothing; tests assert capacities stay flat.
//! * [`Bridge::submit`] hands the entire frame to the consumer in
//!   **one call**. The C ABI in [`ffi`] (`tork_bridge_submit`, ...)
//!   exposes the same contract to C/C++; `include/tork_bridge.h` is
//!   the matching header.
//! * [`plan_upload`] is the GPU buffer upload contract: changed
//!   fixed-size records coalesce into dirty byte ranges for partial
//!   `buffer_update` uploads (first consumer: the `tork_hiz`
//!   instance buffer), collapsing to one full upload past a dirty
//!   threshold.
//! * A fixed-capacity [`RingBuffer`] backs the submitted-frame
//!   history and is available for bounded producer/consumer queues.
//!
//! Honest limits: this is the transport, not a backend — no physics
//! or audio library is linked here yet, and nothing in this crate
//! proves a specific backend integration. The bridge is
//! single-threaded by design (fill → submit → reuse); multi-threaded
//! producers need one bridge per thread or external synchronisation.
//! Transform floats are transported as-is: no normalisation or
//! finiteness validation is performed.

pub mod bridge;
pub mod buffer;
pub mod command;
pub mod ffi;
pub mod handle;
pub mod ring;
pub mod transform;
pub mod upload;

pub use bridge::{BatchView, Bridge, FrameSummary, FRAME_HISTORY};
pub use buffer::{ArenaCapacities, BufferCapacities, CommandBuffer};
pub use command::{
    AudioEvent, BridgeError, BufferUpload, CommandHeader, CommandKind, CommandView,
};
pub use handle::{Handle, HandleAllocator};
pub use ring::RingBuffer;
pub use transform::{pack_transforms, pack_transforms_append, packed_count, Transform};
pub use upload::{plan_upload, UploadPlan};
