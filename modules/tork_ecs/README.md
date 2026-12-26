# tork_ecs — ECS simulation core

Bevy-inspired entity-component-system for TorkEngine, built for large
simulations (animals, visitors) where Godot's scene tree alone is too
heavy. Renderer/editor stay Godot's; this module is simulation only.

## Design (what was taken from Bevy, what was not)

Taken:
- **ECS + data-oriented storage** — each component type is a sparse
  column (`entity id -> value`); systems iterate only the data they
  touch (`tork_world.gd`).
- **Systems + schedule stages** — plain callables `func(world, delta)`,
  run in registration order within a stage (`update`, or custom).
- **Plugins** — modular units with `build(world)` that register their
  own systems; each builds at most once per world (`tork_plugin.gd`).
- **Parallel iteration** — `parallel_each` over `WorkerThreadPool` for
  per-entity work (thread-safe, own-data writes only).

Not taken: Bevy's wgpu renderer and Rust codebase. Godot's renderer,
editor, Jolt physics and export pipeline remain the engine foundation.

## Safety properties

- Entity handles are 64-bit (generation << 32 | id); a stale handle
  after despawn + id reuse never resolves to the new entity.
- Query results are sorted by entity id: deterministic iteration order
  across runs and platforms.
- Simulation systems never touch the scene tree; `TorkEcsNode`
  (`tork_ecs_node.gd`) is the bridge that owns the world, runs the
  schedule each frame, and exposes component data to rendering nodes.

## Use in a game project

```sh
scripts/install-ecs.sh /path/to/game-project   # copies into addons/tork_ecs
```

```gdscript
const WorldScript := preload("res://addons/tork_ecs/tork_world.gd")
var world := WorldScript.new()
var animal := world.spawn({&"position": Vector2.ZERO, &"hunger": 0.0})
world.add_system(&"movement", func(w, delta):
    for handle in w.query([&"position", &"velocity"]):
        w.set_component(handle, &"position",
            w.get_component(handle, &"position")
            + w.get_component(handle, &"velocity") * delta))
world.run_schedule(&"update", delta)
```

## Honest limits (v1)

- GDScript implementation: fast enough to design against, not the final
  performance story. Hot columns can move to a C++ GDExtension later
  behind the same API when profiling on a real phone demands it.
- Component values are Variants; no archetype packing or change
  detection yet. Add only when a measured bottleneck asks for it.
- Verified by `examples/smoke` headless scenario: 1000 entities,
  movement + plugin hunger systems, parallel iteration checksum,
  despawn/stale-handle, bridge node (`ECS_SMOKE_OK`).
