# tork_megacity — megacity systems (Rust)

Own implementation, zero external dependencies. Three policy/math
layers a large-city game needs:

- **Predictive streaming** (`src/streaming.rs`): cells are
  prioritised by distance to the player's velocity-lookahead
  position, so cells ahead of a fast vehicle load before cells
  behind. Separate load/unload radii give hysteresis against
  boundary thrash; `cells_in_radius` enumerates candidates.
- **Buoyancy** (`src/buoyancy.rs`): sum-of-sines wave field
  (height + numeric normal) and a sample-point body producing
  upward force and torque about the origin. Spray events fire
  when a point's submersion depth grows faster than a threshold,
  with intensity for particle scaling.
- **Interest management** (`src/interest.rs`): entities outside
  the area of interest are not replicated; the rest share a
  bytes/second budget, funded greedily by importance-and-distance
  score per byte, up to each entity's max update rate, with
  partial rates when the budget runs out.

## Tests (8, all passing)

Lookahead prioritisation (ahead beats behind, still player ties),
load/unload radii, cell enumeration, wave height bounds + unit
normal, buoyancy force/torque symmetry and offset torque, spray
threshold (slam vs gentle vs holding), AOI filtering, budget
compliance with near-wins and importance-outranks-distance.

## Honest limits

- Policy/math only: no asset loading or IO scheduling, no water
  rendering, no network transport or serialisation. Callers act
  on the priorities/allocations.
- Streaming priority is distance-to-predicted-point only: no
  view-direction, occlusion, or cell-cost weighting, and constant
  velocity prediction (no acceleration/turn model).
- Buoyancy is translation-only per evaluation (caller rotates
  sample offsets), force is linear in depth with a tuned constant
  (no displaced-volume integration, drag, or wave slam pressure),
  and the wave field has no horizontal Gerstner displacement —
  visual water and sampled height can differ if the renderer adds
  its own displacement.
- Interest allocation is greedy per observer, recomputed from
  scratch each call: no hysteresis, so rates can flap as entities
  cross score boundaries; score curve (importance/(1+d/50)) is a
  starting tuning, not measured.
- Spray is an event threshold, not a particle system.

Queued: view-weighted streaming priority, allocation hysteresis,
displaced-volume buoyancy option.
