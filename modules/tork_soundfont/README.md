# tork_soundfont — optional SoundFont/MIDI synthesis

Renders SoundFont (.sf2) instruments from scheduled MIDI notes
to interleaved stereo float samples in memory. No audio device
is opened; the engine's audio layer owns output.

## Why

The other audio tiers do different jobs: the own synth
(`tork_synth`) is procedural oscillators, SoLoud mixes samples,
libpd runs Pure Data patches, Steam Audio spatialises. None
renders SoundFont instruments from MIDI — FluidSynth fills
that gap (adaptive music, MIDI scores, GM instrument banks).

## Licence guardrail (read before enabling)

FluidSynth is **LGPL-2.1-or-later**. Therefore:

- Feature `fluidsynth-ffi` is **compile-time opt-in only,
  never a default feature**, and never part of the MIT core.
- `build.rs` links FluidSynth **dynamically only** — never
  static — so the end user can replace/relink the library,
  as the LGPL requires.
- A shipped build with the feature on must include the LGPL
  licence text and notices for FluidSynth and keep the shared
  library replaceable. A closed-source game build that does
  not want those obligations simply leaves the feature off;
  the pure-Rust scheduler and every other audio tier keep
  working.

OpenAL Soft (also LGPL) was evaluated and **not** adopted: it
duplicates the spatial-audio tier (Steam Audio + own HRTF
fallback) and the engine's audio device layer, so it adds
copyleft obligations for no new capability.

## Use

    # system libfluidsynth, or point at a build:
    TORK_FLUIDSYNTH_LIB_DIR=<dir with libfluidsynth.so> \
      cargo test --features fluidsynth-ffi

Native proof in `.github/workflows/native-fluidsynth.yml`
(apt `libfluidsynth-dev` + `fluid-soundfont-gm` as a CI-only
test asset; the SoundFont is not redistributed here).

Without the feature, entry points return
`FluidError::NotEnabled`; the MIDI `Scheduler` (stable
frame-ordered events, MIDI-range clamping) is always
available and tested.
