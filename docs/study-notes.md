# Engine study notes (2026-12-26)

Direction: study only the engines already cloned — Godot, Bevy,
Dagor, O3DE. No new engines. Ideas implemented in our own Rust;
code copied from none. Licences verified from the clones themselves
(see `docs/licence-audit.md`).

## Godot 4.8 (MIT) — the base
- Scene tree + nodes, editor, renderer, export presets: kept as-is,
  rebranded by patch layer (Brave model, pinned upstream).
- Weaknesses we fill: no ECS, no data-block content system, no world
  streaming, GDScript too slow for simulation hot loops (measured:
  ~111 ms/step at 10k entities vs 1.23 ms native).

## Bevy (MIT OR Apache-2.0) — ECS design
Studied: table vs sparse-set storage, tick-based change detection,
query archetype caching, schedule executors, run conditions, access
conflict detection, plugins, resources, events, commands.
Implemented in `tork_ecs_core`: all of the above except the true
multi-threaded executor (batch planning done; parallel iteration
inside systems via rayon). Queued: system sets with ordering edges,
observers/hooks, relationships.

## Dagor (BSD-3-Clause) — data-driven large worlds
Studied: blk data files driving content, ECS templates, world
streaming/LOD rings, data-driven everything, tools pipeline.
Implemented: `tork_data` (typed blocks, inheritance, hot-reload
diff), `tork_stream` (chunk grid, LOD rings, budgeted queues,
hysteresis). Queued: terrain heightmap streaming, asset dependency
graph, replication.

## O3DE (Apache-2.0 OR MIT) — modularity at scale
Studied from clone structure: Gems (self-contained feature modules
with own build/assets), Atom renderer passes, Asset Processor
(dependency-driven asset cooking), Prefab system, Script Canvas,
settings registry (.setreg layered config), PAL platform layer.
Lessons for TorkEngine:
- Module = crate + docs + tests + bench, independently removable
  (our modules/ layout already follows this; keep it strict).
- Asset pipeline with dependency graph is the biggest missing piece
  (queued in roadmap) — O3DE's Asset Processor is the reference.
- Layered settings registry idea fits `tork_data` (base + override
  layers) — queued.
- Prefabs = data templates + ECS spawn: our `tork_data` templates
  feeding `tork_ecs` spawn is the path; editor integration later.
Nothing taken from O3DE code; structure lessons only.
