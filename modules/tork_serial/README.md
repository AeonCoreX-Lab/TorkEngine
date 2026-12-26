# tork_serial — entity-state serialisation for TorkEngine (Rust)

Zero-copy save/replication format for entity state (id, position,
rotation, health, name), chosen after a FlatBuffers vs Cap'n Proto
bench. **Shipped format: FlatBuffers.** The Cap'n Proto codec is
retained behind the `capnp-eval` feature for re-evaluation; it is
not part of the save format.

```rust
use tork_serial::{encode_save, EntityState, SaveData, SaveView};

let save = SaveData::new(42, vec![EntityState::new(1, "hero")]);
let bytes = encode_save(&save);
let view = SaveView::parse(&bytes)?;      // verified, zero-copy
assert_eq!(view.entity(0).unwrap().name(), "hero"); // borrowed, no alloc
```

## What's here

- `SaveData` / `EntityState` — plain owned types game code uses.
- `encode_save` (one-shot) and `Encoder` (reusable builder buffer
  for per-tick replication snapshots).
- `SaveView::parse` — checks the `TKSV` file identifier, runs the
  FlatBuffers verifier over the whole buffer, rejects newer schema
  versions, then hands out zero-copy `EntityView`s (names borrow
  from the input). Safe on untrusted/corrupt input: `Err`, never a
  panic or out-of-bounds read.
- `SaveView::parse_unchecked` (unsafe) — trusted-buffer path (own
  server, CRC-checked container) skipping verification.
- Schema: `schema/entity.fbs` (shipped) and `schema/entity.capnp`
  (evaluation). `health = 100.0` and empty names are elided on the
  wire and read back as defaults.
- `src/capnp_eval.rs` (`capnp-eval` feature): a real Cap'n Proto
  codec for the same data, used by the bench and one roundtrip test.

## Bench (2026-12-26, this machine, best of 7)

`cargo run --release --features capnp-eval --example bench`.
Same logical data both sides; checksums cross-checked. Encode uses
a reusable encoder on both sides (FlatBuffers builder reuse;
Cap'n Proto scratch-space allocator). Decode traverses every
entity's id/health/name.

```text
--- 100 entities ---
flatbuffers  bytes=  6888 (68.9/entity)  encode=  11.5 us  decode+traverse=22.8 us
flatbuffers  decode+traverse unchecked= 2.6 us
capnp        bytes=  6448 (64.5/entity)  encode=   2.0 us  decode+traverse= 2.6 us
capnp-packed bytes=  3673 (36.7/entity)  encode=   9.7 us
--- 10000 entities ---
flatbuffers  bytes=680088 (68.0/entity)  encode=1184.8 us  decode+traverse=2372.6 us
flatbuffers  decode+traverse unchecked=251.8 us
capnp        bytes=640048 (64.0/entity)  encode= 199.6 us  decode+traverse=243.0 us
capnp-packed bytes=444004 (44.4/entity)  encode=1133.4 us
single entity packet: flatbuffers=128 B, capnp=112 B, capnp-packed=50 B
```

Honest reading: **Cap'n Proto wins the bench** — ~6× faster encode,
~6% smaller, decode equal to FlatBuffers-unchecked (and ~10× faster
than FlatBuffers-verified, because it has no verification pass; its
reader bounds-checks pointers and enforces a traversal limit
instead). Packed encoding is much smaller again, but that is
compression — the fair comparison for saves is FlatBuffers inside
`tork_compress` (zstd), not measured here.

FlatBuffers was still chosen for the shipped format because:

1. **No compiler available for either** (`flatc` and `capnp` both
   absent from this environment, checked 2026-12-26; the `capnpc`
   build crate still needs the C++ `capnp` binary). Both codecs
   here are hand-written generated-equivalents, but FlatBuffers'
   uses only the runtime's public stable API, while Cap'n Proto's
   must use its doc-hidden `private` layout API plus a placeholder
   reflection (`Introspect`) impl. That is a real fragility risk
   for a long-lived save format.
2. **Untrusted saves**: built-in verifier + file identifier +
   version gate in one pass. Save-load verification of 10k entities
   costs ~2.4 ms once — irrelevant next to loading a level.
3. **Alignment**: FlatBuffers reads from any byte slice (network
   packet at any offset). Cap'n Proto messages must be 8-byte
   aligned or built with its `unaligned` feature.
4. **Ecosystem fit**: FlatBuffers is the game-industry standard;
   the Godot/C++ side can read the same saves with the official
   C++ runtime.

Revisit if replication encode profiling shows the ~1.2 ms/10k-entity
encode hurting (typical delta snapshots are far smaller: 100
entities encode in ~12 µs), or if a `capnp` compiler enters the
toolchain, which removes objection 1.

## Honest limits

- Accessors in `src/flat.rs` are hand-written to match what
  `flatc --rust` would generate for `schema/entity.fbs`; they have
  not been diffed against real flatc output (no flatc here). The
  wire format is standard FlatBuffers and roundtrip/corruption
  tested, but regenerate-and-diff when flatc is available.
- Same for `src/capnp_eval.rs` vs capnpc output, plus: its
  reflection impl is a placeholder (never used by encode/decode),
  and the `.capnp` file ID is invented, not `capnp id`-generated.
- Schema evolution is append-only: add table fields at the end,
  never reorder/reuse slots, bump `CURRENT_VERSION` on change.
  Readers reject newer versions rather than guessing.
- No integrity checksum in the format itself: a flipped float/name
  byte is undetectable (structural corruption is caught by the
  verifier). Wrap saves in `tork_compress`'s CRC'd pack container.
- Truncating only trailing alignment padding still parses —
  harmless, but another reason the container should carry length+CRC.
- One snapshot = one buffer; no delta encoding, no streaming.
  Delta replication is a layer above this, not in it.

## Tests

13 integration tests + 1 doctest with `--features capnp-eval`
(12 + 1 without): roundtrips (0–10k entities), defaults/empty
name, unicode names, zero-copy name pointer check, encoder reuse,
bad identifier, truncation, corruption sweep, newer-version
rejection, unchecked path, Cap'n Proto roundtrip + packed size.

## Licences (verified 2026-12-26 from crate metadata/sources)

This module: MIT (AeonCoreX). Dependencies: `flatbuffers` 26.12.11
**Apache-2.0** (crate metadata + Apache-2.0 source headers; the
crate ships no LICENSE file), with `bitflags` (MIT/Apache-2.0) and
build-only `rustc_version`/`semver` (MIT/Apache-2.0). Optional
`capnp` 0.28.8 **MIT** (crate metadata + bundled LICENSE,
Sandstorm Development Group), with `embedded-io` (MIT/Apache-2.0). Upstream projects: FlatBuffers
(Google) Apache-2.0; Cap'n Proto (Kenton Varda / Sandstorm) MIT.
