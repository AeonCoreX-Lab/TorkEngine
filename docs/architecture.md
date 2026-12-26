# TorkEngine architecture

## Model: Brave-style patch layer over pinned Godot

- Upstream Godot is pinned by tag + commit in `upstream.json`; its source is
  fetched into `upstream/` at build time and never vendored into this repo.
- Every TorkEngine change to upstream code is a numbered patch in `patches/`,
  kept as small as possible so upstream updates re-apply cleanly.
- Branding assets live in `branding/` and overlay upstream files at apply
  time (splash, app icon); the engine name/short-name/website change is
  `patches/0001-torkengine-branding.patch` (`version.py`, help copyright).
- New engine capability should prefer, in order: (1) a GDExtension/module
  that needs no upstream patch, (2) a small patch, (3) a larger patch only
  when the first two cannot work. This keeps the fork maintainable long-term.

## Planned layers (not yet built)

1. **Branding** — done in bootstrap (name, logo, splash, icon).
2. **ECS simulation core** — Bevy-inspired entity/component storage for
   large simulations (animals, visitors), exposed to GDScript; heavy parts
   in C++ (GDExtension or module), game logic in GDScript.
3. **Zoo building tools** — terrain/path/fence/habitat tools inside the game
   (the game's building system is its editor).
4. **Export presets** — Android + Windows/Linux native first; web only for
   light demos (heavy simulation needs native power).

## Rules

- Modular always: no giant single files; each system its own module.
- Upstream copyright/licence notices are never removed.
- Game source built on TorkEngine stays closed; engine patches stay in this
  repo under MIT.
