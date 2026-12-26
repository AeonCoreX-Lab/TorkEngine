# TorkEngine architecture

## Model: Brave-style patch layer over pinned Godot

Verified 2026-12-26: Brave does not store full Chromium source in its
repo. `brave-core` is a set of changes, APIs, scripts and patches;
Chromium is fetched at a pinned revision (DEPS) and patches are
applied on sync. TorkEngine follows exactly that model:

- Upstream Godot is pinned by tag + commit in `upstream.json`; its
  source is fetched into `upstream/` at build time and never vendored
  into this repo. Vendoring ~14k upstream files would bloat the repo
  and make every upstream sync a giant merge; the patch layer keeps
  our changes small, reviewable and re-appliable.
- Every TorkEngine change to upstream code is a numbered patch in
  `patches/`, kept as small as possible.
- Branding assets live in `branding/` and overlay upstream files at
  apply time (splash, app icon); the engine name/short-name/website
  change is `patches/0001-torkengine-branding.patch`.
- New engine capability prefers, in order: (1) a Rust GDExtension
  module needing no upstream patch, (2) a small patch, (3) a larger
  patch only when the first two cannot work.

## Rules (user decisions, 2026-12-26)

- **Rust for everything we add.** New core/features are written in
  Rust. GDScript is allowed only in throwaway test/bench harnesses.
- **Fully modular, like Bevy/Godot.** Each core/feature is its own
  module with a narrow interface (Bevy crates / Godot modules style);
  no giant single files, no monolith. A module that grows splits.
- **English only** in code, docs and comments.
- **PC-level engine focus, multiplatform-optimised games.** Mobile
  comes later; the engine is built/used by Muse at PC level now, and
  every design choice keeps exported games optimised across
  Android/Windows/Linux.
- **Default physics: Jolt.** Rapier/Avian/Bullet/ReactPhysics3D/
  Newton are modular backends chosen per game type (`tork_physics`).
- **Engine first, game later.** No game work until the engine core
  (build, ECS, export, performance) is verified.
- **Real implementation, never stub/demo.** Every important module
  is built to production depth (storage, tests, benchmarks, docs)
  before it counts as done — ECS is the reference example
  (`modules/tork_ecs/`: archetype/chunk core + Godot binding crates).
- Licence discipline per `docs/licence-audit.md`; upstream notices
  are never removed.

## Layers

1. **Branding** — name, logo, splash, icon (bootstrap, done).
2. **ECS simulation core** — Rust GDExtension `modules/tork_ecs/`
   (Bevy-inspired: sparse columns, generational handles, systems with
   priority, resources, events, change detection, deferred commands,
   native movement step, scene-tree bridge node).
3. **Export pipeline** — Android + Windows/Linux native first; web
   only for light demos (heavy simulation needs native power).
   See `docs/export.md`.
4. Later: world streaming/LOD ideas (Dagor-inspired, own code),
   Jolt physics check, save/load, day cycle — each its own module.
