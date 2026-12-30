# tork_arsa — ARSA active-ragdoll physics (Rust)

**Default character physics, alongside Jolt.** Jolt stays the
general rigid-body default (scene action, vehicles, stacks —
see `tork_physics`); ARSA is the default for characters:
physically-based active ragdolls that balance, stagger, trip,
brace for impact, react to localised wounds and get back up,
instead of passive rubber-noodle ragdolls. The legacy PD layer
(`tork_ragdoll`) remains available for cheap background
characters (`RagdollBackend::LegacyPd`); `DEFAULT_RAGDOLL_BACKEND`
is `Arsa`.

## Research basis

ARSA = Active Ragdoll Simulation Architecture
(thecapibara/ARSA, created 2026-11-21, active through
2026-12-06, 17 stars at check time). Upstream licence verified
2026-12-30 from its README/LICENSE: **Apache License 2.0**,
attribution notice must be preserved in distributions.
TorkEngine's policy is own implementation of published concepts
(the same pattern as the Avian/Bullet-style backends in
`tork_physics`), so this crate implements the ARSA architecture
in TorkEngine's own modular style and copies no upstream code;
the upstream project is credited here as the concept source.
Concepts studied from the public README/docs: deterministic
sub-stepped XPBD articulated solver, torque-limited Stable-PD
muscles, anthropometric 17-bone rig with procedural BodyProfile
scaling, capture-point balance/stepping, procedural reflexes
(wound reach, head stabilisation, brace, get-up), selective
distal self-collision, standalone vs host-physics motor-target
modes. Euphoria (NaturalMotion) is the historical inspiration
for the whole active-ragdoll pattern; no Euphoria code or assets
are used.

## What it does

- **`rig`** — 17-bone humanoid (pelvis/spine/chest/neck/head,
  arms, legs), segment masses from published biomechanics
  fractions normalised to profile mass, procedural
  `BodyProfile` scaling (height 1.40–2.40 m, mass 40–180 kg,
  muscle 0.25–2.0×, clamped), strict hinge limits (knees/elbows
  never bend backward) and elliptical swing-twist cones
  (shoulders/hips/spine/neck/wrists/ankles). Limit stiffness
  follows muscle activation, so an unconscious body collapses
  instead of standing on its limits.
- **`world`** — deterministic XPBD solver, 10 substeps at
  60 Hz (600 Hz constraint rate), generalised-inverse-mass
  joint anchors, ground plane + sphere/box obstacles, ground
  friction, selective distal self-collision (arms/hands vs
  torso). Same inputs → identical outputs (tested), so replay
  and rollback stay exact. Two modes: standalone simulation, or
  `motor_targets()` emitting per-joint target/gain/torque-cap
  for Jolt bodies in host-physics mode.
- **`muscle`** — torque-limited Stable-PD per joint, gains in
  absolute N·m/rad scaled by body mass (leg muscles must resist
  body-weight knee torque), activation modulated by the brain.
- **`balance`** — centre of mass, support polygon (convex hull
  of foot contacts), Linear Inverted Pendulum capture point,
  signed margin, step target; ankle/hip corrective acceleration
  plus capture-point recovery-step spring while staggering.
- **`brain`** — stand/stagger/fall/recover/unconscious state
  machine, 3-phase get-up with floor delay and interruption,
  brace-for-impact, vestibular head stabilisation, wound reflex
  (limb weakens, opposite hand reaches, trunk hunches).

## Measured (this crate, `examples/bench.rs`, release)

| Characters | ms per 60 Hz step |
|---|---|
| 1 | 0.138 |
| 4 | 0.551 |
| 16 | 2.215 |

(0.138 ms/character on the build VM; phone numbers are the
playtest's to prove, not claimed here.)

## Honest limits

Collision world is a ground plane plus primitive obstacles —
full scene collision is Jolt's job in host-motor mode. Scalar
inertia approximation, capsule segments, no cloth/soft-body,
humanoid rig only (quadrupeds are `tork_quadruped`). Recovery
step is a capture-point spring, not full foot-placement IK.
Not yet wired into the editor/GDExtension layer.

## Tests

`cargo test` — 13 tests: rig mass/scaling/clamping, capture
point, support polygon/margin, standing stability, limp
collapse, active-vs-limp shove, knockdown + recovery attempt,
knee hinge limit, determinism, obstacle collision, host motor
targets, wound weakening, default backend.
