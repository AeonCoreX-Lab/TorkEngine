# tork_camera — spring-arm procedural camera rig (Rust)

Zero-dependency third-person camera: spring-damper follow, orbit
arm with collision shortening, trauma shake, look-at smoothing and
speed-based FOV kick. Fully deterministic — same inputs, same pose.

## How it works

- **Pivot spring**: the follow point is a spring-damper
  (`pivot_stiffness`, `pivot_damping`; ratio 1.0 = critically
  damped, no overshoot). Semi-implicit integration with internal
  substepping keeps stiff springs stable at frame times.
- **Orbit arm**: yaw/pitch are shortest-arc smoothed and pitch is
  clamped off the poles; the camera sits at
  `pivot + look_offset + arm_dir * arm_length`.
- **Collision**: a sphere of `probe_radius` is swept from the pivot
  toward the desired camera position against caller-supplied
  obstacles (`Obstacle::Aabb`, `Obstacle::Plane`). The arm shortens
  instantly to the clear fraction (never below `min_arm_length`)
  and recovers smoothly at `arm_recover_rate` once clear, so the
  camera does not pop back out.
- **Trauma shake**: impacts call `add_trauma(amount)`; trauma is
  clamped to `[0, 1]`, decays linearly, and shake amplitude is
  `trauma²` times smooth deterministic value noise — positional
  offset is folded into the pose, rotational offset (pitch/yaw/roll)
  is returned for the caller to apply.
- **Look-at + FOV**: the look-at point has its own spring; FOV
  widens linearly with target speed up to `max_fov_kick_deg` at
  `fov_kick_speed`, spring-smoothed both ways.

## Honest limits

Collision is one sphere sweep against AABBs and infinite planes the
caller supplies — no scene/physics queries, no mesh collision, and
AABB corners are conservative (the box is inflated by the probe
radius rather than swept with rounded corners), so the camera may
pull in slightly early near box corners. No view-matrix building,
no camera-relative input mapping, no obstruction fading of the
character. Shake is positional noise, not a physically simulated
spring.

## Tests

`cargo test --release` — critically-damped convergence without
overshoot, underdamped overshoot/settle, arm shortening against a
wall AABB and a plane, smooth arm recovery, trauma saturation /
decay / bounded shake, FOV kick, run-to-run determinism, pivot lag
and catch-up.
