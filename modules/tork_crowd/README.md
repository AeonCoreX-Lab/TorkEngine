# tork_crowd — ORCA crowd avoidance (Rust)

Own implementation of the ORCA / reciprocal velocity obstacle
concept (van den Berg, Guy, Lin, Manocha, "Reciprocal n-Body
Collision Avoidance", 2011 — the algorithm family behind RVO2).
No RVO2 code was copied; the half-plane construction and the 2D
linear program here were written from the published concept.

Licence note: RVO2 is understood to be Apache-2.0, but that was
**not verified from source** for this module (no clone was made).
Since no RVO2 code is used, this module stands on its own MIT
licence; verify the RVO2 licence from its repository before ever
vendoring or porting any of its code.

## What it does

Agents are discs on a plane: position, velocity, radius, max speed,
goal. Each step:

1. Neighbour search on a dense counting-sort spatial grid
   (nearest-first, capped, deterministic order).
2. One ORCA half-plane per neighbour (reciprocal — each agent takes
   half the avoidance), per static circular obstacle (full
   responsibility), and per optional world-bound wall.
3. A 2D linear program picks the velocity closest to the preferred
   (goal-seeking) velocity that satisfies every half-plane and the
   max-speed disk. Infeasible sets (crush density) degrade to a
   least-violation velocity instead of failing or producing NaNs.
4. Positions integrate. All velocities are computed from a snapshot,
   so `step_parallel(threads)` is bit-identical to `step()` —
   tested, not just claimed.

Two deliberate deviations from textbook ORCA, both configurable in
`CrowdSettings`:

- **Deterministic symmetry breaking** (`symmetry_break`, default
  0.03): exact head-on symmetry is degenerate for ORCA (both
  agents' cheapest escape is slowing down forever). RVO2 examples
  break it with random jitter; we use a fixed keep-right bias on
  the preferred velocity, which keeps the step deterministic.
  Setting it to 0 reintroduces head-on deadlock.
- **Safety margin** (`safety_margin`, default 0.02 m): ORCA's
  guarantee is continuous-time; discrete steps overshoot slightly,
  and the margin absorbs that.

## Tests (7, all passing)

Head-on swap, narrow-corridor counterflow (walls respected),
40-agent antipodal circle convergence, dense counterflow with a
no-overlap invariant checked every step for 45 simulated seconds,
static-obstacle avoidance, run-to-run determinism +
parallel-identical results (200 agents), speed-limit compliance.

Observed worst pairwise gap in the dense test: about −0.009 m
(9 mm of disc overlap at the worst instant, inside the 0.02 m test
tolerance) — recorded, not hidden. ORCA does not promise zero
overlap under discrete integration at crush density.

## Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs)

Dense counterflow, 60 Hz steps, `cargo run --release --example bench`:

- 1000 agents sequential: ~4.3 ms/step
- 1000 agents, 4 threads: ~4.3 ms/step (no speedup on this
  CPU-capped VM; the parallel path exists for real multicore
  machines and is verified bit-identical, but no speedup number is
  claimed until measured on one)
- 250 agents sequential: ~0.95 ms/step

## Honest limits

- Planar discs only. No navmesh/pathfinding — goals are
  straight-line; combine with a pathfinder for real levels.
- No animation coupling (no leg IK, no turning-rate limit);
  velocity can change instantly between steps.
- The no-collision property needs every agent to reciprocate, a
  feasible constraint set, and neighbours actually seen:
  `neighbour_dist` must cover
  `2·radius + 2·max_speed·time_horizon`, and `max_neighbours`
  caps how many are considered in a crush.
- Agents sharing one identical goal point can never all settle on
  it; give distinct goals (the tests do).
- Static obstacles are circles only; walls are one AABB. No
  polygon obstacles, no dynamic obstacles with their own velocity
  (a moving obstacle can be modelled as an agent with a goal).
- CPU only; no GPU compute port yet.

Queued: navmesh path following, polygon obstacles, Godot node
wrapper (MultiMesh sync), GPU port.
