# tork_ecs — ECS simulation core (Rust)

Bevy-inspired entity-component-system for TorkEngine, written in Rust
as a GDExtension (godot-rust), for large simulations where Godot's
scene tree alone is too heavy. Renderer/editor stay Godot's; this
module is simulation only. Per engine rules, all new TorkEngine core
code is Rust and modular — this is one module with a narrow interface.

## Design (taken from Bevy as ideas, implemented in our own Rust)

- **ECS + data-oriented storage** — each component type is a sparse
  column (`entity id -> Variant`); systems iterate only touched data.
- **Systems + schedule stages + priority** — callables
  `func(world, delta)`, ordered by (priority, registration).
- **Resources** — named singletons (clock, weather, economy).
- **Events** — send during a tick, readable until end of next run.
- **Change detection** — `changed_since(name, tick)`.
- **Deferred commands** — `queue_spawn`/`queue_despawn`, applied after
  the stage, safe from inside systems.
- **Native fast paths** — e.g. `step_movement(delta)` runs entirely
  in Rust over the position/velocity columns.
- **Bridge** — `TorkEcsNode` owns the world, runs the update schedule
  each frame; simulation never touches the scene tree directly.

Not taken: Bevy's wgpu renderer/Rust engine codebase. Bevy is
MIT/Apache dual-licensed; no Bevy code is copied here (see
`docs/licence-audit.md`).

## Safety properties

- 64-bit generational handles; stale handle after despawn + id reuse
  never resolves.
- Query results sorted by entity id: deterministic iteration.
- State behind a RefCell, no borrow held across system calls, so
  systems may call back into the world.

## Build and use

```sh
scripts/build-ecs.sh                       # cargo release -> bin/
scripts/install-ecs.sh /path/to/project     # -> addons/tork_ecs/
```

```gdscript
var world := TorkWorld.new()
var animal := world.spawn({&"position": Vector2.ZERO, &"hunger": 0.0})
world.add_system(&"hunger", func(w, delta):
    for handle in w.query([&"hunger"]):
        w.set_component(handle, &"hunger",
            float(w.get_component(handle, &"hunger")) + delta),
    &"update", 0)
world.run_schedule(&"update", delta)
```

## Measured performance (this machine, 2026-12-26, examples/bench)

- 10,000 entities: spawn 37 ms, native movement step 1.25 ms
- 50,000 entities: spawn 203 ms, native movement step 6.23 ms

For contrast the earlier GDScript prototype needed ~111 ms/step at
10k entities for the same work in script systems — the reason the
core is Rust. Numbers are regression tracking, not marketing claims.

## Honest limits

- Component values are Variants; no archetype packing or typed columns
  yet. Add only when bench numbers demand it.
- Linux x86_64 library built and smoke-verified locally; Windows and
  Android libraries build in CI (export workflow) — not yet verified
  on a real phone.
