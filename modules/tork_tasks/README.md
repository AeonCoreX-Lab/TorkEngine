# tork_tasks — task scheduler (Rust)

Own implementation of the enkiTS-style task scheduler design
(per-thread deques, work stealing, pinned tasks, helping waits).
Licence note: enkiTS is zlib-licensed (verified in the engine
registry). No enkiTS code was copied or ported; only the design
ideas are reimplemented here from scratch, under MIT.

## What it does

- **Thread pool with per-worker priority deques.** Tasks submitted
  by a worker land on its own deque (owner pops newest-first);
  idle workers steal oldest-first from other workers. Tasks from
  outside land on a global injector queue.
- **Priorities** (`Low`/`Normal`/`High`/`Critical`), scanned
  across queues, strict within each queue. Running tasks are
  never preempted.
- **Pinned tasks.** `Pin::Main` runs only on the scheduler's
  creating thread, when it pumps `run_pinned_main()` (once per
  frame) or helps inside `wait()`. `Pin::Worker(i)` runs only on
  that worker. Pinned tasks are never stolen.
- **Task graphs.** `TaskGraph` nodes + `depends_on` edges,
  cycle-checked at submit (nothing runs if cyclic). A panicked
  node still releases its dependents. `submit_after(&[handles])`
  covers ad-hoc dependencies.
- **Helping waits.** `TaskHandle::wait()` executes queued work
  while waiting, so nested submit-and-wait is deadlock-free on
  even a single worker (tested).
- **`parallel_for` / `parallel_reduce`.** The reduce folds fixed
  chunks and combines them in chunk order, so the result is
  bit-identical across worker counts and runs for a fixed chunk
  size — proven with a non-associative `f64` sum.
- **Panic containment.** Task panics are caught at the worker
  boundary, reported via the handle, and never kill a worker.
- **Stats**: submitted / completed / panicked / stolen.

## Tests (13, all passing)

2,000-task completion + stats, gated priority ordering,
main-pinned tasks waiting for the pump and running on the main
thread in priority order, worker-pinned tasks not stolen while
their worker is blocked, stealing actually happening (idle worker
takes children from a busy worker's deque), graph dependency
order (diamond), cycle rejection with nothing running,
`submit_after` ordering, nested submit-and-wait on one worker,
panic capture + dependent release, `parallel_for` exactly-once
coverage, deterministic `parallel_reduce` across 1/2/4 workers,
submit-after-shutdown panics.

## Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs, 4 workers)

`cargo run --release --example bench` (numbers vary run to run on
the shared VM; ranges over repeated runs):

- 100k trivial tasks submit+run: ~0.24–0.38 s (~260–410k tasks/s)
- `parallel_reduce` over 10M `u64`: ~8–9 ms
- 1,002-node graph (root → 1,000 leaves → join): ~2–3 ms

## Honest limits

- Deques are mutex-protected, not lock-free Chase–Lev —
  "work-stealing-ish". Fine at engine task granularity; not a
  hard-real-time or micro-task scheduler.
- No cancellation, no fibres/coroutines, no NUMA or thread
  affinity control, no priority inheritance.
- Waiting on a task pinned to another thread that never pumps
  blocks; helping only covers work reachable by the waiting
  thread.
- Shutdown drains queued worker tasks; main-pinned tasks still
  queued at shutdown are dropped — pump them first.
