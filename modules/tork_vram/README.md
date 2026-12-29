# tork_vram — BufferedVRAM ECS↔GPU mirror (Rust)

ECS component data the GPU consumes every frame (instance
transforms, skinning palettes, per-instance colours) mirrored
into GPU buffers with per-slot dirty-range tracking, so only
changed byte ranges upload — batched through the one FFI bridge
(`tork_bridge` `BufferUploadBatch`) into RenderingDevice
buffers. This is the data path GPU-driven culling / indirect
draw feeds from. Own implementation of the BufferedVRAM design
idea (RavEngine study); no external code copied, MIT.

## What it does

- **`BufferedMirror`** (`src/mirror.rs`): CPU staging buffer +
  double/triple-buffered GPU slot ring. Every slot keeps its
  own coalesced dirty-range set (`src/dirty.rs`): a change
  dirties the range in *every* slot, each frame uploads only
  what the slot being written is missing, and a slot skipped
  for several frames automatically accumulates everything it
  missed. Unchanged writes are byte-compared and dirty nothing.
- **Fence gating**: planning refuses with `VramError::SlotBusy`
  when the next slot's fence has not completed — the mirror
  never overwrites a buffer the GPU may still be reading.
  Triple buffering buys one extra frame of slack.
- **Budgeted upload plans**: `plan_upload(budget)` caps bytes
  per frame, splitting at element boundaries (never tearing an
  element); the remainder stays dirty and is reported as
  deferred. Plans are pure until `commit_plan` — a failed sink
  loses nothing.
- **Growth**: capacity doubles; each slot's next plan carries
  `realloc` with the new capacity and re-uploads the live range
  exactly once. `swap_remove`/`truncate` keep the buffer dense
  for indirect draw counts.
- **`EcsMirror`** (`src/ecs.rs`): syncs one `tork_ecs`
  component column into the mirror. Stable per-entity GPU slot,
  despawn swap-remove with mapping fixup, array-indexed
  entity→slot lookup (no hashing in the scan). Sync encodes
  every live entity per call (O(n) CPU) and byte-compares to
  find changes — the saving is upload bytes, stated plainly.
- **Sinks** (`src/sink.rs`): `queue_plan_to_bridge` packs a plan
  into a `tork_bridge` command buffer as one upload batch for
  the RenderingDevice consumer; `CpuSink` applies plans to byte
  buffers for byte-exact verification/readback in tests.
- **Stats**: measured uploaded bytes/copies, deferred bytes,
  reallocs, full uploads, slot-busy rejections.

## Frame flow

```rust
em.sync(&mut world)?;                       // ECS column -> staging
let plan = em.mirror_mut().plan_upload(Some(budget))?;
queue_plan_to_bridge(em.mirror(), &plan, bridge.buffer_mut(), true)?;
bridge.submit(|view| { /* consumer buffer_update per record */ });
em.mirror_mut().commit_plan(&plan)?;
// later, when the GPU fence retires:
em.mirror_mut().complete_fence(plan.fence);
```

## Tests (13, all passing)

Dirty-range coalescing/clipping/subtraction, layout validation,
only-changed-ranges upload (16 bytes for one moved element out
of 100), double-buffer `SlotBusy` until fence completion,
triple-buffer slack, budget deferral without element tearing,
growth realloc per slot, swap-remove/truncate consistency,
stale-plan rejection, bridge batch roundtrip, ECS
add/update/remove/respawn with slot-mapping verification,
despawn-all, and 120 frames of deterministic churn under triple
buffering + tight budget with byte-exact slot verification.

## Bench (this VM: AMD EPYC, 1.5 shared CPUs)

`cargo run --release --example bench` — 100,000 instances,
64-byte stride (mat4), double buffering:

- Full upload baseline: 6,400,000 bytes/frame.
- 1% moving/frame: **126,933 upload bytes/frame in ~1,000
  copies (50.4× less than full)**. It is ~2% of full, not 1%:
  each double-buffered slot lags two frames and uploads both
  frames' changes on its turn — correct per-slot accounting.
- CPU split: mutate 0.07 + ECS sync scan 2.33 + plan/queue
  0.03 ms/frame. The sync scan (encode + compare 100k
  instances) dominates; plan/queue is negligible after the
  dirty-range fast path.
- Static scene: 2.15 ms/frame sync scan, **0 upload bytes**.

Numbers vary on the shared VM; upload byte counts are exact.

## RenderingDevice consumer

`gpu/tork_vram_rd.gd` (`TorkVramRd`) is the executor half:
same staging / per-slot dirty-range / fence / budget / realloc
semantics against real RenderingDevice storage buffers
(`buffer_update` per copy), feeding
`gpu/tork_indirect_draw_rd.gd`, which draws the GPU-compacted
indirect commands with per-instance records fetched from the
committed slot buffer. The lavapipe self-test asserts fence
gating, budget deferral, growth realloc, a dirty-only 32-byte
update, byte-exact slot readback, and indirect-draw pixel
counts (visible cubes rasterise; disabled/culled do not); the
demo scene submits the draw into the scene colour/depth every
frame. Godot exposes no fence object, so completion there is
caller-reported (bounded-latency ring model on the main
device), matching this crate's contract.

## Honest limits

- **No GPU dispatch in this crate.** It is the staging /
  planning / transport layer; the RenderingDevice consumer
  above applies plans and owns the GPU buffers. Lavapipe
  proves wiring + byte/pixel parity, not frame cost: no
  frame-time, real-GPU or phone-FPS claim until measured on a
  real device.
- ECS sync is O(n) CPU per call by design (correctness
  baseline); tick-gated partial sync is future work for huge
  mostly-static populations.
- Single-threaded frame model (fill → plan → submit → commit),
  like the bridge. Parallel producers need external sync.
- Element encoding is the caller's stated layout
  (little-endian field packing); the mirror does not validate
  shader-side layout agreement.
