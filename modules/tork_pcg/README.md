# tork_pcg — PCG node-graph core (Rust)

Own implementation, zero dependencies, edition 2021.

A typed DAG evaluated in topological order (Kahn, id-ordered ties),
with cycle detection reported as an error naming the stuck nodes.
Evaluation is deterministic: same graph + same seeds = identical
output every run (splitmix64 RNG, integer-hash value noise/fBm).

## Nodes

| Node | Inputs | Output | Notes |
|---|---|---|---|
| `NoiseField` | — | Field | fBm heights over an XZ grid |
| `MaskThreshold` | Field | Field | mask from height threshold |
| `Scatter` | Field? | Points | seeded, exact count, optional min-distance, mask rejection, sits on terrain height/slope |
| `SplinePath` | — | Points | Catmull-Rom, arc-length spacing, tangent yaw |
| `Filter` | Points, Field? | Points | height window + max slope |
| `Jitter` | Points | Points | seeded XZ/yaw/scale jitter |
| `Merge` | Points+ | Points | concatenation in input order |

Values are `Field` (heights + optional mask, bilinear sampling,
gradient slope) and `Points` (position/yaw/scale + sampled
height/slope attributes). Type/arity mistakes are `PcgError`s, not
panics.

## Honest limits

- Scatter min-distance is rejection sampling (O(n²) check): very
  dense requests may return fewer points than asked after the attempt
  budget, and large counts with spacing get slow. No Poisson-disk
  acceleration grid yet.
- No attribute system beyond height/slope, no instancing/mesh output
  (points only — the editor/ECS layer turns points into instances),
  no graph serialisation in the crate (the editor plugin authors an
  interchange JSON with a node canvas + preview evaluator; a Rust
  loader for it is still future work), no incremental/dirty re-evaluation (whole
  graph each time), no parallel evaluation.
- Spline spacing is approximate arc length via dense polyline;
  `include_end` may add a shorter final hop.
- Noise is value-noise fBm (not gradient/Perlin/simplex); visible
  lattice character at low octaves.

Tests: `cargo test --release` (see `tests/pcg.rs`).
