//! tork_vram — BufferedVRAM ECS↔GPU mirror for TorkEngine.
//!
//! ECS component data the GPU consumes every frame (instance
//! transforms, skinning palettes, per-instance colours) is
//! mirrored into GPU buffers with per-slot dirty-range tracking,
//! so only changed byte ranges upload — batched through the one
//! FFI bridge (`tork_bridge` `BufferUploadBatch`) into
//! RenderingDevice buffers. This is the data path GPU-driven
//! culling / indirect draw feeds from; without it, culling is
//! GPU-side but uploads stay CPU-per-object.
//!
//! Pieces:
//! - [`BufferedMirror`]: CPU staging + double/triple-buffered
//!   slot ring, each slot with its own coalesced dirty ranges,
//!   fence gating (never overwrite an in-flight slot), budgeted
//!   upload plans with deferred remainder, growth with per-slot
//!   `realloc` reporting. Unchanged writes dirty nothing.
//! - [`EcsMirror`]: syncs one `tork_ecs` component column into
//!   the mirror; stable per-entity slots, swap-remove on
//!   despawn, byte-compare change detection.
//! - Sinks: [`queue_plan_to_bridge`] for the real consumer path,
//!   [`CpuSink`] for byte-exact verification/readback.
//!
//! Honest limits: this crate is the staging/planning/transport
//! layer. It performs **no GPU dispatch** and owns no
//! RenderingDevice buffers — the consumer applies plans
//! (`buffer_update`) and reports fences back. Upload-byte counts
//! in [`MirrorStats`] are measured; no frame-time or GPU
//! performance claim is made until a real-device run measures
//! the consumer side. ECS sync encodes every live entity per
//! call (O(n) CPU) to find changes; the saving is upload bytes.
//! Single-threaded by design, like the bridge: fill → plan →
//! submit → commit, once per frame.

pub mod dirty;
pub mod ecs;
pub mod error;
pub mod layout;
pub mod mirror;
pub mod sink;

pub use dirty::{ByteRange, DirtyRanges};
pub use ecs::{EcsMirror, SyncReport};
pub use error::VramError;
pub use layout::{BufferLayout, GpuElement};
pub use mirror::{BufferedMirror, Buffering, MirrorConfig, MirrorStats, UploadCopy, UploadPlan};
pub use sink::{queue_plan_to_bridge, CpuSink};
