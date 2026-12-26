# Playable slice

A small, complete, playable 3D game slice for TorkEngine: move a
character around a walled arena, steer around obstacles, collect all
five orbs, win. It exists to prove the engine can host a real game
loop end to end (input, Jolt physics, collision, camera, HUD, win
state), not as a game in itself.

GDScript here is game/harness glue only. Engine logic stays in Rust
modules (TorkEngine project rule: everything added to the engine is
Rust; GDScript remains only in test/bench harness scenes). Standing
defaults are kept: Jolt physics (`project.godot`), one renderer
(Godot RenderingDevice, GL Compatibility method), FleX/XeSS not used.

## Controls

| Input | Action |
|---|---|
| `W A S D` or arrow keys | Move |
| `Space` | Jump |
| On-screen `< > ^ v` buttons | Move (touch / mouse) |
| On-screen `JUMP` button | Jump (touch / mouse) |

The camera follows at a fixed angle (no mouse-look by design:
small slice, phone-friendly). The HUD shows the orb counter and the
win banner.

## Layout (modular, one concern per file)

- `main.tscn` — root scene; `scripts/main.gd` builds the arena,
  runs the game state and the headless self-test.
- `scripts/player.gd` — `CharacterBody3D` player: keyboard + touch +
  scripted input, gravity, jump, facing.
- `scripts/collectible.gd` — orb `Area3D`: bob/spin, one-shot pickup.
- `scripts/camera_rig.gd` — smoothed fixed-angle follow camera.
- `scripts/hud.gd` — counter, win banner, help line, touch buttons.
- `assets/` — miniature asset-pipeline example (crate OBJ, checker
  PNG, collect WAV, marker scene, all CC0) with `ATTRIBUTION.md`.
  Validate with:
  `scripts/asset-pipeline.py examples/playable_slice/assets --require-attribution`
  (from the repo root; see `docs/asset-pipeline.md`).

The world is built procedurally in `main.gd` so the slice is fully
deterministic and reviewable as code; a production game would author
scenes in the editor and cook assets through the pipeline instead.

## Headless self-test

```sh
Godot_v4.8-stable_linux.x86_64 --headless --path examples/playable_slice
```

With `--headless` (or `-- --self-test` in a window) the slice drives
the player through the same `CharacterBody3D`/Jolt physics path as
live input, steers deterministically to every orb, and asserts:
player lands on the ground, moves, collects 5/5 orbs, reaches the win
state, the camera follows, and the north wall stops the player.
Verified 2026-12-26 with Godot 4.8-stable (`6b1d9928d`), identical
output on repeat runs:

```
PLAYABLE_SLICE_OK collected=5/5 moved=15.32m frames=261 wall_z=-11.60
```

Exit code `0` on success, `1` with `PLAYABLE_SLICE_FAIL: <reason>`
on failure.

## Honest limits

- **Headless-verified logic only.** Movement, collision, collection,
  win state and camera follow are asserted by the self-test above.
  Visual quality, feel, touch-button ergonomics and performance on a
  real phone are **not** verified — that playtest is pending the
  user on device.
- The sample assets in `assets/` demonstrate the pipeline; the slice
  itself renders primitive meshes and does not load them in-game yet.
- No audio playback, animation, save/load, menus or export preset in
  this slice; those are separate engine/game concerns.
- One arena, one mechanic. This is a production-readiness harness,
  not a shippable game.
