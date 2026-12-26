# tork_ragdoll — active ragdoll PD controller layer (Rust)

Own implementation of the standard active-ragdoll pattern, zero
external dependencies.

**Position in the engine:** sits above/alongside TorkEngine's
default physics (Jolt). This layer computes joint torques and
blend weights; Jolt simulates the bodies. It never replaces the
default physics backend.

## What it does

- **Per-joint PD control:** torque toward the animation pose per
  axis (kp/kd, torque clamp, joint limits with soft stop),
  scaled by muscle strength. Can integrate standalone for
  preview/tests, or just emit torques for Jolt each step.
- **Balance:** centre of mass from segments, support polygon =
  convex hull of ground contacts, signed COM margin (positive
  inside, negative falling), classification
  Balanced/Staggering/Fallen/Airborne, and a recovery-strength
  curve (fight hard while recoverable, go limp when fallen
  instead of jittering).
- **Hit response + blending:** angular impulse disturbs the hit
  joint and drops the animation blend weight by impact magnitude
  (smoothstep — taps barely register, big hits fully ragdoll);
  blend recovers over time after a grace period, rate modulated
  by balance state. `go_limp()` for death/knockout.
- **Controller:** one `step()` = torques + strength + balance +
  margin + blend weight for animation/AI to consume.

## Honest limits

PD gains need per-character tuning (stiff = jitter, soft =
noodle); balance recovery is a margin/strength estimate, not a
stepping controller — it says how hard to fight and when the
character is fallen, it does not place recovery steps or get-up
animation. Joint angles are a simplified 3-axis representation;
the caller maps to/from Jolt joint frames (no quaternion math
imposed). Self-collision and joint-limit collision are Jolt's
job. Not yet wired into the editor/GDExtension layer.

## Tests

`cargo test --release` — PD convergence, torque clamp, joint
limits, COM + support margin (inside/outside/airborne/two-feet),
hull interior-point removal, balance classification + recovery
curve, blend drop/recover/grace/limp, full controller
settle → hit → recover standalone, fallen reporting.
