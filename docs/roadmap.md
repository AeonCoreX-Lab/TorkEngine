# TorkEngine roadmap

Engine first, game later (user decision 2026-12-26).

## Phase 0 — bootstrap (2026-12-26, done)
- [x] Repo, upstream pin (Godot 4.8-stable), branding patch + assets
- [x] Fetch/apply/build/smoke scripts, headless smoke project
- [x] MIT licence + Godot attribution (LICENSE.md, NOTICE.md)
- [x] Licence audit: Godot MIT, Bevy MIT/Apache, Dagor BSD-3,
      EdenSpark proprietary Terms (`docs/licence-audit.md`)
- [x] Brave model verified: patch layer + pinned fetch, no vendoring
- [ ] Full editor build verified in CI (manual workflow dispatch)

## Phase 1 — engine core
- [x] ECS core in Rust GDExtension (`modules/tork_ecs/`): columns,
      generational handles, systems/priority, resources, events,
      change detection, deferred commands, native movement step
- [x] ECS bench harness (`examples/bench/`) with honest numbers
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
