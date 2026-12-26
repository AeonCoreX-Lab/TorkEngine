# TorkEngine

AeonCoreX's own game engine, built on Godot 4.8 with its own branding
and patch layer. Goal: native phone/PC games (first project: a stylized
zoo simulation), with an ECS simulation core where large simulations
need it. Engine first, game later.

> Status: **engine core under construction (2026-12-26)** — upstream pin,
> branding patch, build scripts, headless smoke, Rust ECS core
> (`modules/tork_ecs/`). Plan: `docs/roadmap.md`.

## Architecture (Brave model)

This repo does not vendor Godot's full source. Verified 2026-12-26:
Brave does the same — `brave-core` is a patch layer and Chromium is
fetched at a pinned revision, not stored in Brave's repo. TorkEngine
follows that model:

- `upstream.json` — pinned upstream (Godot `4.8-stable`, commit `6b1d992`)
- `patches/` — small, reviewable patch layer (branding, later customisation)
- `branding/` — logo, splash, app icon (asset overlay)
- `modules/` — TorkEngine's own engine modules, written in Rust
- `scripts/` — fetch upstream, apply patches, build, smoke test, export
- `docs/` — architecture, upstream sync, licence audit, roadmap
- `examples/smoke/` — headless verification project (ECS scenario)
- `examples/bench/` — ECS performance bench

On an upstream update the pin moves and patches re-apply; conflicts
stay small. See `docs/upstream-sync.md`.

## Rules

- **Everything added to TorkEngine is written in Rust.** New engine
  core/features are Rust (GDExtension modules, or upstream patches
  where the interface requires C++), never GDScript. GDScript remains
  only in throwaway test/bench harness scenes.
- **Fully modular, like Bevy/Godot.** Every new core/feature is its own
  module with a narrow interface; no giant single files, no monolith.
- **English only** in engine code, docs and comments.
- Upstream copyright/licence notices are never removed.

## Build (Linux)

```sh
scripts/fetch-upstream.sh     # pinned Godot source -> upstream/
scripts/apply-patches.sh      # patches/ + branding overlay
scripts/build-linux.sh        # scons editor build (headless-capable)
scripts/smoke-headless.sh     # --headless --version + smoke project
scripts/build-ecs.sh          # Rust ECS GDExtension
```

## Licence and attribution

TorkEngine's own parts (patches, branding, scripts, docs, modules) are
MIT licensed, © 2026 AeonCoreX. The Godot Engine foundation is also
MIT licensed — © 2014-present Godot Engine contributors, © 2007-2014
Juan Linietsky, Ariel Manzur. Details in `LICENSE.md`, `NOTICE.md` and
`docs/licence-audit.md`. Godot's name/logo are not TorkEngine branding;
TorkEngine is not affiliated with the Godot project.
