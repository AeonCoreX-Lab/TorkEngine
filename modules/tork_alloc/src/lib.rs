//! tork_alloc — allocation toolkit for TorkEngine (own Rust
//! implementation; zero dependencies unless the opt-in `mimalloc`
//! feature is enabled).
//!
//! - [`arena`]: bump-pointer arena; reset/rewind reclaims everything,
//!   chunks are kept so warmed-up frames allocate nothing.
//! - [`pool`]: fixed-capacity object pool, O(1) alloc/free, no heap
//!   traffic after construction, `Err(value)` when full.
//! - [`handle`]: generational handle allocator; stale handles never
//!   resolve after remove + slot reuse.
//! - [`scratch`]: per-frame rotating scratch arenas (double/triple
//!   buffered) plus a thread-local instance.
//! - [`stats`]: allocation counters, byte budgets with denial
//!   counting, named budget sets, and a counting
//!   [`TrackingAllocator`] wrapper for any global allocator.
//! - [`global`]: opt-in mimalloc global allocator
//!   ([`TorkGlobalAlloc`], feature `mimalloc`, **off by default**).
//!   A game installs it explicitly; this crate never does.
//!
//! ```rust
//! use tork_alloc::{Arena, FrameScratch, GenerationalAllocator};
//!
//! let arena = Arena::with_capacity(4096);
//! let name = arena.alloc_str("tork");
//! let values = arena.alloc_slice(&[1u32, 2, 3]);
//! assert_eq!(name, "tork");
//! assert_eq!(values, &[1, 2, 3]);
//!
//! let mut handles = GenerationalAllocator::new();
//! let h = handles.insert(42);
//! assert_eq!(handles.remove(h), Some(42));
//! assert_eq!(handles.get(h), None); // stale handle never resolves
//!
//! let mut scratch = FrameScratch::double_buffered();
//! for _ in 0..3 {
//!     let frame_arena = scratch.begin_frame();
//!     let tmp = frame_arena.alloc_filled(128, 0u64);
//!     tmp[0] = 7;
//! }
//! ```

pub mod arena;
pub mod global;
pub mod handle;
pub mod pool;
pub mod scratch;
pub mod stats;

pub use arena::{Arena, ArenaStats, Mark};
pub use handle::{GenerationalAllocator, Handle};
pub use pool::{FixedPool, PoolId};
pub use scratch::FrameScratch;
pub use stats::{AllocStats, Budget, BudgetGuard, BudgetSet, TrackingAllocator};

#[cfg(feature = "mimalloc")]
pub use global::{MiMalloc, TorkGlobalAlloc};

/// Install mimalloc as the process global allocator. Invoke once, at
/// the top level of the game binary crate, with the `mimalloc`
/// feature enabled:
///
/// ```ignore
/// tork_alloc::tork_global_allocator!();
/// ```
#[cfg(feature = "mimalloc")]
#[macro_export]
macro_rules! tork_global_allocator {
    () => {
        #[global_allocator]
        static GLOBAL: $crate::TorkGlobalAlloc = $crate::TorkGlobalAlloc;
    };
}
