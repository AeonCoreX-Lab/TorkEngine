# tork_input — input layer (Rust)

The game-feel layer between raw platform input (Godot's `Input`,
gamepads, touch) and gameplay code. Zero dependencies, no device
access, no clocks: callers pass frame numbers and timestamps in,
so everything is deterministic, unit-testable and replay-friendly.

Modules:

- `buffer` — frame-stamped ring buffer of press/release events
  with consume windows (jump buffering): a press within the last
  N frames can be consumed exactly once, newest match first.
  Fixed capacity; overflow overwrites the oldest event and counts
  drops. `expire` drops stale events per frame. Future-stamped
  events count as "now" rather than vanishing.
- `remap` — action remapping with conflict detection. Many inputs
  per action are fine; one input on two actions follows a policy:
  `Reject` (report the conflict), `Steal` (move the input), or
  `AllowShared` (keep both, listed by `conflicts()` for the remap
  UI). Sorted binding output for clean settings-file diffs,
  reset-to-defaults, axis direction normalisation.
- `haptics` — rumble keyframe curves (low/high motor, piecewise
  linear, optional looping, attack-decay pulse helper) and a
  mixer that combines overlapping curves by per-motor maximum with
  per-curve gain. Adaptive-trigger resistance profiles over pull
  position: feedback, weapon (wall then break), vibration and
  custom piecewise-linear shapes, as data for the platform layer.
- `shaping` — deadzones and response curves. Radial stick
  deadzone (direction preserved exactly), axial shaping, outer
  saturation for worn sticks, linear/quadratic/cubic/power curves.
  Parameters sanitise instead of failing; non-finite input shapes
  to 0 so a disconnected device cannot fling the camera.

## Honest limits

- **No platform polling or device output.** Reading Godot input
  events, sending rumble to a pad, and translating trigger modes
  to DualSense calls are engine wiring, not in this crate. Input
  codes are opaque numbers the platform layer assigns.
- The buffer stores edges only (press/release), not analog state
  or held-duration; held state belongs to the platform layer or a
  state tracker built on these events.
- `HapticPlayer` handles are indices: stopping a curve shifts the
  indices of later curves, so handles are only stable if the
  caller stops in reverse order or uses `stop_all`. Fine for
  fire-and-forget rumble; a generational handle scheme is the
  upgrade if long-lived loops need stable stops.
- Trigger profiles model resistance, not the full DualSense
  effect space (no per-zone effect encoding, no vibration phase);
  the platform layer owns device encoding.
- Shaping is memoryless: no smoothing/filtering of noisy axes.
  If a device needs low-pass filtering, it belongs before shaping
  in the platform layer.
