# tork_bridge — FFI batch bridge (Rust + C ABI)

Native backends (Bullet, PhysX, Steam Audio, SoLoud, libpd,...)
must not pay one FFI crossing per entity. `tork_bridge` is the
batching layer between TorkEngine systems and those backends: queue
whole system batches, then hand the entire frame over in **one
call**.

This is Roadmap Step A item 1 (FFI batch bridge). It is the
transport, not a backend — no physics or audio library is linked
here yet, and nothing in this crate claims a specific backend
integration works. That proof comes when the first backend consumes
it.

## What is implemented

- **Batched command buffer** (`src/buffer.rs`): producers append
 batch commands — `TransformBatch`, `SpawnBatch` (handles +
 archetype ids + initial transforms), `DespawnBatch`,
 `AudioEventBatch`, `BufferUploadBatch` (GPU buffer dirty-range
 uploads from the `tork_vram` BufferedVRAM mirror: records of
 `(buffer_id, dst_offset, src_offset, len)` over a byte arena)
 — each recorded as a small header
 `(kind, offset, count)` over contiguous arenas.
- **Contiguous transform packing** (`src/transform.rs`): position +
 quaternion (xyzw) + scale as one flat `f32` array, stride 10
 (`px py pz qx qy qz qw sx sy sz`), readable by a C/C++ backend as
 `const float*` with no per-entity struct chasing.
- **Generational handles** (`src/handle.rs`): index + generation,
 packed into one `u64` for the ABI. A despawned entity's slot is
 recycled with a bumped generation, so stale handles are detected
 instead of aliasing the new entity.
- **GPU upload contract** (`src/upload.rs`): `plan_upload`
  coalesces changed fixed-size records into dirty byte ranges
  for partial `buffer_update` uploads (gap merging, full-upload
  collapse past a dirty threshold). First consumer is the
  `tork_hiz` instance buffer (`gpu/tork_instancing_rd.gd`
  `update_instances`); the same coalescing rules are pinned by
  tests on both sides.
- **Ring buffer** (`src/ring.rs`): fixed-capacity FIFO, never
 reallocates; backs the submitted-frame history (last 128 frames)
 and is available for bounded producer/consumer queues.
- **Zero per-frame allocation**: arenas are preallocated
 (`BufferCapacities`), `clear`/submit keeps capacity, and the
 `try_push_*` Rust paths plus all C ABI pushes **refuse** a batch
 that would exceed preallocated capacity
 (`BridgeError::CapacityExceeded` / `TORK_BRIDGE_ERR_CAPACITY`)
 instead of allocating mid-frame. A test asserts arena capacities
 and the float arena pointer stay identical across 30 frames.
 Plain `push_*` variants grow when needed (amortised, then reused).
- **C ABI** (`src/ffi.rs`, header `include/tork_bridge.h`):
 `tork_bridge_create/destroy`, `tork_bridge_alloc_handle`,
 `free_handle`, `handle_is_alive`, `push_transforms`,
 `push_spawns`, `push_despawns`, `push_audio`, `push_uploads`
 (plus `tork_bridge_create_ex` for upload arena sizing), and the single
 crossing `tork_bridge_submit(bridge, callback, user_data)` whose
 callback receives a `TorkBatchView` of raw arena pointers.
 Null pointers and over-capacity batches return status codes;
 Rust panics are caught and reported as `TORK_BRIDGE_ERR_PANIC`
 rather than unwinding into C. The crate builds `rlib` +
 `staticlib` + `cdylib`.

## Rust usage

```rust
let mut bridge = Bridge::with_capacity(BufferCapacities::DEFAULT_FRAME, 8192);
let h = bridge.alloc_handle;
bridge.buffer_mut
.try_push_transform_batch(&[h], &[Transform::IDENTITY])?;
bridge.submit(|view| {
 for cmd in view.commands { /* walk batches */ }
});
```

## C usage

```c
TorkBridge *b = tork_bridge_create(8192, 1024, 1024, 512, 64);
tork_bridge_push_transforms(b, handles, floats, count); // copied in
tork_bridge_submit(b, backend_consume, backend_state); // one crossing
```

Pointers inside `TorkBatchView` are valid only during the callback.

## Tests and bench

- 12 integration tests (`tests/bridge.rs`): generational-handle
 staleness, packing layout/roundtrip, ring wrap/evict, all four
 batch kinds decoded in order, length-mismatch and capacity errors
 queue nothing, capacities/pointer flat across 30 frames, bounded
 frame history, buffer-upload batch decode/validation/C ABI
 roundtrip, and the C ABI end-to-end (exactly one callback per
 submit, stale-handle and null/capacity guards).
- The header + ABI were also verified from a real C program
 (gcc, linked against the built library): push transforms + audio,
 one submit callback, frame summary read back — passed.
- Bench (`examples/bench.rs`, release): 100,000 transforms packed
 and submitted per frame over 60 frames, consumer walking the
 packed array: **~1.6–4.9 ms/frame across runs on this shared-CPU
 VM (median ≈ 3.0 ms, ≈ 30 ns/transform)** — run-to-run variance
 is large here, so treat this as an order of magnitude, not a
 tuned number. The same 100k entities queued as 100k one-entity
 batches cost roughly 1–6.6× more in the same runs (and that
 contrast still excludes real per-call FFI crossing cost).

## Honest limits

- **No backend yet.** Bullet/PhysX/audio integration is queued
 work that will consume this bridge; until then the bridge is
 proven only against its own tests and the C smoke program.
- **Single-threaded by design** (fill → submit → reuse). Parallel
 producers need one bridge per thread or external synchronisation;
 there is no lock-free multi-producer path.
- **No validation of transform contents**: quaternion normalisation
 and finiteness are the producer's contract; NaNs are transported
 as-is.
- **Capacity is the caller's sizing problem**: undersized arenas
 make `try_push_*`/C pushes fail loudly (by design), oversized
 arenas waste memory. Size from measured frame data.
- Counts and offsets are `u32`; a single arena above ~4 billion
 elements is out of scope.
