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

/// A named priority pool: a scheduling domain (ECS simulation,
/// render preparation, audio, general work) with its own base
/// priority and optional pin affinity. Explicit task graphs
/// (`crate::dag::FrameGraph`) assign every node to a pool; the
/// node's effective priority is the higher of its own priority and
/// its pool's base priority, so a critical pool cannot be starved
/// by a node declared `Low`, and a `Critical` node in a low pool
/// still runs early. Pools are scheduling domains over the one
/// scheduler — not separate thread pools — so cross-domain work
/// is profiled and ordered as one graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Pool {
    Ecs,
    Render,
    Audio,
    General,
    /// Game-defined pool (index into the graph's pool configs).
    Custom(u16),
}

impl Pool {
    pub fn name(self) -> &'static str {
        match self {
            Pool::Ecs => "ecs",
            Pool::Render => "render",
            Pool::Audio => "audio",
            Pool::General => "general",
            Pool::Custom(_) => "custom",
        }
    }
    /// Default base priority per pool. Audio is latency-sensitive,
    /// render preparation feeds the frame deadline, ECS simulation
    /// is the bulk throughput work, general work fills gaps.
    pub fn default_priority(self) -> Priority {
        match self {
            Pool::Audio => Priority::Critical,
            Pool::Render => Priority::High,
            Pool::Ecs => Priority::Normal,
            Pool::General | Pool::Custom(_) => Priority::Low,
        }
    }
}

/// Per-pool scheduling configuration for an explicit task graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolConfig {
    pub base_priority: Priority,
    /// Pin applied to nodes in this pool unless the node overrides
    /// it. `None` = stealable worker work. Render submission that
    /// must touch the GPU context typically pins `Pin::Main`.
    pub pin: Option<Pin>,
}

impl PoolConfig {
    pub fn new(base_priority: Priority) -> Self {
        PoolConfig { base_priority, pin: None }
    }
    pub fn pinned(base_priority: Priority, pin: Pin) -> Self {
        PoolConfig { base_priority, pin: Some(pin) }
    }
}

impl Default for PoolConfig {
    fn default() -> Self {
        PoolConfig::new(Priority::Normal)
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
