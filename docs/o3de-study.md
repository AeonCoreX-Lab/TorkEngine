# O3DE study notes (2026-12-26)

Open 3D Engine (O3DE), the open-source successor of Amazon Lumberyard,
cloned shallow for study at `~/workspace/study/o3de` (outside this
repo). Licence verified in the clone's `LICENSE.txt`: **Apache
License 2.0 or MIT, at the user's option** (contributions under
both). Third-party components carry their own licences, including
copyleft ones (e.g. Qt under LGPLv3); per-file checks are required
before any code reuse. **No O3DE code has been copied** — ideas only,
implemented in our own modular Rust style, per project rules.

## Best features worth learning from

Priority order follows the project rule: first what Godot lacks, then
what O3DE does better.

### Missing or weak in Godot — highest value

1. **Component entity system with EBus.** Entities are containers of
   components; systems communicate through typed event buses (EBus)
   instead of direct references. Decoupled, data-driven, and built
   for very large entity counts. Our ECS covers storage/scheduling;
   a typed event-bus layer is the O3DE idea most worth adding.
2. **Gems — modular feature packages.** Every engine feature (terrain,
   vegetation, multiplayer, scripting) ships as a self-contained Gem
   with its own code, assets and dependencies, enabled per project.
   This is the modularity model TorkEngine modules should follow:
   one feature, one package, explicit dependencies.
3. **World streaming and large levels.** Levels are built for
   streaming in/out in pieces, with sector-based activation, so
   world size is not bounded by memory. Directly relevant to our
   streaming/LOD module plans.
4. **Terrain + vegetation systems.** Heightfield terrain with
   sculpting/painting tools and rule-based vegetation scattering
   (density by slope, altitude, surface type) at large scale.
   Godot has no built-in terrain editor; this is a known gap.
5. **Asset Processor pipeline.** Assets are processed offline into
   platform-ready forms by a dependency-aware pipeline with caching,
   instead of runtime import. Faster loads, reproducible builds,
   per-platform optimisation — matches our multiplatform target.

### Done better than Godot — second priority

6. **Atom renderer.** A modern, modular, data-driven renderer
   (render pipelines as data, feature processors, multi-threaded
   submission) targeting AAA-scale scenes. We keep Godot's renderer;
   the lesson is pipeline-as-data and feature-processor structure.
7. **Prefabs.** Nested, override-capable prefab instances with
   propagation of edits — stronger than Godot scenes for large
   shared content libraries.
8. **LOD and occlusion at scale.** Mesh LOD generation, HLOD-style
   merging for distant content, and occlusion systems designed for
   dense open worlds.
9. **Script Canvas + Lua.** Visual scripting graph alongside code,
   useful reference if TorkEngine ever adds visual scripting.
10. **Multiplayer framework.** Built-in replication with entity
    authority and relevancy — reference design if networking becomes
    a module.

## What we will not take

- O3DE code itself (study only; our modules are original Rust).
- Qt-based editor parts (LGPL obligations, and we keep Godot's
  editor).
- Its heavy build system and C++-only module model; our rule is
  modular Rust for everything we add.

## Candidate TorkEngine modules from this study

1. Typed event bus over the ECS (EBus-style, Rust).
2. Gem-style module packaging: manifest, dependencies, per-project
   enable/disable.
3. Sector world streaming with activation budgets.
4. Terrain + rule-based scatter module.
5. Offline asset-processing pipeline with cache and per-platform
   outputs.
