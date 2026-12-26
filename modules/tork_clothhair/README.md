# tork_clothhair — cloth/hair spring-bone chain solver (Rust)

Own implementation of the standard spring-bone secondary-motion
pattern, zero external dependencies.

**Position in the engine:** a CPU reference layer above
TorkEngine's default physics (Jolt). It computes particle
positions for robe/hair bones; Jolt still simulates bodies. It
never replaces the default physics backend, and FleX/XeSS are
never defaults anywhere in TorkEngine.

## What it does

- **Chain solver:** verlet integration + iterative distance
  constraints (XPBD-style: `stiffness` 0..=1 scales each
  correction, so soft cloth stretches and stiff hair holds
  shape). Root particle pinned to a caller-supplied anchor;
  anchor motion drags the chain naturally.
- **Capsule colliders:** body-proxy capsules (torso, arm, head)
  with positional push-out plus a skin clearance; sphere
  colliders are degenerate capsules. Push-out runs inside the
  constraint iterations so collisions do not leave the chain
  stretched.
- **Wind:** per-chain `wind_factor` (area/mass proxy) scales a
  caller-supplied wind acceleration; robe blows, braid barely
  moves.
- **Presets:** `robe()`, `hair()`, `braid()` tuning seeds
  (segment length, stiffness, damping, iterations, wind factor).

## Honest limits

This is a spring-bone chain solver, **not** a cloth-mesh
simulation: no triangle bending/shear constraints, no
self-collision between chains or against the same garment, no
two-way coupling (cloth does not push the body), and no
aerodynamic lift/drag model beyond a wind acceleration factor.
Capsule push-out is positional and can tunnel at very high
speeds or large timesteps. Presets are starting points; every
costume needs per-character tuning. CPU reference only —
editor/GDExtension wiring and any GPU path are queued, not
present.

## Tests

`cargo test --release` — rest hang, pinned root, stiff-vs-soft
stretch, capsule push-out (chain level and unit level), wind
deflection robe-vs-braid, damping settling, anchor dragging,
preset distinctness.
