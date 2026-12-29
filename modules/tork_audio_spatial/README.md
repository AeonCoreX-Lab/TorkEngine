# tork_audio_spatial — spatial audio (Rust + opt-in Steam Audio)

Batched spatial audio for TorkEngine: one call per audio block
for all sources, never per-entity. Two backends behind the same
shape:

- **Pure-Rust reference model** (default, always built): distance
 attenuation, equal-power azimuth panning with head shadow and
 rear/elevation shaping, occlusion gain + muffling, 3-band air
 absorption, ITD (interaural delay) and doppler resampling.
 `Mixer::mix` renders interleaved stereo with per-slot filter /
 delay-line / gain-ramp state; `spatialize_batch` exposes raw
 per-source gains for meters, culling or an EQ bank.
- **Steam Audio** (cargo feature `steam-audio`, **opt-in, never
 default**): FFI to the Steam Audio C API — context, default
 HRTF, direct effect (distance/air/occlusion) and binaural
 effect — via `SteamAudio::process_batch`.

## Upstream pin and licence

- Steam Audio **v4.8.1**, commit
 `0da18255cca520771f363ee01f100572b39a308e`
 (https://github.com/ValveSoftware/steam-audio), verified in
 `docs/step-b-verification.md`.
- Licence: **Apache-2.0** for Valve's code. No trademark licence:
 factual attribution only, no implied endorsement.
- **IPP warning:** Valve's *prebuilt* `phonon` library statically
 contains Intel IPP under the Intel Simplified Software License
 (binary-only). Do not ship the prebuilt binary as a default.
 Build from the pinned source with IPP off (below) for a fully
 open-source build; upstream falls back to built-in vector math
 and PFFFT. If prebuilt binaries are ever used, ship upstream
 `LICENSE.md` + `core/THIRDPARTY.md` and mark the module
 non-open in the registry.
- This crate's own code is MIT (see `Cargo.toml`). FFI
 declarations in `src/ffi.rs` are signatures/layouts transcribed
 from `phonon.h` at the pin; no upstream code is copied.

## Building Steam Audio from source (IPP off)

Requirements: CMake ≥ 3.17, Python ≥ 3.4, platform toolchain.

```sh
git clone https://github.com/ValveSoftware/steam-audio.git
cd steam-audio
git checkout 0da18255cca520771f363ee01f100572b39a308e
cd core
python get_dependencies.py --platform linux # or windows/macos/android/ios
python build.py --minimal # disables IPP (+ Embree etc.)
```

`--minimal` is the baseline profile: it explicitly disables IPP,
Embree, Radeon Rays and TrueAudio Next. Equivalent manual CMake:
`-DSTEAMAUDIO_ENABLE_IPP=OFF` (note IPP defaults ON on
desktop; it auto-disables only if IPP is absent from `deps/`).

Then build this crate against the resulting library:

```sh
TORK_STEAM_AUDIO_LIB_DIR=/path/to/steam-audio/core/build/.../lib \
 cargo build --features steam-audio
```

`build.rs` fails loudly if the feature is on but
`TORK_STEAM_AUDIO_LIB_DIR` is unset, so a system `libphonon` can
never be linked silently. For a type-check-only pass, point it
at any existing directory and run `cargo check` (no linking).

## API sketch

```rust
use tork_audio_spatial::{Listener, Mixer, Source, SourceInput, Vec3};

let listener = Listener::default; // origin, facing -Z, +Y up
let mut mixer = Mixer::new(48_000.0);
let mono = vec![0.0f32; 480];
let inputs = [SourceInput {
 source: Source { position: Vec3::new(2.0, 0.0, -3.0), occlusion: 0.4,
..Source::default },
 mono: &mono,
}];
let mut out = vec![0.0f32; 960]; // interleaved stereo, added into
mixer.mix(&inputs, &listener, &mut out);
```

Conventions: right-handed, +Y up, listener faces −Z (Steam
Audio's `IPLCoordinateSpace3` ahead = local −z matches).
`SpatialGain::direction` is listener-space (x right, y up,
z behind), ready for the binaural effect.

## Lock-free snapshot (`snapshot`)

Game thread publishes an immutable listener+emitter snapshot;
audio thread pins and reads it. Triple-buffered (writing /
published / reading slots rotate via one atomic state byte):
no mutex, neither side blocks, no torn scene, no allocation
once slot capacity reaches scene size. One writer + one reader
(the game/audio pair); a second concurrent reader guard is
refused instead of racing. Pure-Rust path; Steam Audio keeps
its own threading contract.

## Tests and bench (this VM: AMD EPYC, 1.5 shared CPUs)

`cargo test` (default features): **14 passed** (11 spatial +
3 snapshot: pin stability, snapshot spatialize, 20k-publish
concurrent no-tearing stress) — centre/right/
left panning + ITD, inverse-distance + cutoff, occlusion/air,
rear dip, listener rotation + degenerate basis, doppler, batch
bounds, mixer stereo energy/gain-ramp continuity, occlusion
muffling of HF, 64-source finiteness.

`cargo run --release --example bench`:

- `spatialize_batch`: 1024 sources in **~190 µs/batch**
- `mix`: 64 sources × 480 frames (10 ms @ 48 kHz) in
 **~845 µs/block** (~8.5% of the block budget on this VM)

## Honest limits

- The Rust model is HRTF-*ish*, not a measured HRTF: no pinna
 spectral cues, no convolution, no reverb/reflections, no
 geometry simulation. Occlusion is an **input** (caller raycast
 or Steam Audio simulator), not computed here. Air absorption
 is a perceptual 3-band model, not ISO 9613-1.
- The Steam Audio wrapper binds only context/HRTF/direct/
 binaural. Scene, simulator, reflections, ambisonics and
 pathing are not bound yet.
- **Native Steam Audio was not built or run here.** The FFI was
 type-checked (`cargo check --features steam-audio`) against
 declarations transcribed from `phonon.h` at the pinned commit,
 but no `libphonon` was compiled in this environment (minimal
 build needs the dependency fetch + full C++ build; not
 attempted). First real link/run is still to do on a machine
 that builds it from source with IPP off.
- Mixer slots are positional; call `reset_slot` when reusing a
 slot for a different sound. Doppler resampling holds the last
 sample past a block's end.
