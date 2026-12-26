# tork_compress — zstd + LZ4 compression for TorkEngine (Rust)

One unified API over two codecs: **zstd** for ratio (save data, asset
packs) and **LZ4** for speed (per-frame/streaming data). Every layer
carries CRC-32 integrity checks, so corruption is always detected and
reported as an error, never decoded into wrong bytes.

```rust
use tork_compress::{compress, decompress, Codec, Options};

let blob = compress(data, Options::balanced(Codec::Zstd))?; // self-describing
let back = decompress(&blob)?;                              // CRC-verified
```

## What's here

- **One-shot blobs** (`compress`/`decompress`): 18-byte header
  (magic `TKC1`, codec tag, level, original length, CRC-32 of the
  original) + payload. `compress_raw`/`decompress_raw` skip the header
  for callers storing codec/length themselves.
- **Levels**: zstd 1–22 (presets `fast` 1, `balanced` 3, `max` 19);
  LZ4 levels validated 0–12. Honest note: `lz4_flex` block compression
  has a single mode, so the LZ4 level is recorded/validated but does
  not change the output.
- **Streaming chunk API** (`ChunkCompressor`/`ChunkDecompressor`):
  length-prefixed independent frames (64 KiB input chunks by default,
  configurable), arbitrarily split input on both sides, bounded
  buffering. Independent frames mean a corrupt frame is reported and
  the stream can resync at the next frame; the trade-off is a slightly
  worse ratio than one giant frame.
- **Save-pack container** (`PackBuilder`/`Pack`): magic `TORKPACK`,
  version, named entries (each with codec, level, original/stored
  length, per-entry CRC-32, payload), trailer CRC-32 over the whole
  container. Entry names are `/`-separated relative paths; absolute
  names and `..` are rejected so packs unpack safely. `Pack::parse`
  validates structure + trailer, `get(name)` decompresses and
  CRC-checks one entry, `verify()` checks all.
- Own CRC-32 (IEEE) implementation; known-vector tested
  (`"123456789"` → `0xCBF43926`).

## Bench (1 MiB mixed records + random blocks, 2026-12-26)

`cargo run --release --example bench`, best of 5 runs (max level: 1):

```text
codec=zstd level=1   out=151493 ratio=0.144 compress=173.0 MiB/s decompress=196.8 MiB/s
codec=zstd level=3   out=147021 ratio=0.140 compress=162.1 MiB/s decompress=197.7 MiB/s
codec=zstd level=19  out=142938 ratio=0.136 compress=  0.8 MiB/s decompress=166.6 MiB/s
codec=lz4  level=0   out=244908 ratio=0.234 compress=184.9 MiB/s decompress=205.7 MiB/s
```

zstd `balanced` is the default for saves/packs; level 19 is offline
packing only. LZ4 wins on compress speed, loses clearly on ratio.

## Tests

10 integration tests (`tests/compress.rs`): roundtrip both codecs ×
all presets × sizes 0 B–256 KiB, zstd-vs-LZ4 ratio, invalid levels,
corrupt blob (payload flip, CRC flip, bad magic, truncation),
streaming roundtrip with awkward 7/13-byte splits, truncated/corrupt
stream frames, save-pack roundtrip, bad/duplicate entry names,
save-pack corruption, CRC known vector.

## Licences

This module: MIT (AeonCoreX). Dependencies: `zstd` crate
MIT/Apache-2.0, bundling the zstd C library (**BSD-3-Clause**);
`lz4_flex` MIT/Apache-2.0, pure Rust. No other dependencies.
