# tork_framegraph — data-driven render frame graph (Rust)

Passes declare only what they read and write; the graph derives
execution order, dead-pass culling, synchronisation barriers and
transient-memory aliasing. Own modular Rust implementation — design
ideas studied from O3DE's Atom pass system and Dagor's daFrameGraph
(see `docs/o3de-dagor-study.md`); no code copied from either.

## What is implemented

- **Resources** (`resource`): texture/buffer, byte size, and lifetime
  class — `Transient` (one frame, aliasable), `History` (temporal
  accumulation such as TAA/GI, never culled or aliased), `Imported`
  (swapchain/external, always live).
- **Passes** (`pass`): raster/compute/transfer, typed
  `Read`/`Write`/`ReadWrite` accesses, priority tie-breaking,
  enable/disable (quality tiers drop passes declaratively), and a
  side-effect flag for present/readback/debug work culling must keep.
- **Compilation** (`graph`): named validation errors (duplicate,
  unknown, unwritten transient read, cycle), transitive culling of
  passes nothing live consumes, RAW/WAW/WAR dependency scheduling
  (deterministic: priority, then declaration order), and barrier
  derivation — a barrier is emitted only where a hazardous access
  transition actually occurs.
- **Aliasing** (`alias`): live intervals from the schedule, greedy
  largest-first first-fit packing of non-overlapping transients into
  shared physical allocations, with naive vs aliased byte accounting.

```rust
use tork_framegraph::*;

let mut g = FrameGraph::new();
g.add_resource(ResourceDesc::transient_texture("depth", 8_000_000));
g.add_resource(ResourceDesc::imported_texture("swapchain", 8_000_000));
g.add_pass(PassDesc::new("depth_prepass", PassKind::Raster).write("depth"));
g.add_pass(PassDesc::new("forward", PassKind::Raster)
    .read("depth").write("swapchain"));
let compiled = g.compile().unwrap();
assert_eq!(compiled.order, ["depth_prepass", "forward"]);
```

## Tests

10 tests (`cargo test --release`): dependency order, culling vs
side effects, disabled passes, barrier placement, aliasing reuse,
overlap/history exclusion, named validation errors, priority
tie-breaking, determinism.

## Honest limits

CPU-side graph compiler only: it produces the schedule, barriers and
alias plan, but no RenderingDevice/GPU backend consumes it yet —
wiring it under the compositor effects is the next step. Authors
declare producers before consumers of the same resource (declaration
order resolves same-resource ordering). No async-compute queue
splitting, no subresource (mip/layer) tracking, no automatic
resolution scaling; aliasing is size-and-kind based, not
format/alignment aware yet.
