# tork_qinggong — wuxia traversal controller logic (Rust)

Own implementation of the qinggong ("lightness skill") traversal
move set as a pure state machine, zero external dependencies.

**Position in the engine:** logic layer above the character body
on TorkEngine's default physics (Jolt). The caller senses the
world (grounded, wall side, water surface) and feeds facts in;
this layer decides state, shapes velocity, spends resources and
emits events. It does no collision queries and never replaces
the physics backend.

## What it does

- **Wall-run:** needs minimum horizontal speed, a wall on one
  side, and stamina; gravity is scaled down while running and
  the run ends (with an event) when stamina empties.
- **Water-skim:** at or above the skim speed threshold the
  character runs on the surface — gravity sink suppressed,
  periodic `Ripple` events for VFX/audio. Below the threshold
  they sink (`Sank` event, normal gravity resumes).
- **Aerial dash:** limited charges, flat stamina cost, gravity
  suspended for the burst; charges refill on landing; denied
  dashes emit an event instead of failing silently.
- **Glide:** caps fall speed while held, drains stamina, ends
  on exhaustion.
- **Gravity zones:** spherical modifiers (floaty basin, heavy
  training ground, negative = rising); overlapping zones resolve
  to the strongest modifier, and zone scale composes with
  state scale (wall-run inside a light zone falls slower still).
- **Stamina:** shared pool, immediate drain, regen only after a
  delay and only in grounded/skimming states.

## Honest limits

State/logic only: no raycasts, no wall geometry, no water
simulation, no animation blending — the caller supplies sensed
facts and consumes velocity/events. Horizontal speed is not
maintained by this layer (the character controller owns ground/
air steering and friction), so skim/wall-run persistence depends
on caller speed upkeep. Thresholds and costs are tuning seeds.
CPU reference only — editor/GDExtension wiring is queued, not
present.

## Tests

`cargo test --release` — skim above threshold with ripples, sink
below it, wall-run start/drain/exhaustion, wall-run speed gate,
dash charges/denial/refill, glide fall cap + stamina cost,
gravity-zone resolution and effect, stamina regen delay/gating,
landing behaviour.
