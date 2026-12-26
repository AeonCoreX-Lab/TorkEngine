# tork_ecosystem — living-world simulation (Rust)

Zero-dependency living world for TorkEngine: utility AI, a GOAP
planner, 24-hour daily routines, and an abstract background
simulation with promote/demote fidelity. Fully deterministic —
same seed and inputs always produce the same world.

## How it works

- **Utility AI** (`utility`): behaviours score caller-normalised
  inputs through response curves (linear, power, inverse-power,
  smoothstep, step) combined as a compensated geometric mean, so a
  single zero consideration vetoes a behaviour. `choose` adds an
  inertia bonus to the running behaviour to prevent thrashing.
- **GOAP** (`goap`): A* over boolean world-state facts packed in a
  `u64` (up to 64 facts). Actions declare preconditions, effects
  and cost; the planner returns the cheapest action sequence or
  `None`. The heuristic stays admissible by dividing unsatisfied
  goal facts by the most any single action can fix.
- **Scheduler** (`schedule`): routine blocks by time-of-day with
  midnight wrap-around (22:00–06:00 sleep), per-agent jitter, a
  `minutes_until_change` query for cheap sleeping, and a world
  clock with configurable rate and a daylight curve.
- **Abstract simulation** (`abstract_sim`): distant agents tick
  needs (hunger/energy/social) and routine activity on a coarse
  interval with deterministic wander. Agents inside
  `promote_radius` of the player become `Full` (the caller spawns
  real entities); beyond the larger `demote_radius` they return to
  abstract — hysteresis stops flapping at the boundary. Needs keep
  ticking while full, so demotion is seamless.
- **RNG** (`rng`): SplitMix64 seeding + xoshiro256** core,
  platform-independent, with `fork` for per-agent streams.

## Honest limits

GOAP facts are boolean only (no numeric/relational state) and
capped at 64; the open list is a linear scan, fine for small
action sets, not for thousands. Utility inputs must be normalised
by the caller. The abstract sim models needs and routine only —
no pathfinding, economy, relationships or combat — and promotion
is a flag: spawning renderer/physics bodies is the caller's job.
Wander is a random walk, not navigation.

## Tests

`cargo test --release` — RNG determinism/bounds, utility choice,
inertia and veto, GOAP cheapest plan / satisfied / impossible,
routine wrap-around, jitter and time-until-change, clock and
daylight, promote/demote hysteresis, full-sim determinism.
