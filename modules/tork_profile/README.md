# tork_profile — Tracy-style profiler (Rust)

Own implementation of the Tracy-style instrumentation model: frame
markers, RAII scoped zones, named counters, a bounded ring-buffer
event log, and export to Chrome Trace JSON (`chrome://tracing` /
Perfetto). Zero dependencies by default.

The optional `tracy` Cargo feature additionally forwards zones,
frame marks and counters to a real Tracy server via the
`tracy-client` crate (0.18, its default features, which enable the
client). It is **off by default**. Verified 2026-12-26:
`cargo test --release --features tracy` compiles, links the C++
Tracy client, and passes. It was not verified against a live Tracy
server GUI — no server was run in this environment.

## Usage

```rust
use tork_profile::{profile_counter, profile_frame, profile_zone};

fn frame() {
    profile_frame!();
    {
        profile_zone!("physics");
        // ... work ...
    } // zone ends here, even on early return
    profile_counter!("draw_calls", 128.0);
}

// Dump a capture:
std::fs::write("trace.json",
    tork_profile::global().export_chrome_trace()).unwrap();
```

Or use an explicit `Profiler` instance (`profiler.zone("...")`,
`profiler.frame_mark()`, `profiler.counter(...)`) — instances are
independent, which is how the tests run. Note: with the `tracy`
feature on, *every* instance forwards to the one global Tracy
client, since Tracy itself is process-global.

Design points:

- Names are `&'static str`: no string allocation per zone, ever.
- The ring buffer is a hard memory bound (global default 65 536
  events). When full, the oldest event is overwritten and a drop
  counter increments — a long capture degrades to "most recent
  events", never to unbounded growth.
- Zones record nesting depth and a small integer thread id
  (assigned in first-use order), so multi-threaded captures stay
  readable in trace viewers.
- Counter samples are both events (for the trace) and aggregated
  stats (`last/min/max/mean/count` via `counter_stats`).
- `set_enabled(false)` makes zones/counters/frames no-ops;
  measured cost below.

## Tests (9, all passing, with and without `--features tracy`)

Zone duration + nesting depth/order, frame index + duration,
counter aggregation, ring-buffer overwrite + drop counting,
disabled-records-nothing, Chrome-trace shape + JSON escaping
(including NaN counters), distinct thread ids from 4 worker
threads, macros on the global profiler, frame index monotonic
across `clear()`.

## Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs)

`cargo run --release --example bench`, 2M iterations each:

- zone enabled (ring buffer wrapping, steady state): ~119 ns/op
- zone disabled: ~9 ns/op
- counter: ~113 ns/op
- frame_mark: ~65 ns/op
- 4 nested zones: ~495 ns/op (~124 ns per zone)
- export: 65 536 events → 6.5 MB JSON in ~37 ms

Zone cost is two clock reads plus a mutex lock and ring push.
That is fine for coarse zones (systems, phases); do not put zones
inside per-entity inner loops expecting Tracy-level overhead —
that is what the `tracy` feature is for.

## Honest limits

- Not a Tracy replacement: no sampling profiler, no GPU zones, no
  allocation tracking, no live server protocol of its own, no
  callstack capture.
- With the `tracy` feature, runtime `&'static str` zone names go
  through tracy-client's allocating `span_alloc` constructor (the
  allocation-free `span_location!` macro only accepts literals at
  the call site), so Tracy zones cost an allocation each. Counter
  plot names are leaked once per distinct name and cached.
- One mutex guards the event buffer: zones from many threads
  serialise on record. Fine at coarse granularity; a lock-free
  per-thread buffer is queued if profiling ever shows contention.
- Timestamps are nanoseconds since profiler creation
  (`std::time::Instant`), exported as microseconds per the Chrome
  trace format. No cross-process clock alignment.
- Export is a single JSON string built in memory; a full buffer is
  ~6.5 MB. No streaming writer yet.

Queued: per-thread lock-free buffers, streaming export, GPU zone
hooks once the renderer exposes timestamps.
