# tork_synth — procedural synth (own Rust implementation)

SoLoud/libpd-inspired concept, own code: oscillators
(sine/square/saw/triangle/noise), ADSR envelopes, RBJ biquad
lowpass, feedback delay, voice pool, block rendering with soft
clipping. No upstream code copied. This crate is the
always-available runtime-tier synth for UI sounds and
procedural ambience.

## Native paths (opt-in)

- `libpd-ffi`: Pure Data patches via libpd (**0.16.1**,
 BSD-3-Clause, verified at the pin). libpd is a
 process-global singleton upstream; one patch renders through
 the shared instance.
- `soloud-ffi`: sample playback/mixing via SoLoud (pinned
 commit `e82fd32c1f62183922f08c14c814a02b58db1873`,
 zlib/libpng, verified) on its null driver; the
 engine pulls mixed samples, no device backend is linked.

Build both from the pinned sources exactly as
`.github/workflows/native-synth.yml` does (ubuntu-24.04,
link-tested there), then:

 TORK_LIBPD_LIB_DIR=<dir> TORK_SOLOUD_LIB_DIR=<dir> \
 cargo test --features libpd-ffi,soloud-ffi

Without the features the FFI entry points return a typed
`Queued` error.

Tests: 7 pass (`cargo test --release`).
Bench: `cargo run --release --example bench`.

## Faust ambience

`faust_ambient` — procedural leaves/water ambience authored
as own MIT Faust DSP (`dsp/*.dsp`), compiled at build time
to checked-in Rust (`src/faust_generated/`); runtime is just
the generated sample loop. Regenerate with
`tools/faust_codegen.sh` or `--features faust-codegen`
(never default). Licence position and limits:
`docs/atmosphere-flora-audio-upscale.md`. Tests: `tests/faust_ambient.rs` (3).
