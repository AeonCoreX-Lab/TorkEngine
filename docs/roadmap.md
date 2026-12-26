# TorkEngine roadmap

Engine first, game later (user decision 2026-12-26).

Direction (2026-12-26): mobile later. Muse builds/uses the engine, so
the current focus is a PC-level game engine — while games built with
it must stay multiplatform-optimised (Android/Windows/Linux export
pipeline kept working from the start, performance budgets measured).

## Phase 0 — bootstrap (2026-12-26, done)
- [x] Repo, upstream pin (Godot 4.8-stable), branding patch + assets
- [x] Fetch/apply/build/smoke scripts, headless smoke project
- [x] MIT licence + Godot attribution (LICENSE.md, NOTICE.md)
- [x] Licence audit: Godot MIT, Bevy MIT/Apache, Dagor BSD-3,
      EdenSpark proprietary Terms (`docs/licence-audit.md`)
- [x] Brave model verified: patch layer + pinned fetch, no vendoring
- [ ] Full editor build verified in CI (manual workflow dispatch)

## Phase 1 — engine core
- [x] ECS core, real implementation: archetype/chunk storage, typed
      query + parallel iteration, schedule, resources, events, change
      detection, deferred commands, plugins (`tork_ecs_core`, 7 tests)
      + Godot binding crate; bench 100k entities 0.30 ms/step serial
- [ ] Export pipeline verified: Linux + Windows + Android APK in CI
- [ ] Editor branding verified in the built binary (name/splash/icon)
- [ ] Performance foundation: bench in CI, regression numbers tracked

## Phase 2 — simulation depth (each its own Rust module)
- [ ] Archetype packing / typed columns if bench numbers demand it
- [ ] Jolt physics integration check for props/vehicles
- [ ] World streaming + LOD (Dagor-inspired ideas, own implementation)
- [ ] Save/load, day cycle, weather

## Later
- [ ] First game slice (stylized zoo) on the verified engine
- [ ] XPhage GDExtension binding (after whole-language proof)
- [ ] Public release decision (repo currently private)


## Feature priority (user, 2026-12-26)

Best of Bevy + Dagor, real implementation only. Order: first what
Godot does not have, then what beats Godot, then new ideas.

Godot-missing, done: ECS core (`tork_ecs`), data-driven content
blocks (`tork_data`), world streaming + LOD rings (`tork_stream`),
asset dependency graph (`tork_assets`).
ECS run conditions + parallel batch planning done. Godot-missing, queued:
terrain heightmap streaming,
network replication layer, in-engine profiler overlay.
Better-than-Godot, queued: parallel system executor with access
conflict detection (Bevy-style), deterministic simulation mode,
hot-reload of data + systems.
