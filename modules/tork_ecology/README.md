# tork_ecology — living-world simulation (Rust)

Zero dependencies, edition 2021. The RDR2-flavoured half of
TorkEngine's world layer: a world that keeps living while the player
is elsewhere, and a character who carries the journey on their body.
Everything is deterministic — no RNG in this crate; stochastic
flavour (weather, hunting luck) is injected by the caller as rates.

Modules:

- `foodchain` — predator/prey populations. Logistic growth toward a
  carrying capacity, Holling type-II predation
  (`kills = a·P·N / (1 + a·h·N)`), per-day harvest pressure, and
  overhunting depletion: below the Allee threshold (default 10% of
  capacity) growth turns negative even unhunted, below half an
  individual the species is extinct until explicitly reintroduced.
  Status ladder Thriving/Stable/Depleted/Critical/Extinct, spawn
  counts for the world streamer, sub-stepped so offline jumps of
  days stay stable.
- `migration` — seasonal herds: one waypoint per season, per-herd
  speed and departure delay (staggered waves), arrival events,
  in-transit/ETA queries, species centroid for map markers.
- `timeline` — settlement evolution over game time:
  camp → hamlet → village → town. Promotion requires population,
  buildings and food surplus *sustained* for days (7/14/30) plus
  minimum safety; a one-day spike founds nothing. Sustained
  collapse below 40% of the stage floor regresses one stage.
  Full transition history for the journal/codex.
- `deform` — muscle/tendon deformation parameters with a
  dual-quaternion skinning (DLB) CPU reference: sign-flip hemisphere
  correction, unit-DQ normalisation, rigid halfway blends (no
  candy-wrapper collapse). Muscle activation redistributes skin
  weights toward the muscle joint and reports an eased bulge factor
  for corrective shapes; tendon tension spring; smoothstep wrinkle
  factor + fold displacement for compression-side detail.
- `weathering` — dirt/blood/sweat accumulation from exposure rates,
  rain rinsing, wading/swimming wash, bath reset; hair/beard growth
  over game days (0.35 / 0.30 mm/day defaults) with cut/shave/trim
  and beard stages; cloth wetness → weight factor (up to 1.8×),
  XPBD inverse-mass factor and stiffness factor so wet garments
  sag and cling in the cloth solver.

## Sources

Ideas implemented in TorkEngine's own modular style; no code copied.

- Holling, C. S. (1959). "Some Characteristics of Simple Types of
  Predation and Parasitism." *The Canadian Entomologist* 91(7),
  385–398. doi:10.4039/Ent91385-7 — type-II functional response
  (disc equation) used for predation.
- Allee, W. C. (1931). *Animal Aggregations: A Study in General
  Sociology*; Stephens, Sutherland & Freckleton (1999) and
  Courchamp, Clutton-Brock & Grenfell (1999) on the strong Allee
  effect / depensation threshold — basis for the overhunting
  critical threshold. See also
  https://crvscience.com/wiki/allee-effect
- Kavan, Collins, Žára & O'Sullivan (2007). "Skinning with Dual
  Quaternions." *ACM SIGGRAPH Symposium on Interactive 3D Graphics
  and Games*. https://www.gamedevs.org/uploads/skinning-with-dual-quaternions.pdf
  and Kavan et al. (2008), "Geometric Skinning with Approximate
  Dual Quaternion Blending," *ACM Transactions on Graphics* 27(4) —
  DLB formulation and hemisphere sign correction.
- Macklin, Müller & Chentanez (2016). "XPBD: Position-Based
  Simulation of Compliant Constrained Dynamics." *ACM Motion in
  Games*. http://mmacklin.com/xpbd.pdf — inverse-mass/compliance
  framing the cloth wetness factors plug into.
- Murphrey, Agarwal & Zito, "Anatomy, Hair" (StatPearls),
  https://pubmed.ncbi.nlm.nih.gov/30020684/ — human hair growth
  ≈0.35 mm/day default.

## Honest limits

- **Density model, not individuals.** Populations are fractional;
  the spawner rounds. Age/sex structure, genetics, disease and
  spatial habitat are not modelled — carrying capacity is a single
  number per species, and migration waypoints are straight-line
  targets (terrain pathfinding belongs to the nav module).
- The Allee threshold and growth/mortality rates are designer
  parameters, not fitted ecology; the equations are the textbook
  forms above, tuned for game feel.
- `deform` is a CPU reference and parameter model: no GPU shader,
  no corrective-shape asset pipeline, muscle bulge is a radial
  offset heuristic, and wrinkle displacement is a sine fold, not
  simulated skin. The GPU skinning path must match this reference,
  it does not exist yet in this crate.
- Weathering rates are gameplay heuristics (coverage saturates
  exponentially); only hair growth uses a measured real-world rate.
  Dirt/blood are single coverage scalars — no per-body-region masks.
- Settlement thresholds (population/buildings/food/sustain days)
  are fixed constants in `timeline`; a data-driven table is future
  work if designers need per-biome tuning.
