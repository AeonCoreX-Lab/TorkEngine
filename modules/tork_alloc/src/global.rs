//! Opt-in mimalloc global allocator (feature `mimalloc`, off by
//! default).
//!
//! Nothing in this crate installs a global allocator by itself: a
//! game opts in explicitly, in its own binary crate:
//!
//! ```ignore
//! // Cargo.toml: tork_alloc = { path = "...", features = ["mimalloc"] }
//! #[global_allocator]
//! static GLOBAL: tork_alloc::TorkGlobalAlloc = tork_alloc::TorkGlobalAlloc;
//! ```
//!
//! or with the convenience macro `tork_alloc::tork_global_allocator!();`.
//! Without the feature this module is empty and the crate has zero
//! dependencies.

#[cfg(feature = "mimalloc")]
mod imp {
    use std::alloc::{GlobalAlloc, Layout};

    /// The upstream allocator type, re-exported for direct use and for
    /// wrapping in [`crate::TrackingAllocator`].
    pub use mimalloc::MiMalloc;

    /// TorkEngine's global-allocator handle: forwards every operation
    /// to mimalloc. A named wrapper (instead of aliasing `MiMalloc`)
    /// so engine policy — tracking, budgets, a future allocator swap —
    /// has one place to live without touching game code.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct TorkGlobalAlloc;

    // SAFETY: forwards layout and pointer unchanged to mimalloc's
    // GlobalAlloc implementation, which upholds the contract.
    unsafe impl GlobalAlloc for TorkGlobalAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            unsafe { MiMalloc.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { MiMalloc.dealloc(ptr, layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            unsafe { MiMalloc.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            unsafe { MiMalloc.realloc(ptr, layout, new_size) }
        }
    }
}

#[cfg(feature = "mimalloc")]
pub use imp::{MiMalloc, TorkGlobalAlloc};
