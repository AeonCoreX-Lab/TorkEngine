//! Per-worker priority deques plus the global injector queue.
//!
//! Each worker owns one deque per priority. The owner pops from the
//! back (newest first); a thief pops from the front (oldest first,
//! usually the largest remaining chunk of work). Pinned tasks live in
//! a separate per-worker queue that thieves never touch. Tasks
//! submitted from outside any worker go to a global injector queue so
//! idle workers find them without stealing; tasks submitted *by* a
//! worker go to that worker's own deque, which is what makes
//! stealing both necessary and useful for nested parallelism.
//!
//! Honest note: these are mutex-protected deques, not lock-free
//! Chase–Lev deques. Contention is one short lock per push/pop and
//! is not the bottleneck at engine task granularities, but this is
//! "work-stealing-ish", not a lock-free scheduler.

use crate::priority::Priority;
use std::collections::VecDeque;
use std::sync::Mutex;

pub(crate) type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(crate) struct PriorityQueues {
    queues: [VecDeque<Job>; Priority::COUNT],
}

impl PriorityQueues {
    pub(crate) fn push(&mut self, priority: Priority, job: Job) {
        self.queues[priority.slot()].push_back(job);
    }
    /// Owner side: highest priority first, newest within a priority.
    pub(crate) fn pop_owner(&mut self) -> Option<Job> {
        self.queues.iter_mut().find_map(|q| q.pop_back())
    }
    pub(crate) fn pop_owner_at(&mut self, slot: usize) -> Option<Job> {
        self.queues[slot].pop_back()
    }
    pub(crate) fn pop_thief_at(&mut self, slot: usize) -> Option<Job> {
        self.queues[slot].pop_front()
    }
    pub(crate) fn len(&self) -> usize {
        self.queues.iter().map(|q| q.len()).sum()
    }
}

pub(crate) struct WorkerQueue {
    pub(crate) stealable: Mutex<PriorityQueues>,
    pub(crate) pinned: Mutex<PriorityQueues>,
}

impl WorkerQueue {
    pub(crate) fn new() -> Self {
        WorkerQueue {
            stealable: Mutex::new(PriorityQueues::default()),
            pinned: Mutex::new(PriorityQueues::default()),
        }
    }
}
