//! # tork_pso — PSO cache and shader pre-warming for TorkEngine
//!
//! Pipeline state objects (PSOs) are expensive to compile and a classic
//! source of first-frame hitches. This crate is the engine-side layer
//! that decides *what* to compile, *when*, and *what is already known*:
//!
//! - [`descriptor`] — the full pipeline state (shader ids, blend /
//!   depth / raster state, render-target formats, vertex layout) with a
//!   canonical encoding and a stable, platform-independent hash key.
//! - [`cache`] — in-memory cache with hit/miss statistics and optional
//!   LRU capacity; compilation itself is a caller callback, so the real
//!   GPU pipeline creation stays in the renderer backend.
//! - [`prewarm`] — prioritised pre-warm queue drained under a per-frame
//!   budget (max items and max estimated milliseconds, both hard).
//! - [`manifest`] — versioned, CRC-32-checksummed disk-cache manifest,
//!   invalidated automatically when the engine or driver version
//!   changes, used to seed the cache and the pre-warm queue on startup.
//!
//! Pure Rust, zero dependencies. No GPU or file IO is performed here:
//! the caller owns pipeline creation and manifest file storage.
//!
//! ```
//! use tork_pso::{PsoCache, PsoDescriptor, PrewarmBudget, PrewarmQueue, Priority};
//!
//! let desc = PsoDescriptor::graphics(0xaaa, 0xbbb);
//! let mut cache = PsoCache::new();
//! let mut queue = PrewarmQueue::new();
//! queue.enqueue(desc.clone(), Priority::High).unwrap();
//! let report = queue.process(&mut cache, PrewarmBudget::per_frame(),
//!     |_d| Ok::<(), String>(()), |_d, _e| {});
//! assert_eq!(report.compiled.len(), 1);
//! assert!(cache.get(&desc).is_some());
//! ```

pub mod cache;
pub mod descriptor;
pub mod error;
pub mod hash;
pub mod manifest;
pub mod prewarm;

pub use cache::{CacheStats, CompileError, PsoCache, PsoHandle};
pub use descriptor::{
    BlendFactor, BlendOp, BlendState, CompareFunc, CullMode, DepthState, FrontFace, InputRate,
    PolygonMode, PsoDescriptor, PsoKey, RasterState, TextureFormat, Topology, VertexAttribute,
    VertexBufferLayout, VertexFormat,
};
pub use error::{PsoError, Result};
pub use manifest::{Manifest, MANIFEST_VERSION};
pub use prewarm::{PrewarmBudget, PrewarmQueue, PrewarmReport, Priority};
