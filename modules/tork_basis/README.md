# tork_basis — KTX2 / Basis Universal texture container core (Rust)

The engine-side container and planning layer for Basis Universal
textures. One intermediate encoding (ETC1S for small files, UASTC
for high quality) ships inside a KTX2 container and is transcoded
at load time into whatever block format the GPU supports — ASTC on
mobile, BC7 on desktop, ETC2 as the OpenGL ES 3.0 baseline, RGBA32
as the universal fallback.

Pure Rust, zero dependencies in the default build. Modular: one
file per concern under `src/`, no monolith.

## What works today

| Area | Module | Coverage |
|---|---|---|
| KTX2 container | `ktx2`, `header` | Parse/write whole files: 12-byte identifier, 80-byte header+index, level index, canonical section order, smallest-level-first storage, `mipPadding` alignment |
| Validation | `ktx2` | Section bounds + pairwise overlap, DFD/KVD/SGD offset checks, level-length rules per supercompression scheme, cubemap/array/level-count field rules, payload-story consistency (DFD model vs scheme vs `vkFormat`) |
| DFD | `dfd` | Basic descriptor block parse/write, ETC1S (model 163) / UASTC (166) / RGBA8 builders, alpha + sRGB detection, block geometry |
| KVD | `kvd` | Key/value parse/write with 4-byte value padding, insert-or-replace |
| SGD | `sgd` | BasisLZ global data structure: endpoint/selector counts, image descriptors, blob accounting, slice-bounds validation (codebooks kept opaque) |
| Payload detection | `ktx2::payload_kind` | ETC1S vs UASTC vs UASTC+Zstd/zlib vs plain, from DFD + scheme — never from the file extension |
| Mip sizing | `mip`, `format` | Level dimensions, full-chain length, per-level/chain byte sizes with block rounding, layers/faces/depth |
| Transcode planning | `transcode` | Per-device target ladder ASTC 4x4 → BC7 → ETC2 → BC3/BC1 (legacy BC) → RGBA32, alpha never dropped, output sizes + VkFormat, platform presets |
| Atlas packing | `atlas` | Shelf + skyline packers, multi-page, padding gutter, mip-bleed gutter sizing, UV rects, occupancy |
| Mip streaming | `streaming` | `TorkMipStreaming` hint metadata in KVD (resident tail, priority, texel density, evictable), budget-aware fetch planning smallest-first with file byte ranges, screen-size LOD selection |

## Honest limits — the native codec is queued

**This crate does not encode or transcode Basis data.** No Basis
Universal codec code is copied, vendored or reimplemented here.
The actual ETC1S/UASTC encoder (cook time) and transcoder (load
time) live in the native Basis Universal library, and binding it
is **queued** behind the `basis-ffi` Cargo feature:

- `src/basis_ffi.rs` declares the planned API surface
  (`encode_rgba8`, `transcode_level`, `codec_status`); every entry
  point returns `BasisError::CodecQueued` today.
- When it lands it will mirror `tork_import`'s Assimp backend: a
  pinned upstream release built out-of-tree, `BASIS_LIB_DIR`
  pointing at the static library, a `build.rs` link step, thin
  `extern "C"` wrappers.
- Until then, cooked `.ktx2` files come from external Basis tools,
  and this crate handles everything around the codec: container,
  validation, target selection, sizing, atlas and streaming plans.

Other limits: Zstd/zlib supercompression is recognised and sized
but not inflated here (that is `tork_compress` territory / the
transcoder's job); SGD codebooks are structurally validated, not
decoded; the GPU format table covers the transcode ladder formats,
not all of VkFormat; atlas packing is single-threaded and rects
are not rotated.

Measured note: on a height-sorted 1000-item batch the shelf packer
beats skyline on occupancy and speed (see bench). Skyline is kept
for arrival-order packing where sorting is not possible.

## Licence

TorkEngine's own code here is MIT (see repo `LICENSE.md`).

Basis Universal is **Apache-2.0** (Binomial LLC) — verified in the
TorkEngine licence registry (`docs/licence-audit.md`). No Basis
source is included in this crate today; when the queued FFI binding
ships a binary that links the native library, the Apache-2.0
licence text and NOTICE must ship with it.

Format references: Khronos KTX 2.0 specification
(https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html) —
identifier, header/index layout, supercompression schemes
(0 none, 1 BasisLZ, 2 Zstandard, 3 zlib), DFD colour models
(ETC1S 163, UASTC 166), smallest-first level storage.

## Build / test / bench

```sh
cargo test --release
cargo test --release --features basis-ffi   # queued API surface
cargo run --release --example bench
```
