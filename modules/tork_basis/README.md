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

## Native codec (`basis-ffi` feature)

With the `basis-ffi` feature, `encode_rgba8` and
`transcode_level` call the real Basis Universal codec through
our bridge (`native/tork_basis_bridge.cpp`) over the upstream
pure C API (`bu_*` encoder / `bt_*` transcoder in
`encoder/basisu_wasm_api.h` / `basisu_wasm_transcoder_api.h`).
No Basis codec code is copied, vendored or reimplemented here.
Without the feature, entry points return
`BasisError::CodecQueued` and `codec_status()` is `Queued` —
explicit, never a fake encoder.

- **Pin: tag `v2_50`** of
  <https://github.com/BinomialLLC/basis_universal>, licence
  verified 2026-12-26 from the upstream `LICENSE` (Apache-2.0,
  Binomial LLC). The CI workflow re-verifies it at the pin.
- `build.rs` compiles the bridge and links
  `libbasisu_wasm_api.a` + `libbasisu_encoder.a` from
  `$TORK_BASIS_LIB_DIR`, headers from `$TORK_BASIS_INCLUDE_DIR`
  (pinned source root). Missing env vars fail loudly.
- Encode: ETC1S or UASTC LDR 4x4 into KTX2, sRGB flag and mip
  generation per request. Transcode targets: ASTC 4x4, BC7,
  BC3, BC1, ETC2 RGBA, RGBA32. `Etc2Rgb` has no transcoder
  target upstream and fails explicitly.

```sh
git clone --branch v2_50 --depth 1 https://github.com/BinomialLLC/basis_universal
cmake -S basis_universal -B basis-build -DCMAKE_BUILD_TYPE=Release \
  -DBASISU_EXAMPLES=OFF -DBASISU_OPENCL=OFF
cmake --build basis-build --target basisu_encoder
# pure C API objects, as upstream's example_capi builds them:
g++ -std=c++17 -O2 -fPIC -fno-strict-aliasing -Ibasis_universal \
  -c basis_universal/encoder/basisu_wasm_api.cpp \
     basis_universal/encoder/basisu_wasm_transcoder_api.cpp
ar rcs libbasisu_wasm_api.a basisu_wasm_api.o basisu_wasm_transcoder_api.o
export TORK_BASIS_LIB_DIR=$PWD   # plus libbasisu_encoder.a from basis-build
export TORK_BASIS_INCLUDE_DIR=$PWD/basis_universal
cargo test --features basis-ffi
```

CI proof: `.github/workflows/native-basis.yml` (manual
dispatch, pinned `ubuntu-24.04`) builds the codec from the
pinned tag and runs `tests/native_codec.rs`: ETC1S and UASTC
encode of a 64x64 image, parse-back through this crate's KTX2
layer, and transcode to RGBA32/BC7/ASTC with exact sizes.

Other limits: Zstd/zlib supercompression is recognised and
sized but not inflated here (that is `tork_compress` territory /
the transcoder's job); SGD codebooks are structurally validated,
not decoded; the GPU format table covers the transcode ladder
formats, not all of VkFormat; atlas packing is single-threaded
and rects are not rotated.

## Licence

TorkEngine's own code here is MIT (see repo `LICENSE.md`).

Basis Universal is **Apache-2.0** (Binomial LLC) — verified
2026-12-26 from the upstream `LICENSE` at tag `v2_50` and in the
TorkEngine licence registry (`docs/licence-audit.md`). No Basis
source is included in this crate; a binary that links the native
library must ship the Apache-2.0 licence text and NOTICE with it.

Format references: Khronos KTX 2.0 specification
(https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html) —
identifier, header/index layout, supercompression schemes
(0 none, 1 BasisLZ, 2 Zstandard, 3 zlib), DFD colour models
(ETC1S 163, UASTC 166), smallest-first level storage.

## Build / test / bench

```sh
cargo test --release
cargo test --release --features basis-ffi   # + native codec smoke (needs env above)
cargo run --release --example bench
```
