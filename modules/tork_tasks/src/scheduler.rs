//! The scheduler: worker pool, routing, stealing, helping waits.

use crate::completion::Completion;
use crate::handle::{TaskHandle, TaskPanicked};
use crate::priority::{Pin, Priority};
use crate::queue::{Job, PriorityQueues, WorkerQueue};
use std::cell::Cell;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, Thread, ThreadId};
use std::time::Duration;

thread_local! {
    /// (scheduler id, worker index) when running on a worker thread.
    static CURRENT_WORKER: Cell<Option<(u64, usize)>> = const { Cell::new(None) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchedulerStats {
    pub submitted: u64,
    pub completed: u64,
    pub panicked: u64,
    /// Tasks a worker took from another worker's deque.
    pub stolen: u64,
    pub worker_count: usize,
}

pub(crate) struct Inner {
    id: u64,
    workers: Vec<WorkerQueue>,
    injector: Mutex<PriorityQueues>,
    main_queue: Mutex<PriorityQueues>,
    wake: Mutex<Vec<Thread>>,
    join_handles: Mutex<Vec<JoinHandle<()>>>,
    shutdown: AtomicBool,
    main_thread: ThreadId,
    wake_cursor: AtomicUsize,
    /// Live non-worker `Scheduler` clones; zero triggers shutdown.
    handle_count: AtomicUsize,
    submitted: AtomicU64,
    completed: AtomicU64,
    panicked: AtomicU64,
    stolen: AtomicU64,
}

/// Cloneable handle to the task scheduler. Workers start in `new`;
/// call `shutdown` (or drop the last clone) to stop them after the
/// queues drain.
pub struct Scheduler {
    pub(crate) inner: Arc<Inner>,
    counted: bool,
}

impl Clone for Scheduler {
    fn clone(&self) -> Self {
        self.inner.handle_count.fetch_add(1, Ordering::Relaxed);
        Scheduler { inner: self.inner.clone(), counted: true }
    }
}

impl Scheduler {
    /// Create a scheduler with `threads` workers (minimum 1). The
    /// calling thread is remembered as the "main" thread for
    /// `Pin::Main` tasks.
    pub fn new(threads: usize) -> Self {
        let threads = threads.max(1);
        let inner = Arc::new(Inner {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            workers: (0..threads).map(|_| WorkerQueue::new()).collect(),
            injector: Mutex::new(PriorityQueues::default()),
            main_queue: Mutex::new(PriorityQueues::default()),
            wake: Mutex::new(Vec::new()),
            join_handles: Mutex::new(Vec::new()),
            shutdown: AtomicBool::new(false),
            main_thread: thread::current().id(),
            wake_cursor: AtomicUsize::new(0),
            handle_count: AtomicUsize::new(1),
            submitted: AtomicU64::new(0),
            completed: AtomicU64::new(0),
            panicked: AtomicU64::new(0),
            stolen: AtomicU64::new(0),
        });
        let scheduler = Scheduler { inner, counted: true };
        let mut handles = Vec::new();
        let mut wake = Vec::new();
        for index in 0..threads {
            // Worker clones are not counted: dropping the last user
            // handle must still shut the pool down.
            let sched = Scheduler { inner: scheduler.inner.clone(), counted: false };
            let handle = thread::Builder::new()
                .name(format!("tork-worker-{index}"))
                .spawn(move || sched.worker_loop(index))
                .expect("spawn worker thread");
            wake.push(handle.thread().clone());
            handles.push(handle);
        }
        *scheduler.inner.wake.lock().unwrap() = wake;
        *scheduler.inner.join_handles.lock().unwrap() = handles;
        scheduler
    }

    /// Workers = available parallelism (at least 1).
    pub fn new_default() -> Self {
        let n = thread::available_parallelism()
            .map(|v| v.get())
            .unwrap_or(1);
        Self::new(n)
    }

    pub fn worker_count(&self) -> usize {
        self.inner.workers.len()
    }

    pub fn stats(&self) -> SchedulerStats {
        SchedulerStats {
            submitted: self.inner.submitted.load(Ordering::Relaxed),
            completed: self.inner.completed.load(Ordering::Relaxed),
            panicked: self.inner.panicked.load(Ordering::Relaxed),
            stolen: self.inner.stolen.load(Ordering::Relaxed),
            worker_count: self.worker_count(),
        }
    }

    /// Index of the worker this thread belongs to, if it is one of
    /// this scheduler's workers.
    pub fn current_worker(&self) -> Option<usize> {
        CURRENT_WORKER.with(|c| match c.get() {
            Some((id, idx)) if id == self.inner.id => Some(idx),
            _ => None,
        })
    }

    pub fn is_main_thread(&self) -> bool {
        thread::current().id() == self.inner.main_thread
    }

    /// Submit a task. From a worker it lands on that worker's deque
    /// (stealable); from elsewhere it lands on the injector queue.
    pub fn submit<F>(&self, priority: Priority, f: F) -> TaskHandle
    where
        F: FnOnce() + Send + 'static,
    {
        self.assert_running();
        self.enqueue(priority, None, f)
    }

    /// Submit a task that may only run on the pinned thread. Pinned
    /// tasks are never stolen. `Pin::Main` tasks run only when the
    /// main thread pumps (`run_pinned_main`) or helps in `wait`.
    pub fn submit_pinned<F>(&self, pin: Pin, priority: Priority, f: F) -> TaskHandle
    where
        F: FnOnce() + Send + 'static,
    {
        self.assert_running();
        self.enqueue(priority, Some(pin), f)
    }

    /// Submit a task that becomes runnable only after every handle in
    /// `deps` completes. A panicked dependency still releases it.
    pub fn submit_after<F>(&self, deps: &[TaskHandle], priority: Priority, f: F) -> TaskHandle
    where
        F: FnOnce() + Send + 'static,
    {
        self.assert_running();
        let pending: Vec<Arc<Completion>> = deps
            .iter()
            .map(|d| d.completion.clone())
            .filter(|c| !c.is_done())
            .collect();
        if pending.is_empty() {
            return self.enqueue(priority, None, f);
        }
        let completion = Arc::new(Completion::new());
        let handle = TaskHandle {
            completion: completion.clone(),
            scheduler: self.clone(),
        };
        let remaining = Arc::new(AtomicUsize::new(pending.len()));
        let job: Arc<Mutex<Option<Job>>> = Arc::new(Mutex::new(Some(Box::new(f))));
        for dep in pending {
            let remaining = remaining.clone();
            let job = job.clone();
            let scheduler = self.clone();
            let completion = completion.clone();
            dep.on_complete(Box::new(move || {
                if remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                    let f = job.lock().unwrap().take().expect("job present");
                    scheduler.enqueue_wrapped(priority, None, f, completion);
                }
            }));
        }
        handle
    }

    /// Run queued `Pin::Main` tasks on the calling thread until the
    /// main queue is empty (tasks submitted by those tasks included).
    /// Returns how many ran. Intended for the creating thread, once
    /// per frame; calling it elsewhere runs them there instead.
    pub fn run_pinned_main(&self) -> usize {
        let mut ran = 0;
        loop {
            let job = self.inner.main_queue.lock().unwrap().pop_owner();
            match job {
                Some(job) => {
                    run_job(job);
                    ran += 1;
                }
                None => return ran,
            }
        }
    }

    pub fn pending_main(&self) -> usize {
        self.inner.main_queue.lock().unwrap().len()
    }

    /// Parallel loop over `range`, split into chunks of `chunk_size`
    /// (0 = auto: roughly 4 chunks per worker). The calling thread
    /// helps while waiting. Chunk execution order is unspecified;
    /// use `parallel_reduce` when the result must be deterministic.
    pub fn parallel_for<F>(
        &self,
        range: Range<usize>,
        chunk_size: usize,
        priority: Priority,
        f: F,
    ) -> Result<(), TaskPanicked>
    where
        F: Fn(usize) + Send + Sync + 'static,
    {
        let chunks = chunk_ranges(&range, chunk_size, self.worker_count());
        let f = Arc::new(f);
        let handles: Vec<TaskHandle> = chunks
            .into_iter()
            .map(|chunk| {
                let f = f.clone();
                self.submit(priority, move || {
                    for i in chunk {
                        f(i);
                    }
                })
            })
            .collect();
        let mut result = Ok(());
        for h in &handles {
            if h.wait().is_err() {
                result = Err(TaskPanicked);
            }
        }
        result
    }

    /// Deterministic parallel reduction: the range is split into
    /// fixed chunks, each chunk is folded independently, and chunk
    /// results are combined **in chunk order** on the calling
    /// thread. The result is therefore identical run-to-run and
    /// worker-count-to-worker-count for a fixed `chunk_size`,
    /// regardless of scheduling (given pure `map`/`combine`).
    pub fn parallel_reduce<T, M, C>(
        &self,
        range: Range<usize>,
        chunk_size: usize,
        priority: Priority,
        identity: impl Fn() -> T + Send + Sync + 'static,
        map: M,
        combine: C,
    ) -> Result<T, TaskPanicked>
    where
        T: Send + 'static,
        M: Fn(usize) -> T + Send + Sync + 'static,
        C: Fn(T, T) -> T + Send + Sync + 'static,
    {
        let chunks = chunk_ranges(&range, chunk_size, self.worker_count());
        let identity = Arc::new(identity);
        let map = Arc::new(map);
        let combine = Arc::new(combine);
        let slots: Vec<Arc<Mutex<Option<T>>>> =
            chunks.iter().map(|_| Arc::new(Mutex::new(None))).collect();
        let handles: Vec<TaskHandle> = chunks
            .into_iter()
            .zip(slots.iter())
            .map(|(chunk, slot)| {
                let identity = identity.clone();
                let map = map.clone();
                let combine = combine.clone();
                let slot = slot.clone();
                self.submit(priority, move || {
                    let mut acc = identity();
                    for i in chunk {
                        acc = combine(acc, map(i));
                    }
                    *slot.lock().unwrap() = Some(acc);
                })
            })
            .collect();
        let mut result = Ok(());
        for h in &handles {
            if h.wait().is_err() {
                result = Err(TaskPanicked);
            }
        }
        result?;
        let mut acc = identity();
        for slot in slots {
            let v = slot
                .lock()
                .unwrap()
                .take()
                .expect("chunk result present");
            acc = combine(acc, v);
        }
        Ok(acc)
    }

    /// Stop the workers after queued work drains, and join them.
    /// Idempotent. Main-pinned tasks still queued are dropped, so
    /// pump them first. Submitting after shutdown panics.
    pub fn shutdown(&self) {
        if self.inner.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        self.wake_all();
        if self.current_worker().is_some() {
            // Cannot join ourselves; workers exit once drained and
            // their handles detach.
            return;
        }
        let handles = std::mem::take(&mut *self.inner.join_handles.lock().unwrap());
        for h in handles {
            let _ = h.join();
        }
    }

    pub fn is_shutdown(&self) -> bool {
        self.inner.shutdown.load(Ordering::Acquire)
    }

    // ---- internals -------------------------------------------------

    fn assert_running(&self) {
        assert!(
            !self.is_shutdown(),
            "tork_tasks: submit after shutdown"
        );
    }

    pub(crate) fn enqueue<F>(&self, priority: Priority, pin: Option<Pin>, f: F) -> TaskHandle
    where
        F: FnOnce() + Send + 'static,
    {
        let completion = Arc::new(Completion::new());
        let handle = TaskHandle {
            completion: completion.clone(),
            scheduler: self.clone(),
        };
        self.enqueue_wrapped(priority, pin, Box::new(f), completion);
        handle
    }

    pub(crate) fn enqueue_wrapped(
        &self,
        priority: Priority,
        pin: Option<Pin>,
        f: Job,
        completion: Arc<Completion>,
    ) {
        let inner = self.inner.clone();
        let job: Job = Box::new(move || {
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err();
            if panicked {
                inner.panicked.fetch_add(1, Ordering::Relaxed);
            }
            inner.completed.fetch_add(1, Ordering::Relaxed);
            completion.complete(panicked);
        });
        self.inner.submitted.fetch_add(1, Ordering::Relaxed);
        match pin {
            Some(Pin::Main) => {
                self.inner.main_queue.lock().unwrap().push(priority, job);
            }
            Some(Pin::Worker(index)) => {
                let index = index.min(self.worker_count() - 1);
                self.inner.workers[index]
                    .pinned
                    .lock()
                    .unwrap()
                    .push(priority, job);
                self.wake_one();
            }
            None => {
                match self.current_worker() {
                    Some(index) => self.inner.workers[index]
                        .stealable
                        .lock()
                        .unwrap()
                        .push(priority, job),
                    None => self.inner.injector.lock().unwrap().push(priority, job),
                }
                self.wake_one();
            }
        }
    }

    fn wake_one(&self) {
        let wake = self.inner.wake.lock().unwrap();
        if wake.is_empty() {
            return;
        }
        let i = self.inner.wake_cursor.fetch_add(1, Ordering::Relaxed) % wake.len();
        wake[i].unpark();
    }

    fn wake_all(&self) {
        for t in self.inner.wake.lock().unwrap().iter() {
            t.unpark();
        }
    }

    fn worker_loop(&self, index: usize) {
        CURRENT_WORKER.with(|c| c.set(Some((self.inner.id, index))));
        loop {
            match self.take_work(index) {
                Some(job) => run_job(job),
                None => {
                    if self.is_shutdown() {
                        break;
                    }
                    thread::park_timeout(Duration::from_millis(2));
                }
            }
        }
        CURRENT_WORKER.with(|c| c.set(None));
    }

    /// Highest-priority available job for worker `index`, scanning
    /// priority slots outermost: own pinned, own stealable, injector,
    /// then steal from other workers (rotating start).
    fn take_work(&self, index: usize) -> Option<Job> {
        let inner = &self.inner;
        for slot in 0..Priority::COUNT {
            if let Some(job) = inner.workers[index]
                .pinned
                .lock()
                .unwrap()
                .pop_owner_at(slot)
            {
                return Some(job);
            }
            if let Some(job) = inner.workers[index]
                .stealable
                .lock()
                .unwrap()
                .pop_owner_at(slot)
            {
                return Some(job);
            }
            if let Some(job) = inner.injector.lock().unwrap().pop_thief_at(slot) {
                return Some(job);
            }
            let n = inner.workers.len();
            for offset in 1..n {
                let victim = (index + offset) % n;
                if let Some(job) = inner.workers[victim]
                    .stealable
                    .lock()
                    .unwrap()
                    .pop_thief_at(slot)
                {
                    inner.stolen.fetch_add(1, Ordering::Relaxed);
                    return Some(job);
                }
            }
        }
        None
    }

    /// Execute one queued job on the calling thread, if any is
    /// reachable by it. Used by helping waits.
    pub(crate) fn help_once(&self) -> bool {
        if self.is_main_thread() {
            let job = self.inner.main_queue.lock().unwrap().pop_owner();
            if let Some(job) = job {
                run_job(job);
                return true;
            }
        }
        let job = match self.current_worker() {
            Some(index) => self.take_work(index),
            None => {
                // External helper: injector first, then steal anywhere.
                let mut found = None;
                for slot in 0..Priority::COUNT {
                    if let Some(job) = self.inner.injector.lock().unwrap().pop_thief_at(slot) {
                        found = Some(job);
                        break;
                    }
                    for w in &self.inner.workers {
                        if let Some(job) = w.stealable.lock().unwrap().pop_thief_at(slot) {
                            self.inner.stolen.fetch_add(1, Ordering::Relaxed);
                            found = Some(job);
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
                found
            }
        };
        match job {
            Some(job) => {
                run_job(job);
                true
            }
            None => false,
        }
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if self.counted
            && self.inner.handle_count.fetch_sub(1, Ordering::AcqRel) == 1
        {
            self.shutdown();
        }
    }
}

fn run_job(job: Job) {
    // Jobs already catch their own panics in enqueue_wrapped; this is
    // a belt-and-braces guard so a worker can never die.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
}

fn chunk_ranges(range: &Range<usize>, chunk_size: usize, workers: usize) -> Vec<Range<usize>> {
    let len = range.end.saturating_sub(range.start);
    if len == 0 {
        return Vec::new();
    }
    let chunk = if chunk_size == 0 {
        (len / (workers * 4)).max(1)
    } else {
        chunk_size
    };
    let mut out = Vec::new();
    let mut start = range.start;
    while start < range.end {
        let end = (start + chunk).min(range.end);
        out.push(start..end);
        start = end;
    }
    out
}
