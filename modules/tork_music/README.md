# tork_music — interactive music engine (Rust)

Zero-dependency interactive music for TorkEngine: layered stems
mixed by intensity, beat-synced transitions and stingers, and a
DSP graph model with CPU reference processing.

## How it works

- **Transport** (`transport`): BPM, beats-per-bar, fractional beat
  position, and quantisation targets — next beat, next bar, or
  next N-bar phrase — so changes land musically, never mid-beat.
- **Stems** (`stems`): each stem (pad/bass/drums/choir…) fades in
  over its own intensity range with a smoothstep ramp. Intensity
  is smoothed with fast attack / slow release (combat starts
  quickly, calms slowly) and stem gains ramp at a bounded rate,
  so layers never click.
- **Engine** (`engine`): music states (Explore/Tension/Combat/
  Victory) drive target intensity; `request_state` schedules the
  change on a quantised boundary and only then moves the mix.
- **Stingers** (`stinger`): event hits (discovery, danger…)
  quantised to beat/bar, per-stinger cooldown, and stem ducking
  while the stinger plays.
- **DSP** (`dsp`): linear chain of gain, RBJ-cookbook biquad EQ
  (low/high-pass, peaking, shelves) and a feed-forward compressor
  (threshold/ratio/attack/release/makeup, gain-reduction meter),
  with per-sample CPU reference processing and dB/RMS helpers.

## Honest limits

Control/DSP model layer only: no audio device output, no sample
decoding/streaming — stem gains are values the audio backend
applies to its own voices. The DSP graph is a linear chain;
branching/sends/parallel paths are queued. Reference processing
is scalar per-sample, not SIMD real-time, and the compressor has
no lookahead or soft knee.

## Tests

`cargo test --release` — transport quantisation, stem fade
ranges and monotonicity, intensity attack/release asymmetry,
bar-quantised state transition, stinger quantise/cooldown/duck,
biquad lowpass/highpass behaviour on DC and sine, compressor
gain reduction on loud vs quiet, DSP chain and dB helpers.
