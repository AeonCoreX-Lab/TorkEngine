# O3DE and Dagor deep study — rendering, physics, simulation

Study date 2026-12-30. Sources are the projects' own documentation
and licence files, read online and in the earlier shallow study
clones (`docs/o3de-study.md`, `docs/licence-audit.md`). Ideas only:
**no O3DE or Dagor code has been copied**; everything adopted is
reimplemented in TorkEngine's own modular Rust style.

## Licence verification

- **O3DE — Apache-2.0 OR MIT, at the user's option.** Dual licence,
  no royalties; contributions under both. Third-party components
  carry their own licences (including copyleft, e.g. Qt LGPLv3), so
  per-file checks would be required before any code reuse. We reuse
  none.
- **Dagor Engine — BSD-3-Clause** (Copyright (c) 2023, Gaijin
  Entertainment), open-sourced 2023:
  https://github.com/GaijinEntertainment/DagorEngine/blob/main/LICENSE
  First-party components (daScript, Quirrel, dag) and 100+
  third-party libraries carry separate licences that can differ
  significantly; console-platform code is not in the open release.
  We reuse none.

Both licences would permit code reuse with notices retained, but
project rule is stricter: study ideas, implement our own.

## O3DE — what is worth learning

### Rendering (Atom)

- **RHI/RPI split.** A low-level Render Hardware Interface abstracts
  Vulkan/DX12/Metal; the Render Pipeline Interface above it owns
  scenes, passes, materials and feature processors. One shading
  codebase, no platform `#ifdef` sprawl.
- **Data-driven pass system.** Pipelines are graphs of passes
  authored as JSON `.pass` templates (or C++), each declaring typed
  attachment slots — Input, Output, InputOutput — wired by
  connections. The scheduler derives barriers and transient
  attachment lifetimes from those declarations:
  https://docs.o3de.org/docs/atom-guide/dev-guide/passes/pass-system/
- **Main vs Low-end pipelines.** The same engine ships a desktop
  pipeline (SSGI/RTXGI, SSS, bloom, TAA, terrain) and a low-end
  mobile pipeline (those passes absent) as data, not code forks:
  https://www.docs.o3de.org/docs/atom-guide/dev-guide/render-pipelines/
- **Diffuse probe grid GI.** A volume of irradiance probes with
  real-time ray-traced or baked modes, probe spacing/bias controls,
  and an auto-select fallback when ray tracing is unavailable:
  https://www.docs.o3de.org/docs/user-guide/components/reference/atom/diffuse-probe-grid/
  Our `tork_gi` radiance-cascade solver covers this space with a
  different method; the transferable lessons are baked/real-time
  mode duality and graceful fallback, both already our tier policy.
- **Material types vs materials.** Shader+property layout defined
  once (`.materialtype`), instances carry values — the same split
  our material module follows.

### Physics and simulation

- **Abstract physics interface, pluggable backend.** Gameplay talks
  to AzPhysics; PhysX 5 is one Gem behind it (rigid bodies,
  heightfield/mesh colliders, joints, character controllers,
  ragdolls, scene queries). This validates our own shape: Jolt
  default, optional backends behind one interface, never a
  proprietary default.
- **Component-entity + EBus.** Entities are component containers;
  systems communicate through typed event buses instead of direct
  references. Our ECS covers storage/scheduling; a typed event-bus
  layer remains the main O3DE idea not yet adopted.
- **Gems.** Every feature is a self-contained package with explicit
  dependencies, enabled per project — the model our module registry
  and download-on-demand hub already follow.
- **Simulation-first extras**: ROS 2 robotics/sensor simulation,
  terrain + rule-based vegetation, prefab nesting with overrides,
  offline Asset Processor with dependency-aware caching. Relevant
  references for streaming/vegetation work; not adopted wholesale.

## Dagor — what is worth learning

### Rendering (daFrameGraph, daGI)

- **daFrameGraph.** A frame graph managing transient, temporal,
  CPU and GPU resources homogeneously: memory aliasing (including
  temporal resources), automatic barriers, global state management,
  and multiplexing (run the graph per eye/viewport). Nodes declare
  resources and usage in a declaration callback; execution callbacks
  run per frame:
  https://gaijinentertainment.github.io/DagorEngine/api-references/dagor-render/index/daFrameGraph.html
  and node declaration:
  https://gaijinentertainment.github.io/DagorEngine/api-references/dagor-render/index/daFrameGraph/declaringNodes.html
- **Large-world GI and contact shadows.** Dagor 5.0 shipped realtime
  GI plus short-range ray-traced contact shadows for 32x32 km
  destructible locations, with variance-clipping TAA and terrain
  displacement (mud/puddles by terrain type):
  https://gaijinent.com/news/205
  The lesson is budget discipline at scale: GI quality is a settings
  tier, contact detail comes from a cheap short-range pass, and
  terrain material response (wetness, ruts) is data-driven.
- **Clipmap terrain + texture streaming.** Toroidal heightmap
  clipmaps and view-driven texture streaming keep huge maps resident
  without pop-in; our terrain/streaming modules follow the same
  direction at zoo scale.

### Physics and simulation

- **Dagor ECS (daECS).** Data-driven templates are the only way to
  create entities; archetypes from component lists; generational
  entity ids; pure-function systems (`onUpdate`, `onEvent`,
  `performQuery`); tracked/replicated components with
  eventually-consistent network replication:
  https://gaijinentertainment.github.io/DagorEngine/api-references/dagor-ecs/dagor_ecs.html
  Template-only creation and schemeful (typed, versioned) events are
  the strongest ideas; our ECS has generational handles and
  archetypes, template manifests are queued.
- **Built-in + external physics.** Dagor ships its own physics
  (collisions, destruction, vehicle physics) and can plug external
  engines (Bullet/Jolt in-tree under their own licences). Same
  conclusion as O3DE: one interface, swappable backends.
- **daslang as the gameplay language** of a shipped AAA-scale
  engine — direct precedent for our daslang-default choice, and
  daFrameGraph itself is scriptable from daslang.

## What was implemented from this study

The two engines converge on one missing piece in TorkEngine: a
**data-driven frame graph**. Godot's compositor effects are ordered
by hand; neither barriers, dead-pass culling nor transient aliasing
are derived. New module `modules/tork_framegraph/` (own Rust, zero
dependencies):

- Typed resources (transient/history/imported) and passes
  (raster/compute/transfer, Read/Write/ReadWrite accesses,
  priority, enable/disable for quality tiers, side-effect flag).
- Compilation: named validation errors, transitive dead-pass
  culling, RAW/WAW/WAR dependency scheduling with deterministic
  tie-breaking, barrier derivation only at hazardous transitions.
- Transient aliasing: live-interval analysis plus greedy
  largest-first packing, with naive-vs-aliased byte accounting;
  history/imported storage is never reused.
- 10 tests, all passing (`cargo test --release`).

Honest limit: CPU-side graph compiler; no RenderingDevice backend
consumes the schedule yet. Wiring it under the compositor effects
is the next step, ahead of async-compute splitting and subresource
tracking.

## Queue (studied, not yet implemented)

1. Typed event bus over the ECS (O3DE EBus idea).
2. Template-manifest entity creation + schemeful versioned events
   (Dagor ECS idea).
3. Frame-graph multiplexing for multi-viewport/VR (Dagor) and
   pipeline-as-data quality tiers (O3DE Main/Low-end).
4. Baked/real-time GI mode duality with auto fallback (O3DE probe
   grid) on top of `tork_gi`.
