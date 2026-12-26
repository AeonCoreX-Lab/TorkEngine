# tork_wanted — witness / wanted AI (Rust)

Own implementation, zero external dependencies. Ground plane is
`[f32; 2]`; times are seconds on the caller's clock.

- **Witnesses** (`src/witness.rs`): perceiving an event schedules
  a report after a delay that grows with distance and poor
  visibility — never instant. Out-of-range or effectively
  invisible events produce no report. The remembered
  `Description` (vehicle colour/kind, clothing, masked) carries a
  confidence that decays with a half-life and scores against a
  suspect; a masked suspect matches worse, a vehicle mismatch
  hurts most when a vehicle was seen.
- **Wanted level** (`src/wanted.rs`): heat accumulates from
  reported offences, level 0..=5 from heat thresholds, decay only
  after the suspect has been unseen past a grace period. Pursuit
  unit count and aggression per level are planning numbers.
- **Perimeter search** (`src/perimeter.rs`): ring radius =
  suspect top speed x elapsed time (floored), units evenly spaced
  by angle, inner ring at 55% radius when 8+ units are assigned.
- **HPA*-style abstract graph** (`src/hpa.rs`): walkable grid ->
  clusters -> abstract nodes at walkable centroids, linked where
  the shared border has a walkable crossing; long-range cost is a
  Dijkstra query over the abstract graph.

## Tests (9, all passing)

Witness range/visibility gating, delay/confidence ordering,
description match scoring (vehicle mismatch, on-foot, masked) and
confidence half-life, wanted escalation and grace-gated decay,
perimeter radius/ring placement/inner ring, abstract-graph
cheapest route + unreachable, cluster graph connectivity and wall
separation.

## Honest limits

- Decision-layer math only: no perception raycasts or hearing, no
  unit steering/driving, no dispatch or radio simulation.
  Visibility and walkability are caller inputs.
- One abstract node per cluster at the walkable centroid: abstract
  cost is an estimate, not a true path length, and refining an
  abstract route into cell movement is the caller's local
  pathfinder. Border crossings are not stored as portal points.
- Witness memory is a single description with scalar confidence;
  no partial-detail forgetting (colour before kind, etc.), no
  witness disagreement or false reports.
- Heat/decay numbers and pursuit strengths are starting tuning,
  not balanced gameplay values.
- Perimeter rings are geometric circles: no road-network bias,
  terrain, or building occlusion.

Queued: portal points on cluster borders, road-biased perimeter
gaps, per-detail memory decay.
