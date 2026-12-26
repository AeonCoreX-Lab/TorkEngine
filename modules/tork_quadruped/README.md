# tork_quadruped — quadruped locomotion (Rust)

Procedural four-legged locomotion, own implementation, zero
external dependencies, deterministic.

**Position in the engine:** sits above/alongside TorkEngine's
default physics (Jolt). This module produces body transform +
foot targets + IK angles; world collision remains Jolt's job. It
never replaces the default physics backend.

## What it does

- **Gaits:** walk (four-beat lateral sequence, duty 0.75), trot
  (diagonal pairs, duty 0.5), gallop (rear pair → front pair,
  duty 0.35, suspension), auto-selected by speed or forced.
  Phase frequency = speed / stride length so stance feet match
  ground speed; stride grows with speed, capped by leg reach.
- **Foot targets:** stance feet planted exactly on sampled
  terrain height, swing feet arc with sine lift. Terrain via a
  `TerrainHeight` trait — bilinear heightmap and flat included,
  Jolt-raycast implementation is the caller's option.
- **Ground alignment:** terrain sampled under all four hips;
  spine pitch/roll fit the slope (smoothed), body height follows
  average ground.
- **Two-bone IK:** law-of-cosines solve per leg with pole
  direction (front elbows back, rear knees forward), reach
  clamping flagged.
- **Momentum turning:** minimum turn radius grows with speed, so
  max yaw rate falls at gallop; sharp desired turns also slow
  the animal. Turn-in-place allowed at standstill.
- **Obstacle avoidance:** circular obstacles ahead deflect the
  desired heading by closeness/head-on-ness, deterministic side
  choice when dead ahead.

## Honest limits

Foot placement is phase-driven, not step-planned: no foothold
selection on rocks/ledges, no foot locking in world space during
stance beyond the stride-speed match (sharp turns can skate
slightly), no body dynamics (no gallop spine flexion, no
landing compression), avoidance is local steering only — no
pathfinding (pair with tork_nav). Not yet wired into the
editor/GDExtension layer.

## Tests

`cargo test --release` — gait phase patterns + duty factors +
speed selection, foot cycle stance/swing, IK reach/clamp/pole,
heightmap bilinear, slope pitch fit + feet planted on terrain,
acceleration cap + gallop + stance/swing foot heights, turn
radius vs speed, avoidance deflection signs, full obstacle
avoidance run, determinism.
