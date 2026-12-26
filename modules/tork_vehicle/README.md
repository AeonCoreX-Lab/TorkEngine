# tork_vehicle — simcade vehicle dynamics (Rust)

Own implementation from published methods (Pacejka magic-formula
tire curve family, brush-model combined-slip weighting — concepts
from *Tire and Vehicle Dynamics*). No code copied from
Open-Car-Dynamics, Chrono, KinetiForge or any other vehicle library.
Zero external dependencies.

**Position in the engine:** this module sits above/alongside
TorkEngine's default physics (Jolt). It computes tire, suspension
and drivetrain forces and integrates one vehicle's planar motion;
callers may instead read per-wheel forces and apply them through
Jolt. It never replaces the default physics backend.

## What it does

- **Tires:** Pacejka-style curves (longitudinal slip ratio, lateral
  slip angle), brush combined-slip friction-ellipse scaling,
  multi-sample contact-patch averaging with parabolic load share
  and patch twist under yaw.
- **Suspension/loads:** static distribution, dive/squat
  longitudinal transfer, lateral transfer split by anti-roll
  (front roll-stiffness share), spring/damper compression and
  cosmetic pitch/roll estimates.
- **Drivetrain:** torque-curve engine, 6-speed automatic gearbox
  with shift torque cut and rev limiter, clutch engagement,
  open vs limited-slip differential, FWD/RWD/AWD torque split,
  turbo boost spool/decay.
- **Surfaces:** asphalt / wet asphalt / mud / sand / ice grip
  table (mu, rolling resistance, loose-surface drag, wear/heat
  rates), per-wheel surface assignment (split-grip works), tire
  temperature (grip peaks at an optimal temperature) and wear.
- **Assists (toggleable):** ABS brake modulation, TCS throttle
  cut + driven-wheel braking, stability yaw moment toward the bicycle-model target,
  auto-countersteer against rear slip.
- **Integration:** fixed substeps (default 120 Hz), semi-implicit
  Euler, fully deterministic — same inputs, bit-identical state
  (tested).

## Honest limits

Simcade, not motorsport simulation: planar body (no jumps, no
terrain height, flat ground), no camber/toe geometry, no tire
relaxation length or pneumatic trail, simple quadratic aero drag
(no lift/downforce curves), load transfer uses the previous
substep's acceleration, tire/surface coefficients are tuning
constants chosen for feel, not measured data. Not yet wired into
the editor/GDExtension layer.

## Tests

`cargo test --release` — curve shape, friction ellipse,
acceleration/braking/shifting/boost, steering + squat load
transfer, ice vs asphalt braking, ABS lock prevention, TCS
wheelspin limiting, LSD vs open diff on split grip, AWD vs RWD
wet launch, determinism, tire heat/wear.
