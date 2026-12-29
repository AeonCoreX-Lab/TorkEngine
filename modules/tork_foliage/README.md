# tork_foliage — foliage interaction (Rust)

Zero-dependency foliage interaction for TorkEngine: a bending
displacement field for the grass vertex shader, cellular-automata
fire propagation, and vegetation regrowth after burning.
Deterministic — same seed, same fire.

## How it works

- **Bending** (`bending`): interactors (position, velocity, radius,
  strength) stamp a ground-plane grid of `[dx, dz, flatten]`
  samples with smoothstep radial falloff and a velocity drag term.
  Stamping takes the strongest contribution per cell; between
  stamps the field decays exponentially (`recovery_tau`) so
  trampled grass stands back up. `sample` bilinearly interpolates
  exactly as the shader would. The sample buffer is the upload
  payload for a storage buffer/texture.
- **Fire** (`fire`): grid CA where each cell carries fuel,
  moisture, intensity, state (Unburned/Burning/Burned) and health.
  Ignition probability per tick combines neighbour intensity,
  fuel, dryness, wind alignment and a diagonal factor; decisions
  are double-buffered (no scan-order bias) and rolls use a seeded
  per-(cell, tick) hash, so runs replay identically. Burning cells
  ramp intensity, consume fuel and burn out to Burned.
- **Regrowth** (`regrowth`): logistic health recovery with a
  seed-rain bonus from healthy neighbours, fuel restored in
  proportion to health gained, moisture relaxing to ambient.
  Burned cells flip back to Unburned past a health threshold and
  can burn again.

## Honest limits

Bending is a 2D ground-plane field: no per-blade physics, no gust
model, interactor height ignored. Fire is a grid CA, not a
heat/fluid simulation — no smoke, no slope-driven spread, no ember
spotting across cells. Regrowth is single-species logistic
recovery, not ecological succession. Grid resolution is the
caller's choice; very large grids tick in O(cells) per step.

## Tests

`cargo test --release` — bending direction/falloff, field stamp,
recovery decay and bilinear sampling, fire spread and burnout,
wet/bare containment, wind direction bias, fire determinism,
regrowth to full recovery and re-ignition.

## Flora growth

`growth` — cook-time procedural trees: stochastic bracketed
L-systems (3D turtle) and space colonization (attraction
points, pipe-model radii), seeded deterministic, one shared
skeleton + leaf-instance + branch-mesh output contract.
Design note and limits: `docs/atmosphere-flora-audio-upscale.md`. Tests:
`tests/growth.rs` (5).
