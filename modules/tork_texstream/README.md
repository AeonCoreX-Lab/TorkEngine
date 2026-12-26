# tork_texstream — async texture mip streaming manager

The planning and state layer of texture streaming: which mip of which
texture should be resident, what to load next, and what to evict when
the VRAM budget runs out.

Pure Rust, zero dependencies, edition 2021. Modular: one file per
concern under `src/`.

## What works today

| Area | Module | Coverage |
|---|---|---|
| Registry & sizing | `texture` | Descriptors (dimensions, format, layers, world size, pinned), exact mip dimensions/bytes with 4×4 block rounding for BC/ASTC/ETC2, chain and tail sizes |
| Desired mip | `mip` | From camera distance (one mip per distance doubling past a base, scaled by the texture's world size) and/or screen coverage (`log2(1/√c)`), finer estimate wins, quality bias + minimum-level cap, clamped to the chain |
| Residency & budget | `manager` | Coarsest mip anchored resident at registration, VRAM budget enforced on update/completion/budget-change, LRU eviction preferring mips finer than desired, pinned textures and anchors never evicted, un-evictable overage reported |
| Async requests | `manager`, `request` | Missing tail mips enqueued coarsest-first, deduplicated with priority upgrade, priority from screen coverage → distance → level, `poll_requests` item/byte caps, in-flight tracking, success/failure completion, cancel-queued |
| Stats & events | `manager` | Resident bytes/mips, queued/in-flight, completed/failed, evictions/bytes evicted, textures at desired quality; completion events drained by polling |

## Honest limits

- **No IO, no GPU, no threads.** This is a state machine and planner.
  The caller drains requests, loads/decompresses/uploads the bytes,
  and reports completion. Residency is the manager's *model* of what
  the caller uploaded — if the caller uploads outside `mark_resident`
  / completion reporting, the model and reality diverge.
- The desired-mip model is a documented heuristic, not a projection
  solve: it has no FOV, viewport resolution, anisotropic footprint or
  per-material texel-density input beyond world size and coverage.
  Tune `MipPolicy` per platform; expect to.
- Eviction candidate search is O(textures × levels) per evicted mip —
  fine at streaming-registry scale, not designed for 100k textures
  without an indexed LRU.
- One budget pool for everything; no per-category sub-budgets
  (characters vs terrain vs UI) and no hysteresis band, so a texture
  oscillating at a mip boundary can thrash requests — the caller
  should smooth observations if that shows up.
- Completion "callbacks" are a polled event queue by design (no
  re-entrancy into user code from inside the manager).

## Licence

TorkEngine's own code here is MIT (see repo `LICENSE.md`).
