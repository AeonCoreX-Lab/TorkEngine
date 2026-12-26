# tork_nav — dynamic tiled navmesh (Rust)

Own implementation of the Detour TileCache idea on a tiled grid:
dynamic obstacles dirty only the tiles they overlap, and a
budgeted `update()` rebuilds those tiles a few per frame.
Licence note: Recast/Detour are zlib-licensed (expected — verify
from the upstream repository before ever vendoring any of its
code). No Recast/Detour code was copied or ported; the rebuild
queue, A*, line-of-sight and smoothing are written from the
published concepts, under MIT.

## What it does

- **Tiled grid navmesh.** `width × height` cells grouped into
  `tile_size²` tiles. Static geometry via `set_base_blocked_rect`;
  dynamic circle/rect obstacles via
  `add_obstacle`/`remove_obstacle`/`move_obstacle`.
- **Dirty-tile rebuild queue.** Obstacle changes only mark
  overlapped tiles dirty; queries keep using the previously built
  tiles until `update(budget)` rebuilds them (TileCache
  semantics — tested explicitly, including the stale window).
  Per-tile rebuild counters prove untouched tiles never rebuild.
- **A\* pathfinding.** 8-directional, no corner cutting, octile
  heuristic scaled by the minimum area cost (admissible),
  per-cell area-cost multipliers (mud, roads, danger zones),
  start/goal snapping to the nearest walkable cell, optional
  partial paths to the closest reached cell.
- **Deterministic.** Fixed neighbour order and `(f, h, cell
  index)` tie-breaking: identical mesh + query ⇒ identical path,
  and obstacle insertion order does not matter (both tested).
- **Smoothing.** Greedy line-of-sight string pulling over the
  cell route, with a grid-DDA clearance test that also rejects
  diagonal corner grazes.
- **Crowd hook.** `PathFollower` walks waypoints and pushes the
  current target through the `CrowdHook` trait (any
  `FnMut(usize, Vec2)` closure works), so tork_crowd ORCA agents
  just get `agent.goal = target` — no hard dependency between
  the crates. `needs_replan` flags paths computed before the
  latest tile rebuild.

## Tests (10, all passing)

Smoothed straight diagonal, routing through a wall's only gap
with line-clear segments, corner-cut rejection, obstacle plugging
the gap (stale before rebuild, no path after, partial path stops
at the wall, removal reopens, rebuild counters exact), rebuild
budget spreading, obstacle move dirtying old+new tiles, area-cost
detour, determinism + insertion-order independence, snap out of
blocked cells / outside-grid rejection, follower + crowd hook +
replan flagging.

## Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs)

`cargo run --release --example bench`:

- A* across a 256×256 serpentine maze (597-cell route):
  ~21 ms/query — the heuristic is weak against serpentine walls,
  so this is close to a full-grid search; open maps are far
  cheaper.
- Adding a radius-6 circle obstacle: 1 dirty tile, rebuilt in
  ~16 µs. Removal + rebuild: ~2 µs.
- Initial wall build: 28 tiles in ~27 µs.

## Honest limits

- 2D grid, not a polygon navmesh: no height/slopes, no off-mesh
  links (jumps, ladders, doors), no exact funnel algorithm.
- Obstacle edges are accurate to half a cell (cell-centre
  rasterisation). No agent-radius erosion yet — inflate
  obstacles/level geometry by the agent radius.
- Smoothing is greedy string pulling over cell centres; paths
  hug corners more than a funnel path would.
- `needs_replan` is conservative: any tile rebuild flags it, not
  only rebuilds intersecting the remaining path.
- A* allocates fresh score arrays per query; fine at these grid
  sizes, worth pooling if queries run thousands per frame.
