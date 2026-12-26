# tork_sequencer — multi-track cinematic sequencer (Rust)

Zero-dependency timeline for cutscenes and scripted sequences.
A `Timeline` holds typed tracks; continuous tracks are sampled at
any playhead time, discrete items fire exactly once per crossing.

## Tracks

- **Camera cuts** (`CameraTrack`): last cut at or before `t` wins;
  optional cross-fade duration reports the outgoing camera and a
  0→1 blend factor. Before the first cut the sample is `None`
  (caller keeps its default camera).
- **Transform keyframes** (`TransformTrack`): position / quaternion
  rotation (slerp, shortest arc) / scale per target actor.
- **Blendshape weights** (`BlendshapeTrack`): named scalar channels
  (facial weights such as `smile`, `blink_l`) per target.
- **Audio cues** (`AudioTrack`) and **event/particle markers**
  (`EventTrack`): discrete, fired — not sampled.

Keyframes carry the easing of the segment that starts at them
(linear, step, smoothstep, quad/cubic in/out/in-out, ease-out-back).
Tracks keep items sorted on insert; re-keying an existing time
replaces it. Sampling holds the first/last value outside the key
range and is order-independent, so scrubbing is safe.

## Playback

`PlayMode::Clamp` stops at the duration, `Loop` wraps (sampling and
event firing both wrap), `PingPong` mirrors sampling.
`Timeline::events_between(from, to)` uses unwrapped time and the
half-open convention `(from, to]`: chaining consecutive steps fires
each crossing exactly once, chronologically, audio before markers at
the same instant, across any number of loop wraps. Reverse movement
fires nothing — scrubbing is silent by design. The stateful `Player`
wraps this with play/pause/seek/speed and additionally fires cues
placed exactly at `t = 0` on the first step of a run from the start.

## Honest limits

Editor timeline exists in `editor/tork_editor_plugin` (track lanes,
key/cue drag, transport preview over an interchange JSON this crate
cannot load yet). No serialisation format in the crate, no
audio/particle playback
(cues and markers are handed to the game to execute), no nested
sub-timelines, no time-dilation curves beyond `Player::speed`.
Ping-pong reverse legs do not fire events. Times are `f32` seconds;
very long timelines (hours) will lose sub-frame precision.

## Tests

`cargo test --release` — interpolation/hold behaviour, easing
shapes, rotation slerp, camera cut + blend selection, exactly-once
ordered event firing, clamp stop, loop wrap sampling and per-wrap
event firing, ping-pong sampling, re-key replacement.
