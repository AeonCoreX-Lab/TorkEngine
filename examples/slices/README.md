# Vertical slices (headless)

Three deterministic harnesses that wire existing TorkEngine Rust
modules together the way a game would, and self-test with assertions.
Each prints measured numbers and a `PASS <name>` line; any failed
assertion exits non-zero.

```sh
cd examples/slices
cargo run --release -p slice_drive_destroy
cargo run --release -p slice_crowd_living
cargo run --release -p slice_tactical_netcode
```

| Slice | Modules wired | What it proves |
|---|---|---|
| `drive_destroy` | `tork_vehicle`, `tork_fracture`, `tork_deform` | Mud driving with wheel tracks stamped into the deformation field; barrier Voronoi fracture with bond damage scaled from vehicle kinetic energy; bit-identical rerun. |
| `crowd_living` | `tork_nav`, `tork_crowd` | 240 agents pathfind (A*) through a walled hall, ORCA avoidance follows the waypoints, a dynamic obstacle closes a door mid-run and forces replans; plus a 10,000-agent counterflow stress step with measured ms/step and a sequential-vs-parallel bit-identity check. |
| `tactical_netcode` | `tork_compnet`, `tork_net` | 128-tick server clock, client inputs over the unreliable lane, a reliable shot command validated by lag-compensation rewind (~80 ms), stale-shot rejection, anti-wallhack visibility culling, deterministic spray and counter-strafe accuracy, verdict returned on the reliable lane. |

## Honest limits

These are **headless logic-wiring harnesses**, not playable game
scenes:

- No Godot scene, rendering, Terrain3D, Steam Audio, animation, or
  input devices are involved; nothing here proves visual quality,
  frame rate on a GPU, or editor integration.
- `drive_destroy` uses the planar simcade vehicle model on flat mud
  and fractures a single box barrier; chunks are counted as rigid-body
  components, not simulated falling in Jolt.
- `crowd_living` agents are planar discs on a 2D grid navmesh (no
  height, no animation coupling). The 10k stress number is measured
  on the machine running the slice (4 worker threads) — it is a
  CPU step cost, not a shipped-game frame budget.
- `tactical_netcode` runs over an in-process loopback transport with
  the plaintext `tork_net` core (`default-features = false`): no real
  network latency/loss, no Noise IK secure transport, no client-side
  prediction or interpolation. Those are covered by `tork_net`'s and
  `tork_compnet`'s own tests, not by this slice.
- Default engine choices are untouched: Jolt remains the default
  physics backend and daslang the default scripting language; these
  slices sit above/alongside them like the modules they wire.
