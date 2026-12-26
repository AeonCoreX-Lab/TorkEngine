# tork_city — procedural city & traffic (Rust)

Zero dependencies. Deterministic procedural city generation plus
the traffic/pedestrian/streaming logic that runs on it. This is
the CPU-side model; meshing, rendering, and editor wiring are
queued separately and do not exist yet.

Modules:

- `grid` — seeded city generation: square blocks separated by
  roads, per-block land use (residential / commercial / office /
  park / plaza, offices concentrating toward the centre), and
  building footprints/heights/floor counts on a jittered lot
  grid with occasional empty lots. Per-cell RNG streams make the
  result independent of generation order; same seed + config
  always yields the identical city.
- `lane` — directed lane graph over the `(blocks+1)^2`
  intersections: two directed lanes per road segment, offset to
  the right of the centreline for right-hand traffic, each with
  axis (NS/EW) and speed limit. Dijkstra routing returns lane
  edges; `route_waypoints` flattens them for agents.
- `signal` — two-axis signal cycle (green / yellow / all-red per
  axis) as a pure function of time, with per-intersection phase
  offsets, committed-on-yellow handling, time-until-green, and a
  pedestrian-start query.
- `traffic` — lane-following agents: desired speed, acceleration
  and braking limits, leader-gap and red-light stop-line braking
  via the constant-deceleration relation, route progress for gap
  maths between agents sharing a route.
- `pedestrian` — waypoint walking with density-dependent speed
  (free-flow below 0.6 persons/m², falling to zero at jam
  density 5.4 persons/m²) and signal-gated crossing entries
  where agents wait at the kerb.
- `streaming` — vertical (Y) streaming cells `(x, y_layer, z)`:
  horizontal radius plus a layer window around the focus (a
  penthouse focus loads rooftops, not basements), priority
  ordering (horizontal ring + twice the vertical distance, so
  same-layer neighbours load before overhead cells), and load/unload
  diffing against the currently loaded set.

## Concept references

SUMO (traffic microsimulation) and OpenStreetMap (road-network
data modelling) informed *which* pieces a city system needs —
lane graphs, signal phases, car-following, pedestrian density.
No code, data, or schema is copied from either; the models here
are small original implementations. Importing real OSM data is
not implemented and would need its own licence review (ODbL).

## Honest limits

- **Model only.** No meshes, materials, LOD, collision, or
  rendering; buildings are footprint + height boxes as data.
- Grid cities only: square blocks, straight roads, four-way
  intersections. No curved/diagonal roads, roundabouts, one-way
  streets, multi-lane roads, turn lanes, or parking.
- Traffic is a simple car-following model, not a validated
  microsimulation: no lane changing, overtaking, intersection
  conflict resolution, or queue spillback modelling. Agents on
  crossing routes do not see each other — only same-route leader
  gaps and signal stop lines brake them.
- Signals are fixed-time two-axis cycles: no actuated/adaptive
  control, no turning phases, no pedestrian clearance interval.
- Pedestrians follow fixed waypoint routes; no pathfinding,
  collision avoidance between individuals, or crowd steering —
  density only scales speed.
- Streaming selects cells; it does not load, budget bytes, or
  evict anything. Load budgeting is the engine layer's job.
