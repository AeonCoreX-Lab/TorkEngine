# TorkEngine roadmap

## Phase 0 — bootstrap (2026-12-26, done)
- [x] Repo, upstream pin (Godot 4.8-stable), branding patch + assets
- [x] Fetch/apply/build/smoke scripts, headless smoke project
- [x] MIT licence + Godot attribution (LICENSE.md, NOTICE.md)
- [ ] Full editor build verified in CI (manual workflow) / locally

## Phase 1 — first playable zoo slice
- [ ] Terrain + camera (zoom/pan) at native performance on phone
- [ ] Habitat fence/path building tools (in-game editor)
- [ ] Procedural stylized animals with idle/walk/eat/sleep animation
- [ ] Visitors + simple money/food management loop
- [ ] Android APK + Windows/Linux export, user playtest feedback loop

## Phase 2 — simulation depth
- [x] ECS simulation core v1 (Bevy-inspired, `modules/tork_ecs/`, smoke-verified)
- [ ] ECS hot columns -> C++ GDExtension if phone profiling demands it
- [ ] Jolt physics integration check for props/vehicles
- [ ] Save/load, day cycle, weather

## Later
- [ ] XPhage GDExtension binding (after whole-language proof) — game logic
      in XPhage as the language's real-world proof
- [ ] Public release decision (repo currently private)
