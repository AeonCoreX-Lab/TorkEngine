//! tork_tasks — task scheduler for TorkEngine (own Rust
//! implementation of the enkiTS-style design: a work-stealing-ish
//! thread pool with priorities, pinned tasks, task-graph
//! dependencies and helping waits).
//!
//! Licence note: enkiTS is zlib-licensed (verified in the engine
//! registry). No enkiTS code was copied or ported; only the design
//! ideas (per-thread deques, stealing, pinned tasks, wait-with-
//! helping) are reimplemented here from scratch.
//!
//! Quick tour:
//! - `Scheduler::submit(priority, f)` — fire a task, get a handle.
//! - `TaskHandle::wait()` — wait while *helping* run queued work,
//!   so nested submit-and-wait does not deadlock.
//! - `Scheduler::submit_pinned(Pin::Main, ..)` — main-thread-only
//!   work, pumped once per frame with `run_pinned_main()`;
//!   `Pin::Worker(i)` pins to one worker and is never stolen.
//! - `TaskGraph` — nodes + `depends_on` edges, cycle-checked.
//! - `FrameGraph` (`dag`) — the explicit frame DAG: named nodes
//!   in ECS/render/audio priority pools, resource read/write
//!   declarations deriving conflict edges, deterministic plan
//!   (levels, critical path), cycle paths by name, and a
//!   deterministic inline execution mode.
//! - `submit_after(&[handles], ..)` — ad-hoc dependencies.
//! - `parallel_for` / `parallel_reduce` — chunked loops; the
//!   reduce combines in chunk order, so its result is deterministic
//!   for a fixed chunk size regardless of scheduling.
//!
//! Honest status: deques are mutex-protected, not lock-free
//! Chase–Lev; priority is strict within each queue and scanned
//! across queues, but a running task is never preempted and a
//! low-priority task already running cannot be displaced. No
//! NUMA/affinity control, no task cancellation, no fibres.

mod completion;
pub mod dag;
pub mod graph;
pub mod handle;
pub mod priority;
mod queue;
pub mod scheduler;

pub use dag::{
    Access, DagError, DagNodeId, FrameGraph, GraphPlan, InlineReport, PlanNode, PoolStats,
    ResourceId,
};
pub use graph::{GraphError, GraphHandle, NodeId, TaskGraph};
pub use handle::{TaskHandle, TaskPanicked};
pub use priority::{Pin, Pool, PoolConfig, Priority};
pub use scheduler::{Scheduler, SchedulerStats};
