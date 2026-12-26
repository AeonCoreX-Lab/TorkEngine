//! Task priorities and pinning targets.

/// Scheduling priority. Higher priorities are dequeued first on every
/// queue. Within one priority, a worker runs its own newest task first
/// (LIFO, cache-friendly depth-first behaviour, as in enkiTS-style
/// schedulers) while thieves take the oldest task first (FIFO).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

impl Priority {
    pub(crate) const COUNT: usize = 4;
    /// Queue index, 0 = highest priority (scanned first).
    pub(crate) fn slot(self) -> usize {
        3 - self as usize
    }
}

impl Default for Priority {
    fn default() -> Self {
        Priority::Normal
    }
}

/// Where a pinned task may run. Pinned tasks are never stolen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// Only on the thread that created the scheduler, and only when
    /// that thread pumps it (`Scheduler::run_pinned_main`) or waits
    /// with helping on a task handle. For OS/window/GPU-affine work.
    Main,
    /// Only on the worker with this index (0-based). Out-of-range
    /// indices are clamped to the last worker.
    Worker(usize),
}
