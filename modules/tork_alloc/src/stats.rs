//! Allocation statistics, budgets, and a counting allocator wrapper.
//!
//! - [`AllocStats`]: plain counters (counts, current/peak bytes).
//! - [`Budget`]: a byte limit with reserve/release accounting and an
//!   RAII [`BudgetGuard`]; reservations over the limit are denied and
//!   counted, never silently allowed.
//! - [`BudgetSet`]: named per-category budgets (textures, audio, …)
//!   with a one-line-per-category report for debug overlays.
//! - [`TrackingAllocator`]: wraps any [`GlobalAlloc`] (the system
//!   allocator, or mimalloc when the feature is on) and counts every
//!   allocation through it, so a game can measure its real heap
//!   traffic. It is itself usable as a `#[global_allocator]`.

use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicU64, Ordering};

/// Counter snapshot. `current_bytes` is live bytes; `peak_bytes` is
/// its high-water mark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AllocStats {
    pub alloc_count: u64,
    pub free_count: u64,
    pub bytes_allocated_total: u64,
    pub bytes_freed_total: u64,
    pub current_bytes: u64,
    pub peak_bytes: u64,
}

impl AllocStats {
    pub fn record_alloc(&mut self, bytes: u64) {
        self.alloc_count += 1;
        self.bytes_allocated_total += bytes;
        self.current_bytes += bytes;
        self.peak_bytes = self.peak_bytes.max(self.current_bytes);
    }

    pub fn record_free(&mut self, bytes: u64) {
        self.free_count += 1;
        self.bytes_freed_total += bytes;
        self.current_bytes = self.current_bytes.saturating_sub(bytes);
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// A byte budget for one category of allocations.
#[derive(Debug, Clone)]
pub struct Budget {
    name: String,
    /// 0 means unlimited.
    limit_bytes: u64,
    stats: AllocStats,
    denied_count: u64,
    denied_bytes_total: u64,
}

impl Budget {
    pub fn new(name: impl Into<String>, limit_bytes: u64) -> Self {
        Self {
            name: name.into(),
            limit_bytes,
            stats: AllocStats::default(),
            denied_count: 0,
            denied_bytes_total: 0,
        }
    }

    pub fn unlimited(name: impl Into<String>) -> Self {
        Self::new(name, 0)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Byte limit; 0 means unlimited.
    pub fn limit_bytes(&self) -> u64 {
        self.limit_bytes
    }

    pub fn set_limit_bytes(&mut self, limit_bytes: u64) {
        self.limit_bytes = limit_bytes;
    }

    pub fn stats(&self) -> AllocStats {
        self.stats
    }

    pub fn current_bytes(&self) -> u64 {
        self.stats.current_bytes
    }

    pub fn peak_bytes(&self) -> u64 {
        self.stats.peak_bytes
    }

    /// Reservations refused for exceeding the limit.
    pub fn denied_count(&self) -> u64 {
        self.denied_count
    }

    pub fn denied_bytes_total(&self) -> u64 {
        self.denied_bytes_total
    }

    /// Bytes still available; `None` when unlimited.
    pub fn remaining_bytes(&self) -> Option<u64> {
        (self.limit_bytes != 0)
            .then(|| self.limit_bytes.saturating_sub(self.stats.current_bytes))
    }

    /// Fraction of the limit in use (0.0 when unlimited).
    pub fn utilization(&self) -> f64 {
        if self.limit_bytes == 0 {
            0.0
        } else {
            self.stats.current_bytes as f64 / self.limit_bytes as f64
        }
    }

    pub fn would_exceed(&self, bytes: u64) -> bool {
        self.limit_bytes != 0
            && self.stats.current_bytes.saturating_add(bytes) > self.limit_bytes
    }

    /// Reserve `bytes` against the budget. Returns `false` (and counts
    /// the denial) when the reservation would exceed the limit; the
    /// caller must then not allocate, or allocate elsewhere.
    pub fn try_reserve(&mut self, bytes: u64) -> bool {
        if self.would_exceed(bytes) {
            self.denied_count += 1;
            self.denied_bytes_total += bytes;
            return false;
        }
        self.stats.record_alloc(bytes);
        true
    }

    /// Release a previous reservation.
    pub fn release(&mut self, bytes: u64) {
        self.stats.record_free(bytes);
    }

    /// RAII form of [`Budget::try_reserve`]: the reservation is
    /// released when the guard drops.
    pub fn try_reserve_guard(&mut self, bytes: u64) -> Option<BudgetGuard<'_>> {
        self.try_reserve(bytes).then_some(BudgetGuard {
            budget: self,
            bytes,
        })
    }
}

/// RAII reservation; releases its bytes on drop.
pub struct BudgetGuard<'a> {
    budget: &'a mut Budget,
    bytes: u64,
}

impl BudgetGuard<'_> {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Inspect the budget while the guard holds it.
    pub fn budget(&self) -> &Budget {
        self.budget
    }
}

impl Drop for BudgetGuard<'_> {
    fn drop(&mut self) {
        self.budget.release(self.bytes);
    }
}

/// Named collection of category budgets.
#[derive(Debug, Default)]
pub struct BudgetSet {
    budgets: Vec<Budget>,
}

impl BudgetSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a category. Re-adding an existing name replaces its limit
    /// and keeps its counters.
    pub fn add(&mut self, name: impl Into<String>, limit_bytes: u64) -> &mut Budget {
        let name = name.into();
        if let Some(pos) = self.budgets.iter().position(|b| b.name == name) {
            self.budgets[pos].set_limit_bytes(limit_bytes);
            return &mut self.budgets[pos];
        }
        self.budgets.push(Budget::new(name, limit_bytes));
        self.budgets.last_mut().expect("just pushed")
    }

    pub fn get(&self, name: &str) -> Option<&Budget> {
        self.budgets.iter().find(|b| b.name == name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Budget> {
        self.budgets.iter_mut().find(|b| b.name == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Budget> {
        self.budgets.iter()
    }

    pub fn total_current_bytes(&self) -> u64 {
        self.budgets.iter().map(|b| b.current_bytes()).sum()
    }

    pub fn total_peak_bytes(&self) -> u64 {
        self.budgets.iter().map(|b| b.peak_bytes()).sum()
    }

    /// One line per category, for a debug overlay or log:
    /// `textures: 41.2 / 128.0 MiB (32%, peak 55.0 MiB, denied 0)`.
    pub fn report_lines(&self) -> Vec<String> {
        self.budgets
            .iter()
            .map(|b| {
                let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
                if b.limit_bytes() == 0 {
                    format!(
                        "{}: {:.1} MiB (unlimited, peak {:.1} MiB)",
                        b.name(),
                        mib(b.current_bytes()),
                        mib(b.peak_bytes())
                    )
                } else {
                    format!(
                        "{}: {:.1} / {:.1} MiB ({:.0}%, peak {:.1} MiB, denied {})",
                        b.name(),
                        mib(b.current_bytes()),
                        mib(b.limit_bytes()),
                        b.utilization() * 100.0,
                        mib(b.peak_bytes()),
                        b.denied_count()
                    )
                }
            })
            .collect()
    }
}

/// Counting wrapper around any [`GlobalAlloc`].
///
/// ```rust
/// use std::alloc::System;
/// use tork_alloc::TrackingAllocator;
///
/// #[global_allocator]
/// static GLOBAL: TrackingAllocator<System> = TrackingAllocator::new(System);
/// ```
///
/// Counts are relaxed atomics: exact totals, no ordering guarantees
/// between fields in a snapshot taken while other threads allocate.
pub struct TrackingAllocator<A> {
    inner: A,
    alloc_count: AtomicU64,
    free_count: AtomicU64,
    bytes_allocated_total: AtomicU64,
    bytes_freed_total: AtomicU64,
    current_bytes: AtomicU64,
    peak_bytes: AtomicU64,
}

impl<A> TrackingAllocator<A> {
    pub const fn new(inner: A) -> Self {
        Self {
            inner,
            alloc_count: AtomicU64::new(0),
            free_count: AtomicU64::new(0),
            bytes_allocated_total: AtomicU64::new(0),
            bytes_freed_total: AtomicU64::new(0),
            current_bytes: AtomicU64::new(0),
            peak_bytes: AtomicU64::new(0),
        }
    }

    pub fn inner(&self) -> &A {
        &self.inner
    }

    pub fn stats(&self) -> AllocStats {
        AllocStats {
            alloc_count: self.alloc_count.load(Ordering::Relaxed),
            free_count: self.free_count.load(Ordering::Relaxed),
            bytes_allocated_total: self.bytes_allocated_total.load(Ordering::Relaxed),
            bytes_freed_total: self.bytes_freed_total.load(Ordering::Relaxed),
            current_bytes: self.current_bytes.load(Ordering::Relaxed),
            peak_bytes: self.peak_bytes.load(Ordering::Relaxed),
        }
    }

    fn note_alloc(&self, bytes: u64) {
        self.alloc_count.fetch_add(1, Ordering::Relaxed);
        self.bytes_allocated_total
            .fetch_add(bytes, Ordering::Relaxed);
        let current = self.current_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.peak_bytes.fetch_max(current, Ordering::Relaxed);
    }

    fn note_free(&self, bytes: u64) {
        self.free_count.fetch_add(1, Ordering::Relaxed);
        self.bytes_freed_total.fetch_add(bytes, Ordering::Relaxed);
        self.current_bytes.fetch_sub(bytes, Ordering::Relaxed);
    }
}

// SAFETY: every operation forwards to the inner allocator with the
// caller's layout unchanged; counters never affect the pointers.
unsafe impl<A: GlobalAlloc> GlobalAlloc for TrackingAllocator<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { self.inner.alloc(layout) };
        if !ptr.is_null() {
            self.note_alloc(layout.size() as u64);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.note_free(layout.size() as u64);
        unsafe { self.inner.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { self.inner.alloc_zeroed(layout) };
        if !ptr.is_null() {
            self.note_alloc(layout.size() as u64);
        }
        ptr
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { self.inner.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            // Count as free-old + alloc-new so current/peak stay exact.
            self.note_free(layout.size() as u64);
            self.note_alloc(new_size as u64);
        }
        new_ptr
    }
}
