//! Handle to a submitted task.

use crate::completion::Completion;
use crate::scheduler::Scheduler;
use std::fmt;
use std::sync::Arc;

/// The task panicked. The panic was caught at the worker boundary so
/// one bad task cannot kill a worker thread; the payload is not
/// propagated (check the panic message on stderr / your hook).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPanicked;

impl fmt::Display for TaskPanicked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "task panicked (caught at worker boundary)")
    }
}
impl std::error::Error for TaskPanicked {}

/// Handle to a submitted task. Dropping it does not cancel the task.
#[derive(Clone)]
pub struct TaskHandle {
    pub(crate) completion: Arc<Completion>,
    pub(crate) scheduler: Scheduler,
}

impl TaskHandle {
    pub fn is_done(&self) -> bool {
        self.completion.is_done()
    }

    /// Wait for completion, *helping* meanwhile: the waiting thread
    /// executes queued tasks (including main-pinned tasks when called
    /// from the scheduler's creating thread) instead of idling. This
    /// is what makes nested submit-and-wait deadlock-free as long as
    /// the waited-on work is reachable by this thread — note a task
    /// pinned to a *different* worker, or a main-pinned task waited
    /// on from a non-main thread, can still block until that thread
    /// pumps.
    pub fn wait(&self) -> Result<(), TaskPanicked> {
        while !self.completion.is_done() {
            if !self.scheduler.help_once() {
                std::thread::park_timeout(std::time::Duration::from_micros(200));
            }
        }
        if self.completion.panicked() {
            Err(TaskPanicked)
        } else {
            Ok(())
        }
    }

    /// Wait without helping (plain blocking). Prefer `wait`.
    pub fn wait_blocking(&self) -> Result<(), TaskPanicked> {
        if self.completion.wait_blocking() {
            Err(TaskPanicked)
        } else {
            Ok(())
        }
    }
}
