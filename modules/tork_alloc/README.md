# tork_alloc — allocation toolkit (Rust)

Own Rust implementation for TorkEngine. Zero dependencies by default;
the one external allocator, mimalloc, is behind a non-default cargo
feature and is never installed unless a game opts in explicitly.

Modules:

- `arena` — bump-pointer arena. Allocations carve disjoint, aligned
  regions out of retained chunks; `reset()` / `rewind(mark)` reclaim
  everything at once. `alloc<T: Copy>`, `alloc_slice`, `alloc_str`,
  `alloc_filled`, `alloc_bytes` / `alloc_bytes_zeroed`, plus
  `ArenaStats` (used / reserved / chunks / peak). Values are never
  dropped, hence the `Copy` bound. `Send`, not `Sync` — one arena per
  thread.
- `pool` — `FixedPool<T>`: capacity reserved at construction, O(1)
  alloc/free via free-list, no heap traffic afterwards. Full pool
  returns `Err(value)` instead of growing. Ids are plain indices, so
  a stale id can name a reused slot — use `handle` when that matters.
- `handle` — `GenerationalAllocator<T>`: growable, handles carry a
  generation that bumps on `remove`, so a stale handle never resolves
  to a slot's next occupant. Handles pack to/from `u64` for FFI,
  saves and replication. A slot whose generation would wrap is
  retired permanently.
- `scratch` — `FrameScratch`: rotating per-frame arenas (2 =
  double-buffered, 3 for a lagging render thread). `begin_frame()`
  resets the arena coming back into use, so frame N data stays valid
  through frame N+1. After warmup a frame performs zero heap
  allocations through the scratch (tested: reserved bytes and chunk
  count stay flat over 100 frames). A thread-local instance is
  available via `scratch::begin_frame()` / `scratch::with_scratch()`.
- `stats` — `AllocStats` counters (counts, current/peak bytes),
  `Budget` (byte limit, reserve/release, denial counting, RAII
  `BudgetGuard`), `BudgetSet` (named categories, one-line report per
  category for debug overlays), and `TrackingAllocator<A>`, a
  counting wrapper usable as a `#[global_allocator]` around the
  system allocator or mimalloc.
- `global` — opt-in mimalloc global allocator (feature `mimalloc`,
  **off by default**). `TorkGlobalAlloc` forwards `GlobalAlloc` to
  mimalloc; a game installs it explicitly:

  ```toml
  # game Cargo.toml
  tork_alloc = { path = "modules/tork_alloc", features = ["mimalloc"] }
  ```

  ```rust
  tork_alloc::tork_global_allocator!();
  // or manually:
  // #[global_allocator]
  // static GLOBAL: tork_alloc::TorkGlobalAlloc = tork_alloc::TorkGlobalAlloc;
  ```

  Without the feature this module is empty and the crate builds with
  zero dependencies and no C compiler requirement.

## Licence

- This crate: MIT, © 2026 AeonCoreX (own implementation).
- mimalloc (only with the `mimalloc` feature): **MIT**. Verified
  2026-12-26 from primary sources: the `mimalloc` crate page on
  crates.io (https://crates.io/crates/mimalloc, version 3.7.3,
  published 2026-12-23; usage `mimalloc = "3"`,
  `use mimalloc::MiMalloc;`), the upstream repository
  https://github.com/microsoft/mimalloc (MIT License), and the
  downloaded crate manifests themselves — both `mimalloc` 3.7.3 and
  its `libmimalloc-sys` 3.7.3 dependency declare `license = "MIT"`.
  Version 3 of the crate is maintained in the mimalloc repository and
  succeeds the old 0.1 `mimalloc_rust` line. Keep mimalloc's copyright
  and licence notices when shipping a game built with the feature.

## Build, test, bench

```sh
cargo test --release                          # feature off: 14 tests + 2 doc-tests
cargo test --release --features mimalloc      # feature on:  16 tests + 2 doc-tests
cargo run --release --example bench
cargo run --release --features mimalloc --example bench
```

The feature-on build compiles mimalloc's C library, so it needs a C
compiler; the default build needs nothing beyond Rust.

## Measured performance (this machine, 2026-12-26)

`examples/bench.rs`, release build, best of two runs. The machine is
a shared-CPU VM (1.5 shared CPUs), so treat these as regression
tracking, not marketing numbers; run-to-run variance was visible
(e.g. system-allocator churn measured 32–45 ns/op across runs).

| Operation | System allocator | mimalloc installed |
|---|---|---|
| Arena alloc `u64` (reset every 10k) | 8.3 ns/op | 8.2 ns/op |
| `Box` alloc/free `u64` (baseline) | 19.6 ns/op | 8.8 ns/op |
| Pool alloc/free pair | 3.8 ns/op | 3.8 ns/op |
| Handle insert/remove pair | 6.4 ns/op | 6.3 ns/op |
| Scratch frame, 32 KiB filled | ~1.16 µs/frame | ~1.11 µs/frame |
| Global churn, 64 B `Vec` alloc/free | 32.3 ns/op | 16.1 ns/op |

Scratch reserved bytes stayed flat at 131,104 across 1,000 frames
after warmup — the zero-heap-alloc-per-frame property, measured, not
just asserted. Arena/pool/handle/scratch numbers barely move between
allocators, as expected: they exist precisely to avoid the global
allocator. The churn and `Box` rows are where mimalloc earns its
keep (~2× on this workload, this machine).

## Honest limits

- **Arena values are never dropped.** Only `Copy` types (and byte
  slices with unspecified contents after reset) are accepted; types
  owning resources belong in the pool/handle allocators or normal
  ownership. There is no per-allocation free — reset/rewind only.
- **Arena and scratch are single-threaded** (`Send`, not `Sync`).
  Cross-thread sharing needs one arena per thread or external
  locking; the thread-local scratch covers the common case.
- **Pool ids are not generational.** A stale `PoolId` can silently
  name a reused slot. That is the documented trade for the smallest
  possible pool; `GenerationalAllocator` is the safe default for
  long-lived references.
- **Budgets are accounting, not enforcement.** `Budget::try_reserve`
  denies and counts over-limit reservations, but nothing stops code
  that allocates without reserving. `TrackingAllocator` counts real
  heap traffic; wiring the two together per category is engine
  policy, not done here.
- **mimalloc is opt-in and unproven on target devices.** It is
  verified building and passing tests on Linux x86_64 only. Android
  (the phone target), Windows and BSD builds, binary-size cost, and
  interaction with Godot's own allocator in a GDExtension process are
  not yet verified — measure on a real phone before shipping a game
  with the feature on. Only one mimalloc may be linked per process.
- No `Allocator`-trait (allocator_api) integration yet; collections
  cannot allocate directly from an `Arena`/`FixedPool`. The arena API
  covers the scratch-data use case without it.
