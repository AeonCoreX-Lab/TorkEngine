# tork_synth — procedural synth (own Rust implementation)

SoLoud/libpd-inspired concept, own code: oscillators
(sine/square/saw/triangle/noise), ADSR envelopes, RBJ biquad
lowpass, feedback delay, voice pool, block rendering with soft
clipping. No upstream code copied. libpd (BSD-3-Clause) and
SoLoud (zlib/libpng) FFI remain queued compile-time options in
the registry; this crate is the always-available runtime-tier
synth for UI sounds and procedural ambience.

Tests: 7 pass (`cargo test --release`).
Bench: `cargo run --release --example bench`.
