//! # tork_texstream — async texture mip streaming for TorkEngine
//!
//! The planning and state layer of texture streaming: which mip of
//! which texture should be resident, what to load next, and what to
//! evict when VRAM runs out.
//!
//! - [`texture`] — descriptors and exact mip-chain byte sizing
//!   (block-format rounding included).
//! - [`mip`] — desired-mip computation from camera distance and screen
//!   coverage, with a documented, tunable policy.
//! - [`manager`] — registry, residency model, VRAM budget with LRU
//!   eviction (pinned textures and coarsest-mip anchors protected),
//!   prioritised request queue, completion events, residency stats.
//! - [`request`] — request lifecycle and priority scoring.
//!
//! **Honest scope:** this crate performs no IO and no GPU work. It is a
//! state machine the renderer drives once per frame: feed observations,
//! drain requests to your loader, report completions back. Loading,
//! decompression and upload live outside it.
//!
//! ```
//! use tork_texstream::*;
//!
//! let mut mgr = TextureStreamManager::new(64 * 1024 * 1024);
//! mgr.register(TextureDesc::new(1, 1024, 1024, TextureFormat::Bc7)).unwrap();
//! // Camera close up: full resolution wanted, missing mips enqueued.
//! let report = mgr.update(&[Observation::with_coverage(1, 2.0, 0.5)]);
//! assert!(report.enqueued > 0);
//! let requests = mgr.poll_requests(4, None);
//! for req in requests {
//!     mgr.complete_request(req.texture, req.level, true).unwrap();
//! }
//! assert_eq!(mgr.poll_completions().len(), 4);
//! ```

pub mod error;
pub mod manager;
pub mod mip;
pub mod request;
pub mod texture;

pub use error::{Result, TexStreamError};
pub use manager::{EvictionReport, ResidencyStats, TextureStreamManager, UpdateReport};
pub use mip::{desired_mip, mip_for_coverage, mip_for_distance, MipPolicy, Observation};
pub use request::{priority_score, CompletionEvent, RequestState, StreamRequest};
pub use texture::{TextureDesc, TextureFormat};
