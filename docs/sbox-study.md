# s&box study notes (2026-12-26)

Facepunch's s&box (`Facepunch/sbox-public`), cloned shallow
(`--depth 1`, branch `master`, commit
`3f413e98672152167727836128c53760fb609d3e`) for study at
`~/workspace/study/sbox-public` (outside this repo). Clone size
269 MB total (engine/ 72 MB, game/ 163 MB, ~33.7k files) — small
enough that no sparse checkout was needed.

## Licence (verified from primary sources in the clone)

- `LICENSE.md`: **MIT License, © 2025 Facepunch Studios Ltd** —
  the engine source in this repo (C# engine, editor, tooling,
  including the Borealis renderer) is MIT.
- Caveat 1 (README "License" section): certain **native binaries
  in `game/bin` are not MIT** — they are distributed under the
  s&box EULA. The native Source 2 core is not in this repo at
  all; setup downloads it as prebuilt binaries. So "s&box is MIT"
  is true for the managed source, not for the whole shipped
  product.
- Caveat 2 (`LICENSE.md` + README): third-party components are
  separately licensed, listed under `game/thirdpartylegalnotices/`;
  per-component checks would be required before any reuse.

**No s&box code has been copied** — ideas only, implemented in
our own modular Rust style, per project rules. The clone is
study material only; it is not built, run, or vendored.

## What s&box is, structurally

A C# (.NET) engine/editor/tooling layer over Valve's Source 2
native core. The managed side is split into many small projects
(`engine/Sandbox.*`, `engine/Borealis*`), each one concern:
compiling, hotload, filesystem, mounting, navigation, projects,
rendering bridge, services, UI, tools. That fine-grained project
split is itself the first lesson — it matches TorkEngine's
one-module-one-crate rule and shows it working at large scale.

## Borealis renderer

Borealis is s&box's own C# scene renderer (per
`engine/Borealis/README.md`): everything the game, editor and
panel apps draw goes through it, replacing reliance on the
native Source 2 renderer. Ideas worth studying:

1. **Renderer knows nothing about the scene graph.** Borealis
   owns render objects, visibility, lighting and frame recording,
   and draws through a host-supplied device contract
   (`GpuDevice`/`GpuContext`). A separate bridge
   (`Sandbox.Rendering`) mirrors GameObjects/scenes into it.
   The renderer is therefore testable and reusable without the
   engine around it — the same separation TorkEngine wants
   between `tork_gpu` and the Godot scene tree.
2. **Backend as a separate layer.** `Borealis.Vulkan` is the
   Vulkan implementation of the device contract (bindless
   tables, indirect draws, pipeline caches); `Borealis.Backend`
   adapts s&box content/materials/shaders to it; shaders are
   authored in Slang (`Borealis.Slang`, `Borealis.Shaders` with
   static combos/variants and SPIR-V reflection). Contract /
   backend / content-adapter is a clean three-way split.
3. **Frame = Collect → Prepare → Setup → Draw.** Collect queries
   a spatial tree with frustum + screen-size culling and groups
   visible objects by render feature; Prepare picks LODs, sorts
   runs, packs lights, writes transforms; only Setup touches GPU
   resources. Collect/Prepare are CPU-only, so they unit-test
   without a GPU. Shadow views go through the same
   collect/prepare path as the main view.
4. **Passes declare Reads/Writes; the planner culls.** Render
   layers are a plain ordered list, each declaring which frame
   resources it reads/writes. Planning drops producers nobody
   reads, and async-compute passes (contact shadows, AO) are
   scheduled beside independent graphics work with waits derived
   from the declarations. This is a render-graph without a
   heavyweight graph framework — very copyable as an *idea* for
   `tork_gpu`/`tork_postfx`.
5. **Clustered binning + GPU-driven direction.** Lights, probes
   and decals are binned in clusters; the backend has GPU-driven
   tables, meshlets, resident records and resident culling —
   the modern GPU-driven pipeline, built incrementally.
6. **No steady-state allocation, enforced by test.** Pooling by
   stable identity, no LINQ/iterators in hot paths, and a test
   (`CollectAndPrepareDoNotAllocate`) that fails if a frame
   allocates. Allocation discipline as a CI gate, not a hope.
7. **Renderer testing done seriously.** A headless recording
   device for unit tests, real-Vulkan tests with validation,
   and golden-image render tests (lab presets captured on
   Lavapipe, compared against approved images), plus a
   standalone lab app with one preset per feature. This is the
   model for verifying `tork_gpu` features headlessly in CI.
8. **Shadow system:** allocation, caching and time-slicing of
   shadow updates (`ShadowMapper`) instead of re-rendering every
   shadow every frame.

## Scene system

- **GameObject + Component** (Unity-style), not ECS: a
  `GameObject` holds components, tags, local/world transforms,
  prefab instance data, network identity and versioned
  serialisation (`GameObject.Version01/02` — explicit format
  migration files). Components cover animation, audio, camera,
  character controller, colliders/joints, lights, mesh,
  navigation, particles, post-processing, terrain, UI, VR,
  water, networking.
- **Scene as a system host:** `Scene` owns tick, camera,
  physics mode, navmesh, lightmap, object directory/index,
  editor hooks, profiling and metrics. `GameObjectSystem`s are
  scene-level systems that run over components — a middle ground
  between pure component callbacks and full ECS scheduling.
- **Prefabs** are first-class: prefab scenes, instance data,
  a prefab cache scene, and variable collections for
  parameterised prefabs.
- **Missing-component tolerance:** a `MissingComponent`
  placeholder keeps scenes loadable when code is absent —
  important for modding/UGC robustness.
- Lesson for TorkEngine: we keep Godot scenes + `tork_ecs` for
  simulation. The transferable ideas are versioned scene
  serialisation with explicit migrations, parameterised
  prefabs (fits `tork_data` templates feeding ECS spawn), and
  missing-component placeholders for mod content
  (`tork_modding`).

## Networking

Scene-level replication is built in, not bolted on
(`Scene/Networking/`, `Systems/Networking/`):

- **Sync variables** with attributes (`[Sync]`, quantized sync,
  interpolated sync vars), dirty-flag based, per-object network
  tables; **delta snapshots** for state replication.
- **RPCs** as attributes on methods (instance and static), with
  a generated invoker/wire layer.
- **Ownership model:** network spawn options, owner transfer,
  orphaned-object handling when an owner disconnects, host sync.
- **Session layer:** lobbies, lobby query, invites, party rooms,
  player info, user commands, transports (including WebSocket),
  message recording for debugging/replay.
- Lesson: this is the reference design for the queued
  `tork_net` replication layer — attribute/derive-driven sync
  in Rust (proc-macro or explicit registration), delta
  snapshots, ownership + orphan policy, and transport
  abstraction. Godot's multiplayer is weaker here; s&box shows
  the shape of a modern scene-replication API. (Deterministic
  rollback in `tork_rollback` is a different model; s&box is
  snapshot/interpolation based.)

## Editor and tooling

- The editor is a first-class product, not an afterthought:
  scene editor with inspector, gizmos, asset browser, console,
  shortcuts/preferences, plus dedicated editors — Hammer (map),
  ModelDoc/model editor, material editor, mesh editor, and
  graph editors (ActionGraph, AnimGraph, ShaderGraph) under
  `game/editor/`.
- **Hotload as a core feature:** game code compiles in-engine
  (`Sandbox.Compiling`) and hotloads into the running editor/
  game with instance upgrading (`Sandbox.Hotload`) — edit code,
  keep state. This is s&box's signature workflow advantage.
- **UI is web-tech inspired:** Razor components + SCSS-like
  styles (`Sandbox.UI`, `Sandbox.Razor`) for game and editor UI,
  rendered by the engine itself.
- **Mounting/UGC:** content mounting (`Sandbox.Mounting`,
  `game/mounts/`), projects/packages system, templates and
  samples in-repo — the engine is built around user-created
  games as packages.
- Lesson: we keep Godot's editor. Transferable ideas are
  hot-reload of data + systems without losing state (already
  queued), graph-editor patterns for `tork_scenetool`/
  sequencer work, and package/mount-based mod content.

## What applies to TorkEngine (priority order)

1. **Render-pass Reads/Writes planning** (Borealis layers) →
   `tork_gpu` / `tork_postfx`: declare pass inputs/outputs,
   cull unused producers, derive barriers/async overlap.
2. **Collect/Prepare/Setup/Draw split with CPU-only prepare**
   → testable culling/LOD/sorting without a GPU; allocation-free
   frame enforced by a test. Fits `tork_gpu`, `tork_hiz`,
   `tork_pso`, `tork_stream`.
3. **Headless recording device + golden-image tests** →
   CI verification for GPU features (Lavapipe-style), one lab
   preset per feature.
4. **Scene replication design** (sync vars, delta snapshots,
   RPC attributes, ownership/orphans) → `tork_net`.
5. **Renderer/scene bridge separation** → keep `tork_gpu`
   independent of Godot nodes; mirror, don't entangle.
6. **Versioned serialisation + missing-component placeholders
   + parameterised prefabs** → `tork_data`, `tork_modding`,
   `tork_scenetool`.
7. **Shadow caching/time-slicing, clustered light binning,
   GPU-driven/meshlet direction** → later `tork_gpu` phases,
   measured against budgets before adopting.
8. **Hotload with state preservation** → queued hot-reload of
   data + systems; s&box proves the workflow value.

## What we will not take

- Any s&box code (study only; our modules are original Rust),
  even though the managed source is MIT — project rule, and
  the native Source 2 binaries are EULA, not MIT.
- The C#/.NET + Source 2 foundation: TorkEngine stays
  Godot-based with Rust modules.
- GameObject/Component as the simulation model: `tork_ecs`
  remains the simulation core; components stay Godot-side.
- Razor/SCSS UI stack and Qt-based tool parts; we keep Godot's
  editor and UI.
- Steam/UGC platform services (lobbies, packages hosting) —
  design reference only, no dependency.
