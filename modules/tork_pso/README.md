# tork_pso — PSO cache & shader pre-warming

The engine-side layer that decides which pipeline state objects (PSOs)
to compile, when, and what is already known — so shader compilation
hitches are paid during loading, not on the first frame that needs a
material.

Pure Rust, zero dependencies, edition 2021. Modular: one file per
concern under `src/`.

## What works today

| Area | Module | Coverage |
|---|---|---|
| Descriptor | `descriptor` | Shader ids (vertex/fragment/geometry/compute), blend, depth/stencil switch, raster state, colour + depth target formats, vertex buffer layouts, sample count; validation of internal consistency |
| Stable key | `descriptor`, `hash` | Canonical little-endian encoding → FNV-1a 64 + SplitMix finaliser. Same descriptor, same key on every platform/run; debug label excluded so renames never recompile |
| Cache | `cache` | Hit/miss/insert/eviction/collision stats + hit ratio, `get_or_compile` (compile callback runs once per miss), optional LRU capacity, manifest-seeded flagging |
| Pre-warm queue | `prewarm` | Priority (Critical→Low, FIFO within), dedup with priority upgrade, per-call budget of max items **and** max estimated ms — both hard limits, oversized items deferred and reported |
| Disk manifest | `manifest` | Versioned binary format (`TPS0`, v1), CRC-32 over the whole payload, stored-key verification, bounds-checked parsing, invalidation on engine **or** driver version change, cache seeding |

## RenderingDevice wiring

`gpu/tork_pso_rd.gd` is the GPU half: real compute-pipeline
creation on Godot's RenderingDevice, canonical descriptor keys
(name + shader + sorted defines), variant compilation via
injected `#define`s, pre-warm under hard item + measured-ms
budgets, manifest save/seed with engine+adapter stamp
invalidation, optional LRU capacity. Lavapipe self-test in the
gpu-shaders CI job (`CHUNK3_SELFTEST`). Graphics PSO creation
stays with Godot's material system.

## Honest limits

- **No GPU work happens in this crate.** It owns identity, caching
  policy, scheduling and persistence format; the RD layer above
  creates the real pipelines. The manifest here is bytes in /
  bytes out — file storage, atomic rename and fsync are the
  caller's job. Compile-time measurement is wall-clock around
  shader compile + pipeline creation; drivers that defer work to
  first dispatch can still hitch there.
- Shader ids are opaque `u64`s. The key is only as stable as the shader
  system's id assignment: same bytecode must keep the same id.
- The hash is FNV-1a, not cryptographic. The cache stores the full
  descriptor and verifies equality on lookup, so a collision costs a
  recompile, never a wrong pipeline.
- Compile-cost estimates are a heuristic (stages + targets +
  attributes) unless the caller supplies measured figures via
  `enqueue_with_estimate`. Budgets bound the *estimate*, so a driver
  that compiles slower than estimated can still exceed the frame slice.
- Single-threaded (`&mut self`); shard or mutex-wrap for multi-threaded
  renderers. Eviction is O(n) LRU scan, fine at PSO-cache scale
  (hundreds–thousands), not a general-purpose cache.
- The manifest records *which* pipelines existed, not driver cache
  blobs; the driver's own disk cache remains the driver's business.

## Licence

TorkEngine's own code here is MIT (see repo `LICENSE.md`).
