//! Completion cells: the shared state behind a `TaskHandle`.

use std::sync::{Condvar, Mutex};

pub(crate) struct Completion {
    state: Mutex<CellState>,
    done_cv: Condvar,
}

struct CellState {
    done: bool,
    panicked: bool,
    callbacks: Vec<Box<dyn FnOnce() + Send>>,
}

impl Completion {
    pub(crate) fn new() -> Self {
        Completion {
            state: Mutex::new(CellState {
                done: false,
                panicked: false,
                callbacks: Vec::new(),
            }),
            done_cv: Condvar::new(),
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.state.lock().unwrap().done
    }

    pub(crate) fn panicked(&self) -> bool {
        self.state.lock().unwrap().panicked
    }

    /// Register `cb` to run (on the completing thread) once done.
    /// Runs it immediately if already done.
    pub(crate) fn on_complete(&self, cb: Box<dyn FnOnce() + Send>) {
        let run_now = {
            let mut s = self.state.lock().unwrap();
            if s.done {
                Some(cb)
            } else {
                s.callbacks.push(cb);
                None
            }
        };
        if let Some(cb) = run_now {
            cb();
        }
    }

    pub(crate) fn complete(&self, panicked: bool) {
        let callbacks = {
            let mut s = self.state.lock().unwrap();
            s.done = true;
            s.panicked = panicked;
            std::mem::take(&mut s.callbacks)
        };
        self.done_cv.notify_all();
        for cb in callbacks {
            cb();
        }
    }

    /// Block until done. Returns whether the task panicked.
    pub(crate) fn wait_blocking(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        while !s.done {
            s = self.done_cv.wait(s).unwrap();
        }
        s.panicked
    }
}
