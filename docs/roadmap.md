# TorkEngine roadmap

Engine first, game later.

Direction: PC-level engine capability first, while games built with
it stay multiplatform-optimised (Android/Windows/Linux export
pipeline kept working from the start, performance budgets measured).

## Phase 0 — bootstrap (done)
- [x] Repo, upstream pin (Godot 4.8-stable), branding patch + assets
- [x] Fetch/apply/build/smoke scripts, headless smoke project
- [x] MIT licence + Godot attribution (LICENSE.md, NOTICE.md)
- [x] Licence audit: Godot MIT, Bevy MIT/Apache, Dagor BSD-3,
      EdenSpark proprietary Terms (`docs/licence-audit.md`)
- [x] Brave model verified: patch layer + pinned fetch, no vendoring
- [x] Full editor build verified in CI (build-linux success in CI)

## Phase 1 — engine core
- [x] ECS core, real implementation: archetype/chunk storage, typed
      query + parallel iteration, schedule, resources, events, change
      detection, deferred commands, plugins (`tork_ecs_core`, 7 tests)
      + Godot binding crate; bench 100k entities 0.30 ms/step serial
- [x] Export pipeline verified: Linux + Windows + Android APK in CI
      (export run success in CI; Android APK debug-keystore signed
      in CI, real release needs own keystore; on-device playtest
      verified)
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
- [x] Public release: repository public, v0.1.0 pre-release published


## Feature priority

Best of Bevy + Dagor, real implementation only. Order: first what
Godot does not have, then what beats Godot, then new ideas.

Godot-missing, done: ECS core (`tork_ecs`), data-driven content
blocks (`tork_data`), world streaming + LOD rings (`tork_stream`),
asset dependency graph (`tork_assets`).
ECS run conditions + parallel batch planning done. Godot-missing, queued:
terrain heightmap streaming,
network replication layer, in-engine profiler overlay.
Better-than-Godot, queued: parallel system executor with access
conflict detection (Bevy-style), deterministic simulation mode,
hot-reload of data + systems. The executor takes an explicit
task-graph form (RavEngine/Taskflow study): ECS,
render-prep and audio work declared as a dependency graph over
`tork_tasks`, so cross-domain parallelism is scheduled and
profiled as one graph instead of three ad-hoc thread pools.

## Module expansion plan

Order of steps; each module: licence verified from source first,
real implementation, tests/benchmarks, English docs, registry
entry in `tork_modules`. Nothing here is claimed integrated
until its registry status says so.

### Step A — foundations first (done)
1. **FFI batch bridge** — done: `modules/tork_bridge` (command buffer,
   generational handles, C ABI + header, 8 tests). Original plan: batched C/C++ FFI calls (one crossing per
   system batch, not per entity) so Bullet/PhysX/Steam Audio/
   libpd/SoLoud backends do not pay per-call overhead.
2. **Physics feature flags** — done: Cargo features + runtime
   `Backend` selection in `tork_physics`, default Jolt. Original plan: every physics backend behind a
   Cargo feature + runtime selection; default stays **Jolt**,
   others opt-in per game type (Rapier done; Bullet, Avian,
   ReactPhysics3D, Newton, PhysX queued).
3. **Licence caution (standing rule)**: NVIDIA FleX (proprietary
   EULA) and Intel XeSS (Intel Simplified Software License,
   binary-only) are **never defaults** and never required;
   own PBF/XPBD and FSR paths come first. Same caution for any
   non-open component (e.g. Steam Audio prebuilt IPP).
   Licence is checked per backend/platform, not just per repo
   (DiligentEngine study: Apache-2.0 core, but its
   Metal backend is commercial-licence only — a repo-level
   licence check would have missed that).

### Step B — data and assets
4. **Assimp** — done: `modules/tork_import` (native OBJ/glTF
   core + Assimp FFI behind `assimp` feature). Licence
   BSD-3-Clause verified, pin v6.0.6; FFI verified against a
   locally built static libassimp.
5. **FlatBuffers / Cap'n Proto** — done: `modules/tork_serial`.
   Bench measured (10k entities): Cap'n Proto faster/smaller,
   FlatBuffers shipped for verifier + stable public API;
   capnp codec kept behind `capnp-eval` feature. Licences
   verified: FlatBuffers Apache-2.0, Cap'n Proto MIT.
6. **zstd** — done: `modules/tork_compress` unified zstd+LZ4 API +
   save-pack container (10 tests).

### Step C — editor and tools
7. **Dear ImGui + ImGuizmo** (debug/editor UI, gizmos) —
   licences to verify (expected MIT); dev/editor builds only.
8. **Headless CI test runner**: run module tests + Godot smoke
   + export checks headlessly in CI on every push.
9. **Crashpad / Sentry** (crash reporting) — licences to verify
   (Crashpad expected Apache-2.0; Sentry SDK expected MIT, but
   the Sentry server is not open source — self-host caution).

### Step D — gameplay systems
10. **Detour TileCache** (Recast/Detour dynamic navmesh tiles) —
    licence to verify (expected zlib).
11. **ThorVG / RmlUi** (vector UI / HTML-CSS game UI) — licences
    to verify (expected MIT); evaluate against Godot Control.
    (RavEngine uses RmlUi + SVG in production
    shape; merged here, no separate entry.)
12. **Wasmtime / LuaJIT modding** (sandboxed game mods) —
    licences to verify (Wasmtime expected Apache-2.0 with LLVM
    exception; LuaJIT expected MIT); sandbox limits documented
    before any mod loading ships.

### Step E — performance
13. **mimalloc** (allocator) — licence to verify (expected
    MIT); adopt only if bench shows a real win on our workloads.

### Study list additions
- **Horde3D** — study only for now: lightweight renderer that
  proven on budget phones in shipped titles. Licence
  **EPL-1.0** (verified, horde3d/Horde3D); static linking
  allowed, improvements to Horde3D itself must be shared back.
  Its scene editor is GPLv3 — never take editor code. Study
  targets: pipeline/shader structure, crowd/animation
  rendering, mobile performance choices. Ideas in own style.
- **OpenAL Soft** — optional audio backend. Licence
  **LGPL-2.0-or-later** (verified, kcat/openal-soft; default
  HRTF dataset Apache-2.0). Optional only, dynamic linking,
  never a required/default dependency; Godot audio + Steam
  Audio/SoLoud paths come first.

### Performance/rendering lessons (Payback 3 study)
Queued as engine features, own implementation, measured before
any claim:
- **Dynamic resolution + TAA**: render scale adapts to frame
  time budget; temporal anti-aliasing on the scaled target
  (pairs with FSR/XeSS compositor passes, never requires them).
- **Precompiled shader pack + loading pack**: shaders compiled
  at export/cook time into a pack; first-load pack with the
  assets needed for the first playable frame, rest streamed.
  Editor side: incremental shader recompilation (only changed
  shaders/permutations rebuild, RavEngine study);
  our GLSL/SPIR-V path stays — DiligentEngine's HLSL-everywhere
  discipline is borrowed as validation rigour, not as a language
  switch.
- **Texture group atlas + ASTC + mip hints**: group textures by
  use into atlases, ASTC compression on mobile, per-texture mip
  bias/streaming hints in the asset pipeline (`tork_assets`).
- **Occlusion culling + BVH + quadtree**: BVH for raycast/
  visibility queries, quadtree for 2D spatial partitioning,
  occlusion culling feeding the RVT page requests
  (`tork_deform` pages) and world streaming (`tork_stream`).
  GPU-driven form (RavEngine study, validating the
  Borealis/meshlet direction): one compute cull pass doing
  frustum + depth-pyramid (Hi-Z) occlusion + LOD selection,
  writing indirect draw commands — no CPU per-object draw
  submission. CPU references exist (`tork_hiz`, `tork_meshlet`);
  the instance form is now dispatched on RenderingDevice
  (`tork_hiz::instance` + `gpu/tork_instancing_rd.gd`:
  frustum + Hi-Z cull, scan, deterministic indirect
  compaction, lavapipe parity-asserted in CI). Scene-draw
  consumption is wired (`gpu/tork_indirect_draw_rd.gd`: one
  `draw_list_draw_indirect` over the compacted commands,
  per-instance records fetched via visible IDs from the
  BufferedVRAM consumer; demo scene draws into the scene
  colour/depth, offscreen pixel counts asserted on lavapipe).
  Queued: LOD selection in the cull pass, meshlet-form
  dispatch, production material/lighting on the indirect path,
  and measured real-device frame-time proof.
  Clustered lighting is NOT rebuilt: Godot Forward+ already
  owns it (see `docs/borealis-study.md`).
- **Morph / reduced LOD**: morph-target LOD and aggressively
  reduced far LODs (meshoptimizer pipeline already integrated).
- **Opus voice**: Opus codec for voice chat (licence to verify
  from source before integration; expected BSD-3), over the
  networking module.

## Module on/off — two tiers

Heavy native/GPU backends are compile-time feature flags
(off = not built); ordinary modules toggle at runtime from
an editor tick with no rebuild; export ships only enabled
modules. Implemented in `tork_modules::toggle`
(`ModuleSet`, config round-trip, export manifest, compile
flags; 5 tests). Full rule: `docs/module-toggles.md`.

## Step B verification (docs/step-b-verification.md)

- Terrain3D pin: `v1.1.0-stable` @
  `629bbd65526bbdc3d1aa371840c7028055c30b02`, MIT, Godot
  4.5-4.8+ — first line usable on our 4.8 pin.
- ozz-animation 0.17.0, MIT verified; runtime C++17-only,
  FBX off, bridge via `tork_bridge` C ABI. Queued.
- Steam Audio 4.8.1, Apache-2.0; IPP is prebuilt-only —
  build pinned source with IPP off, opt-in, never default.
  Queued.

## Milestone — core systems
- Steam Audio: `modules/tork_audio_spatial` pure-Rust spatial
  fallback (11 tests) + `steam-audio` FFI feature (type-checked;
  native IPP-off source build still queued, never default).
- ozz-animation: `modules/tork_anim` pure-Rust sampling/blend/IK
  (9 tests) + ozz FFI shim; native 0.17.0 runtime built and run
  in smoke (batch sample + IK).
- Terrain3D smoke verified: `examples/terrain3d_smoke`
  TERRAIN3D_SMOKE_OK on official Godot 4.8 headless (branded
  Tork binary re-run queued).
- Editor customisation: `editor/tork_editor_plugin` module panel
  (two-tier ticks), ECS inspector (snapshot JSON), Tork theme/logo.
- enkiTS-style scheduler `modules/tork_tasks` (13 tests) and
  Detour TileCache-style `modules/tork_nav` (10 tests), own code.
- Registry: 36 modules.

## Production layer

Queued after the current module steps, in this order. Each item:
licence verified from source first, real modular implementation,
tests/benchmarks, English docs, registry entry. One renderer only
(Godot RenderingDevice + custom render-pass Gems); FleX/XeSS never
defaults; default physics stays Jolt.

1. **In-editor mesh modeling (Manifold)** — CSG/Boolean level
   blockout inside the editor, faster and more robust than Godot's
   built-in CSG. Manifold licence to verify from source (expected
   Apache-2.0) before integration; compile-time tier.
2. **PCG graph** — node-based procedural scatter graph in the
   editor over FastNoiseLite/WFC (`tork_procgen`): drag-and-drop
   hills, rocks, foliage, spline roads/rivers. Runtime tier core,
   editor graph as plugin.
3. **Cinematic sequencer + camera rig** — multi-track timeline
   (camera cuts, facial animation, audio, particle events) beyond
   AnimationPlayer; spring-arm procedural camera with trauma shake
   and collision avoidance.
4. **IK retargeting / control rig** — full-body IK retargeting
   layer over the ozz-animation pipeline (`tork_anim`) so one
   animation fits different character/animal proportions.
5. **PSO cache / shader pre-warming** — Vulkan pipeline state
   objects compiled before gameplay (background pre-warm + disk
   cache) so first-use effects never stutter. Pairs with the
   precompiled shader pack above.
6. **Async texture mip streaming** — camera-distance-driven mip
   residency: high mips stream in near, VRAM freed far; builds on
   Basis/KTX2 (`tork_basis`) and texture group atlases.
7. **Material parameter collection** — global shader parameter
   system (rain, wind, ground wetness) every material reads, so
   weather changes need no per-object shader edits. Pairs with
   RVT deformation (`tork_deform`).

Scope guardrails (standing): optional Gem off = engine still
builds; zero per-frame heap allocation in the game loop; Rust ECS
<-> Godot C++ data crosses only through the one FFI batch bridge
(`tork_bridge`).

## Milestone — extended systems
- Basis/KTX2: `modules/tork_basis` KTX2 parse/write+validate,
  ETC1S/UASTC detection, transcode target ladder (ASTC/BC7/ETC2/
  RGBA32), atlas packers, mip-streaming hints (14 tests). Native
  Basis codec FFI queued behind `basis-ffi` feature.
- FSR compositor: `modules/tork_upscale` quality modes, dynamic
  resolution controller, Halton jitter, parameter validation,
  pass descriptor (16 tests; XeSS opt-in enforced in code, never
  default) + `examples/fsr_compositor` CompositorEffect pass.
  AMD FSR 3.1 SDK dispatch proven on lavapipe (CPU Vulkan) in
  CI; real-GPU run verification and RenderingDevice wiring
  queued.
- Avian backend: upstream avian3d is bound to Bevy ECS, so
  `tork_physics` ships an own ECS-style XPBD rigid-body backend
  (`AvianStyleWorld`, honest naming, 5 tests) behind the opt-in
  `avian` feature. Default physics stays Jolt.
- Steam Audio native CI: `.github/workflows/steam-audio.yml`
  (manual dispatch, pinned ubuntu-24.04, v4.8.1 source, IPP off,
  symbol/IPP-linkage checks, link test). First dispatch pending;
  never default, no prebuilt IPP binary.
- Registry: 36 modules, 27 integrated.

## Milestone — production systems
- Manifold licence verified Apache-2.0 (elalish/manifold). Own
  modeling core `modules/tork_modeling` (8 tests): primitives,
  extrusion, lathe, SDF booleans, marching-tetrahedra extraction.
  Manifold FFI queued, compile-time tier.
- PCG graph `modules/tork_pcg` (10 tests): DAG nodes noise/mask/
  scatter/spline/filter/jitter/merge, deterministic. Editor UI queued.
- Sequencer `modules/tork_sequencer` (10 tests) + camera rig
  `modules/tork_camera` (8 tests): multi-track timeline, spring-arm,
  trauma shake, collision shortening.
- IK retargeting `modules/tork_retarget` (9 tests): bone mapping,
  proportion scaling, FABRIK + two-bone IK over tork_anim.
- PSO cache `modules/tork_pso` (16 tests): stable keys, budgeted
  pre-warm, disk manifest. RenderingDevice wiring queued.
- Async texture streaming `modules/tork_texstream` (14 tests):
  mip residency, VRAM budget LRU, prioritised requests over tork_basis.
- Material parameters `modules/tork_material` (13 tests): typed
  globals, dirty generations, std140 packing, weather presets.
- GI `modules/tork_gi` (49 tests): Brixelizer-style sparse SDF
  bricks with two world-space tiers over the same voxelised
  mesh — 3D radiance cascades and the two-level radiance-cache
  GI (per-brick 4^3 radiance texels injected from lit output,
  screen probes traced through the bricks, L2 SH irradiance
  cache with propagation/hysteresis, diffuse+specular resolve),
  own implementations of the published techniques.
  Runtime tier choice (WickedEngine study, which
  ships DDGI + Surfel GI + VXGI + SSGI selectable at runtime):
  one GI interface (`tork_gpu::GiMode`: ScreenSpace / Cascade /
  Brixel / Ssgi / CascadeSsgi / BrixelSsgi) with quality tiers
  selectable per project/device at runtime, one standardised
  default (screen-space gather) — tiers are a scalability
  ladder, not competing GI systems. The runtime choice contract
  is implemented in `tork_gpu::gi_tier` (Low/Medium/High/Ultra
  ladder over the modes, cascade-vs-brixel preference, hard
  device/project caps, VRAM gates, budget cap with honoured
  user override, recorded downgrade reasons, planning cost
  model, frame-time switcher with hysteresis/dwell, stable
  debug line; 12 contract tests). Measured cost landed on top:
  `tork_gpu::gi_cost` (timestamp-sample summaries, provenance,
  calibration into selection, switcher GI-budget gates) with
  the harness measuring all six modes on lavapipe in CI
  (`docs/gi-measured-cost.md`). Both world tiers are wired
  in the RenderingDevice harness and dispatch on Mesa lavapipe
  in CI with lit readback assertions; no tier is claimed
  real-GPU proven until a real-GPU cost table is recorded.
- Flow `modules/tork_flow` (9 tests): grid fluid CPU reference;
  Flow proprietary — never default, licence review before upstream.
- Motion matching `modules/tork_motion` (8 tests): database,
  KD-tree search, PCA projection, inertialisation; no LAFAN1 data.
- Physics backends: Bullet/ReactPhysics3D/Newton/PhysX-style own
  implementations behind feature flags in tork_physics (28 new
  tests, all-features 39); default stays Jolt, upstream linking
  needs licence verification first.
- Registry: 44 modules, 39 integrated. Remaining queued/addon:
  LimboAI, Yarn Spinner, Terrain3D (addons), XeSS, FFT Ocean Compute.

## Milestone — next-generation systems
18 new own-implementation Rust modules (205 tests + 6 doctests),
registry 44 -> 62 modules, 39 -> 57 integrated. Default physics
stays Jolt, one renderer (Godot RenderingDevice), FleX/XeSS never
default. GPU/editor wiring is queued wherever a module is a CPU
reference — no GPU run is claimed.

- Rendering/platform: `tork_hiz` Hi-Z occlusion + visibility buffer
  + indirect compaction (22), `tork_postfx` contact shadows/CAS/
  SSGI contract (18), `tork_input` buffering/remap/haptics (18),
  `tork_scalability` hardware auto-tier (15), `tork_access`
  localization/accessibility (18; shaping stays HarfBuzz-class),
  `tork_scenetool` scene diff/asset locks (12).
- Gameplay simulation: `tork_vehicle` simcade Pacejka/brush tire +
  drivetrain + assists over Jolt (11; Open-Car-Dynamics/Chrono are
  references only, no code taken), `tork_rollback` snapshot/
  prediction/replay (7), `tork_structure` structural integrity (8),
  `tork_perception` perception + EQS (9), `tork_ragdoll` active
  ragdoll PD layer (9), `tork_quadruped` 4-leg IK/gait/momentum (10).
- World/content: `tork_ecosystem` utility/GOAP/24h routines/abstract
  background sim (7), `tork_foliage` bending buffer + fire CA +
  regrowth (7), `tork_persist` persistent world/encounter director/
  limb damage (8), `tork_vfs` ChaCha20+HMAC pack + delta patch (8;
  unaudited crypto, key management queued), `tork_music` interactive
  music/DSP reference (8), `tork_particle` particles/ribbons/2D
  skeletal (10; compute port queued).
- Core vs genre rule recorded: core foundation modules default on;
  genre Gems toggle per project (two-tier toggle); duplicates of
  Godot built-ins (HarfBuzz/ICU text, audio bus) are not rewritten,
  and only one GI path is standardised long-term. Optional physics
  backends stay optional; default is Jolt.

## Milestone — genre systems (open-world / wuxia / flight / city)
12 new own-implementation Rust modules (112 tests, all passing),
registry 62 -> 74 modules, 57 -> 69 integrated. Default physics
stays Jolt, one renderer (Godot RenderingDevice), FleX/XeSS never
default. CPU references/logic layers — GPU/editor wiring queued,
no GPU run claimed. No external code copied; named projects are
concept references with licence verification required before any
upstream use.

- Ananta/urban: `tork_npr` anime/NPR shading reference (11),
  `tork_traversal` parkour/grapple/prop-to-physics (11),
  `tork_city` procedural city + lane-graph traffic + vertical
  streaming cells (11).
- Wuxia: `tork_clothhair` spring-bone cloth/hair (9),
  `tork_qinggong` wall-run/water-skim/aerial dash (9),
  `tork_combat` hit-stop/parry/chi telekinesis (10),
  `tork_social` reputation/crime/bounty/professions (10).
- Flight-sim profile: `tork_flight` blade-element aero, floating
  origin, atmosphere parameters (8); JSBSim (LGPL) and Cesium
  Native are optional compile-time profile entries, verify
  licence before linking, never default.
- GTA/mega-city: `tork_crowdvat` VAT/impostor crowd LOD (8)
  — far-impostor + cluster-LOD extension (WickedEngine
  study): the same impostor technique generalised
  from crowds to far terrain/props/vegetation, and meshlet
  clusters (`tork_meshlet`) given a cluster-LOD hierarchy so
  distant zoo terrain and props collapse to impostors/clusters
  instead of full geometry. CPU contract implemented:
  `tork_crowdvat::far_impostor` (octahedral descriptor,
  screen-space-error full/cluster/impostor/culled selection,
  hysteresis + crossfade, screen-size budget) and
  `tork_meshlet::cluster_lod` (validated hierarchy, error-budget
  cut selection, per-node hysteresis, hierarchy planner with a
  documented conservative error bound), sharing one screen-error
  formula so transitions agree. Instanced impostor submission
  landed (`tork_crowdvat::impostor_submit` + Godot MultiMesh
  billboard consumer, lavapipe-asserted cut/batches/demo draw).
  Still queued: simplification cook filling parent geometry +
  measured error, cook-time impostor generation in the asset
  pipeline, and measured draw-call/frame-time proof on a real
  device,
  `tork_crash` vehicle vertex deformation + breakable joints (8),
  `tork_wanted` witness/wanted/perimeter AI (9),
  `tork_megacity` predictive streaming, buoyancy, interest
  management (8).

## Milestone — genre systems (shooter / survival / tactical)
6 new own-implementation Rust modules (143 tests + 3 doctests, all
passing), registry 74 -> 80 modules, 69 -> 75 integrated. Default
physics stays Jolt, one renderer (Godot RenderingDevice), FleX/XeSS
never default. Research-first: primary sources cited in each README
(EA Battlefield Labs, Holling 1959, Kavan dual-quaternion, Macklin
XPBD, Riot/Valve netcode blogs, RFC 6716); no external code copied.
Proven tech is reused where it exists (Godot/Jolt/addons); own
implementation only where nothing ready exists or licence blocks.
CPU logic layers — GPU/editor/net wiring queued, no GPU run claimed.

- Battlefield: `tork_destruction` apple-core tactical destruction,
  rubble cover, debris budgeter (18); `tork_kinesthetic`
  drag-revive, weapon mounting, hitch-ride (20).
- RDR3/Palworld: `tork_ecology` food chain, migration, world
  evolution, muscle deformation, weathering (30 + doctest);
  `tork_base` job-board/logistics, capture/breeding, off-screen
  production, delta replication (26).
- Valorant: `tork_compnet` 128-tick, lag-compensation rewind,
  anti-wallhack visibility, spray/counter-strafe (25 + doctest);
  `tork_replay` replay codec, observer/x-ray, input pacing, voice
  framing (24 + doctest; no Opus codec, framing only).

## Physics upstream + queued addons
Proven tech reused first; own implementation only where nothing
ready exists or licence blocks. Default physics stays Jolt; every
upstream backend is opt-in, none default.

- Avian `avian3d =0.8.0` (MIT OR Apache-2.0) build-verified 5/5;
  Bullet tag `3.25` (zlib, Extras excluded) build-verified 5/5;
  ReactPhysics3D `v0.10.2` (zlib) build-verified 5/5; Newton
  Dynamics `v4.02` (zlib) build-verified 5/5. All via own FFI
  bridges, pinned-tag fetch at build time, no upstream code copied.
- NVIDIA PhysX `ovphysx-0.8.1` (source Apache-2.0; prebuilt binary
  under NVIDIA Omniverse terms): bridge compiles against pinned
  headers, SDK build/link/run NOT verified; source-built SDK via
  `TORK_PHYSX_DIR` required, NVIDIA binaries never shipped,
  optional only, never default.
- LimboAI v1.9.0 (MIT) smoke-verified on Godot 4.8 headless;
  Yarn Spinner GDScript alpha (YSPL, fetch-on-demand) smoke-verified,
  shipping path is upstream C# (MIT, .NET build).
- FFT Ocean compute shaders SPIR-V compile-verified (GPU dispatch
  queued); FSR 3.1 SDK v1.1.4 dispatch descriptors + FFI (MIT);
  XeSS v3.0.2 descriptor-only, Intel Simplified licence, never
  default, no Linux/Android Vulkan library.

## Production wiring
GPU/editor/net wiring, asset pipeline and a playable slice so a
production game can start. Registry 80 -> 82 modules, 76 -> 78
integrated. Default physics stays Jolt, one renderer (Godot
RenderingDevice), FleX/XeSS never default.

- GPU: `modules/tork_gpu` frame graph (20 tests + doctest) and
  `gpu/` CompositorEffect harness; Hi-Z/foliage/particle compute
  shaders SPIR-V compile-verified, dispatch needs a real GPU.
  Frame-graph hardening queued (DiligentEngine study): automatic resource-state tracking/transitions
  between passes, shader-resource binding grouped by update
  frequency (per-frame / per-pass / per-object), multithreaded
  command generation, and validation-layer-clean runs as a CI
  gate. Bindless + mesh-shader paths stay an optional hardware
  tier over the indirect-draw path, never a requirement.
- Editor: PCG graph dock + sequencer timeline dock; plugin harness
  47/47 headless.
- Session: `modules/tork_session` save/replication/interest
  (16 tests) over `tork_net`.
- Playable slice `examples/playable_slice` headless self-test
  `PLAYABLE_SLICE_OK collected=5/5`; asset pipeline
  `scripts/asset-pipeline.py` + `docs/asset-pipeline.md`.
- Steam Audio CI first dispatch failed (wrong script directory
  `core/` vs `core/build/`); workflow fixed; native IPP-off build + link test CI success at ebd8ff4 (AVX off: -fabi-version=6 breaks GCC 13 libstdc++).
- See `docs/production-readiness.md` for the honest usable-now vs
  needs-device split.

## Allocator / modding / debug / scripting
Registry 82 -> 86 modules, 78 -> 82 integrated. Default physics
stays Jolt, one renderer, FleX/XeSS never default.

- `tork_alloc`: mimalloc opt-in global allocator (MIT verified,
  feature default off) + arena/pool/generational-handle/scratch
  allocators and budgets (14 tests off / 16 on).
- Crash reporting in `tork_crash` (17 tests): panic hook,
  breadcrumbs, consent-gated upload payload, redaction, atomic
  on-disk queue. Crashpad Apache-2.0 verified; Sentry client MIT,
  server FSL — own implementation, no minidump yet.
- `tork_modding` (19 tests): deterministic sandboxed bytecode VM,
  fuel/memory/call limits, host whitelist, manifest permissions.
  Wasmtime (Apache-2.0 WITH LLVM-exception) and LuaJIT (MIT)
  verified as optional future backends, not linked.
- `tork_debugui` (30 tests): immediate-mode debug overlay, ECS
  inspector, perf graphs, gizmos, draw-list layer (GPU wiring
  queued). Dear ImGui / ImGuizmo MIT verified as references.
- `tork_daslang` (16 tests): optional daslang scripting host
  (BSD-3-Clause verified from upstream LICENSE, attribution
  required), manifest/bindings/hot-reload/sandbox limits;
  native SDK build/link queued, never default scripting.
- CI: `build-linux` success and new headless `module-tests`
  workflow success; Steam Audio native IPP-off build + link test CI success at ebd8ff4.

## Quirrel / Lua scripting + s&box study
Registry 86 -> 88 modules, 82 -> 84 integrated.

- `tork_quirrel` (20 tests): optional Quirrel host layer,
  MIT verified from upstream COPYRIGHT (Squirrel fork,
  attribution required); native VM build/link queued.
- `tork_lua`: real sandboxed Lua 5.4.7 via mlua (both MIT
  verified), feature default off, no os/io/package/debug,
  instruction/memory limits, host whitelist.
- Study: Facepunch sbox-public cloned shallow to
  `~/workspace/study/sbox-public` (269 MB); MIT for C#
  engine/editor/Borealis renderer, native Source 2 binaries
  under s&box EULA and not in repo. Ideas in
  `docs/sbox-study.md`; no code copied.
- Borealis deep study: `docs/borealis-study.md` (GPU-driven
  visibility, visibility buffer, Slang, render thread; ideas for
  tork_hiz/tork_gpu, no code copied).
- Professional English README with logo, registry summary,
  build/export, licence/attribution and honest limits.


## Native SDK/VM linking

All pins licence-verified from primary sources at the pin;
each item source-built on pinned ubuntu-24.04 in its own
manual-dispatch `native-*` workflow with a real link/run smoke
test. Default physics stays Jolt, one renderer (Godot
RenderingDevice), FleX/XeSS never default.

- daslang (daScript v0.6.5, BSD-3-Clause): native SDK linked
  behind `daslang-ffi`, interpreter compile/host-call/run;
  **default enabled, GDScript stays on alongside**. AOT/JIT
  not linked (explicit error, no silent downgrade).
- Quirrel (pinned commit 8d091e38, MIT): native VM linked
  behind `quirrel-ffi` via SqModules (math/string native
  modules only, host functions via `tork_host` import);
  compile/call/class/generator/GC proven. Never default.
- PhysX (`ovphysx-0.8.1`, Apache-2.0 `physx/` source):
  source-built CPU-only static SDK, bridge linked, upstream
  contract tests pass. Optional only; NVIDIA prebuilt
  binaries never used or shipped.
- FSR 3.1 (FidelityFX SDK v1.1.4, MIT): upscaler component +
  Vulkan backend source-built (`-fshort-wchar` for the SDK's
  designed ABI) and linked behind `fsr-sdk`; CPU entry points
  proven; shader blobs generated by own glslang +
  SPIR-V-reflection generator (`native/gen_fsr_blobs.py`, no
  FidelityFX_SC); temporal dispatch proven on Mesa lavapipe
  (CPU Vulkan, two frames + readback) in `native-fsr` CI.
  **Limit:** lavapipe is not a real-GPU visual/performance
  proof, and in-engine dispatch still needs native Vulkan
  handles from RenderingDevice. XeSS stays descriptor-only,
  never default, no Intel binary fetched.
- Basis Universal (v2_50, Apache-2.0): codec linked behind
  `basis-ffi`; ETC1S/UASTC encode + KTX2 transcode proven.
- Manifold (v4.0.0, Apache-2.0): exact CSG behind
  `manifold-ffi`; own SDF core stays the default backend.
- libpd (0.16.1, BSD-3-Clause) + SoLoud (pinned commit,
  zlib/libpng): patch render / sample mix proven behind
  `libpd-ffi` / `soloud-ffi`; own synth stays default tier.

## Technology evaluation — reconciled status

Every evaluated technology item, reconciled against what
already exists. Status is one of done / in-progress /
queued / already-covered-by-X. Licence rule for all of them: open
source required, verified from source before integration; copyleft
components are optional compile-time/dynamic-link only, never
default; proprietary restricted binaries are excluded. Default
physics stays Jolt, one renderer (Godot RenderingDevice), FleX/XeSS
never default.

### Evaluation batch 1
- **CPU-GPU wiring** — in-progress: `gpu/` CompositorEffect harness
  + `tork_gpu` frame graph dispatch the standard-frame passes
  (ocean, deform, foliage, particles, GI, Hi-Z, postfx, FSR) on
  RenderingDevice (`docs/gpu-wiring.md`); remaining work is
  per-pass real-device proof, not new architecture.
- **VAT / GPU skinning** — in-progress: vertex-animation-texture
  crowd LOD done in `tork_crowdvat`; GPU skinning rides Godot's
  skeleton/skinning path, with a compute-skinning pass queued for
  crowd-scale counts beyond the VAT tier (RavEngine study
  confirms compute skinning as the crowd-scale path;
  merged here, no separate entry).
- **FSR real dispatch** — in-progress: own FSR shader pass runs on
  real phone GPU (31 FPS all-on measured on Redmi 15C); FSR 3.1 SDK
  temporal dispatch is proven on lavapipe only, Android/native
  RenderingDevice-handle dispatch still queued.
- **rkyv** — already-covered-by-`tork_serial`: FlatBuffers shipped
  (verifier + stable API), Cap'n Proto kept behind `capnp-eval`;
  a third zero-copy serializer adds format fragmentation, not
  capability.
- **Parry3D** — already-covered-by-Jolt + Avian: default collision
  is Jolt's; `parry-f32` already arrives transitively with the
  optional Avian backend. No separate Parry integration.
- **salva** — already-covered-by-`tork_fluid`/`tork_xpbd`: own
  PBF/XPBD fluid path is the standard; salva would duplicate the
  solver tier.
- **Kira** — already-covered-by-`tork_synth` + libpd/SoLoud +
  Godot audio bus: interactive-music/DSP layer exists; Kira
  duplicates the audio-graph role.
- **AccessKit** — done: screen-reader tree model in
  `tork_access::a11y` (roles/labels/bounds/focus, validation)
  with a real AccessKit 0.25 bridge behind the `accesskit`
  feature (MIT OR Apache-2.0 verified from crate source;
  optional, never default): `A11yTree::to_tree_update()` +
  action-request mapping, unit-tested. Platform adapter
  (winit/unix/windows/macos) wiring in editor/game UI queued.
- **ASTC** — in-progress: `tork_basis` transcode ladder already
  targets ASTC (with BC7/ETC2) from Basis/KTX2; remaining work is
  cook-time ASTC encode quality/perf measurement on device.
- **puffin** — already-covered-by-`tork_profile` + `tork_debugui`:
  Tracy-style zones/counters/Chrome-Trace export and the debug
  overlay exist; puffin duplicates the profiler role.
- **sccache** — done: mozilla-actions/sccache-action
  in module-tests + native-fluidsynth CI (GitHub Actions cache
  backend, `RUSTC_WRAPPER=sccache`, `CARGO_INCREMENTAL=0`).
  Build-time tool only, never shipped in games; editor C++
  build caching remains a later step.

### Evaluation batch 2
- **Meshlets** — in-progress: `tork_meshlet` builds meshlet
  clusters (meshoptimizer, MIT) with conservative CPU culling
  reference (frustum sphere, normal-cone backface, indirect draw
  commands); GPU mesh-shader/indirect dispatch wiring queued
  (RavEngine GPU-driven cull + DiligentEngine bindless/mesh-
  shader study merged here: indirect dispatch is the
  baseline every target gets, mesh shaders an optional tier
  where hardware supports them).
- **gpu-allocator** — already-covered-by-RenderingDevice: Godot's
  RenderingDevice owns Vulkan allocation in the one-renderer
  design; gpu-allocator only becomes relevant if a native Vulkan
  side-path is ever approved, so it is not queued as a dependency.
- **Utility AI** — done: utility scoring + GOAP + 24h routines in
  `tork_ecosystem`, behaviour trees via LimboAI addon.
- **glam** — done: `tork_simd` uses glam 0.30 (Vec3A/Mat4 interop
  with wide SoA kernels); ECS core stays dependency-light by design.
- **egui** — already-covered-by-`tork_debugui`: own immediate-mode
  debug overlay, ECS inspector, perf graphs and gizmos exist;
  egui would duplicate the debug-UI role and add a second UI stack.
- **proptest** — done: property tests in `tork_meshlet` and
  `tork_simd` dev-dependencies; expanding coverage to more modules
  is ongoing test work, not a new integration.

### Evaluation batch 3
- **OIDN + Embree** — queued: optional compile-time bake tier
  (lightmap/GI-bake denoising + CPU ray queries for baking/editor).
  Licences to verify from source (expected Apache-2.0 both);
  Steam Audio's Embree stays off — this is a separate bake-only
  use, never a runtime default.
- **FastNoise2** — already-covered-by-FastNoiseLite in
  `tork_procgen` (MIT, verified): node-graph noise exists; FastNoise2
  (expected MIT) is only reconsidered if SIMD node-graph perf
  measurements demand it.
- **MuJoCo** — queued: optional compile-time physics profile for
  robotics/creature articulation beside Jolt (default unchanged).
  Licence to verify from source (expected Apache-2.0).
- **OpenSubdiv** — queued: optional compile-time subdivision for
  cinematic/modeling tier over `tork_modeling`. Licence to verify
  from source (Pixar licence, expected Apache-2.0-based terms).
- **ONNX / Candle** — queued: optional compile-time ML inference
  tier (NPC/animation/upscale models), never required by the base
  engine. Licences to verify (ONNX Runtime expected MIT; Candle
  expected MIT OR Apache-2.0); model weights need their own
  licence check per model.
- **Recast/Detour full** — replaced by own `tork_nav` + engine
  navigation server: upstream has had no release since v1.6.0
  (2023-05-21), so no new dependency is taken on it (see the
  activity audit below and `docs/library-evaluation.md`).
- **Draco** — queued: optional compile-time mesh-compression in
  the asset pipeline beside meshoptimizer (already integrated);
  adopt only where measured size win beats meshopt on our assets.
  Licence to verify (expected Apache-2.0).
- **FluidSynth** — queued: optional MIDI SoundFont synth beside
  `tork_synth`/libpd. Copyleft (expected LGPL-2.1, verify from
  source) — dynamic-link optional only, never default, per the
  standing licence rule.
- **OpenAL Soft** — queued: already listed above as optional audio
  backend, LGPL-2.0-or-later verified, dynamic linking, never
  default; Godot audio + Steam Audio/SoLoud paths come first.

### Evaluation batch 4
- **Bruneton atmosphere** — replaced by Godot's built-in
  PhysicalSkyMaterial plus an own Hillaire-style LUT sky
  pass in `tork_postfx` (inactive since 2025-10-05, see audit
  below). Status: implemented — transmittance /
  multiple-scattering / sky-view LUTs + aerial perspective
  CPU reference with tests, `atmosphere_sky.glsl` harness-
  dispatched (LUT builds on sun/parameter change) with
  lavapipe readback asserted against the CPU fixture;
  real-GPU proof and frame compositing still owed. See
  `docs/atmosphere-flora-audio-upscale.md`.
- **OpenVDB / NanoVDB** — queued: optional compile-time volume
  tier (clouds/fog/destruction volumes) beside `tork_fluid`.
  Licence to verify from source before integration; never
  required by the base engine.
- **AMD Capsaicin** — replaced by Falcor as study reference
  only (inactive since 2025-11-20); the engine path stays the
  one RenderingDevice renderer with OIDN/Embree for baking.
  Not adopted as a dependency.
- **DualSPHysics** — queued: optional compile-time GPU SPH
  profile beside own `tork_fluid`/`tork_xpbd` (the standard).
  Licence to verify from source; copyleft terms, if confirmed,
  keep it optional/dynamic only, never default.
- **SPlisHSPlasH** — queued: optional compile-time SPH
  reference/backend beside `tork_fluid`; licence to verify
  from source before any linking.
- **ChucK** — queued: optional compile-time live-coding audio
  profile beside `tork_synth`/libpd; licence to verify from
  source, copyleft terms keep it optional only, never default.
- **Faust** — implemented: build-time DSP authoring
  beside `tork_synth` — own MIT `.dsp` ambience sources
  compiled to checked-in Rust, `faust-codegen` feature
  (never default) regenerates. Licence verified: compiler
  LGPL-2.1-or-later does not reach generated code; inputs
  MIT/STK-4.3, GPL-declared library functions refused by
  the codegen. See `docs/atmosphere-flora-audio-upscale.md`.
- **Real-ESRGAN** — replaced by NCNN inference of
  ESRGAN-class weights in the optional ML tier (inactive
  since 2024-04-02; Upscayl is the active reference app).
  Model weights need their own licence check per model.
- **NCNN** — offline texture-upscale pipeline implemented
  in `tork_upscale::ncnn_offline` (cook-time only,
  never runtime): tiling/feather stitching, training-free
  edge-directed backend, own small SRCNN-style model with
  NCNN `.param`/`.bin` export, external NCNN-tool backend
  refusing unclear-licence weights. NCNN itself verified
  BSD-3-Clause; no third-party weights bundled. A runtime
  ML inference tier beside ONNX Runtime/Candle remains
  queued. See `docs/atmosphere-flora-audio-upscale.md`.

## Upstream activity audit

Every evaluated technology item checked against its upstream
repository: last commit on the default branch and
latest release. Rule: inactive/dead projects are not added —
the best active open-source alternative for the same purpose
is used instead, recorded as "replaced by X (inactive since
<date>)". Production rule: no demo/stub implementations —
an item is either a full production-grade real implementation
with tests, or its status here says queued/in-progress
honestly. Nothing below is claimed integrated unless the
registry says so.

| Item | Upstream | Last commit | Latest release | Verdict |
|---|---|---|---|---|
| rkyv | rkyv/rkyv | 2026-09-25 | 0.8.8 (2024-09-18) | active |
| Parry3D | dimforge/parry | 2026-10-06 | — | active |
| salva | dimforge/salva | 2026-11-01 | — | active |
| Kira | tesselode/kira | 2026-10-28 | v0.12.6 (2026-10-28) | active |
| AccessKit | AccessKit/accesskit | 2026-12-21 | accesskit_winit-v0.34.3 (2026-12-06) | active |
| ASTC astcenc | ARM-software/astc-encoder | 2026-12-28 | 5.7.1 (2026-11-03) | active |
| puffin | EmbarkStudios/puffin | 2026-12-09 | puffin-0.19.0 (2024-01-17) | active |
| sccache | mozilla/sccache | 2026-12-26 | v0.23.0 (2026-12-23) | active |
| meshoptimizer (meshlets) | zeux/meshoptimizer | 2026-12-13 | v1.3 (2026-09-25) | active |
| gpu-allocator | Traverse-Research/gpu-allocator | 2026-11-23 | 0.28.0 (2025-09-26) | active |
| glam | bitshifter/glam-rs | 2026-12-24 | — | active |
| egui | emilk/egui | 2026-12-17 | 0.38.1 (2026-12-15) | active |
| godot-egui | Waridley/godot-egui | 2021-07-23 | — | **dead — replaced by own `tork_debugui` (inactive since 2021-07-23)**; egui upstream itself is active if a bridge is ever needed |
| proptest | proptest-rs/proptest | 2026-10-10 | 0.9.6 tag (2020-04-11), crates.io line current | active |
| OIDN | RenderKit/oidn | 2026-08-13 (pushes 2026-12-26) | v2.5.1 (2026-08-18) | active |
| Embree | RenderKit/embree | 2026-12-18 | v4.5.0 (2026-11-17) | active |
| FastNoise2 | Auburn/FastNoise2 | 2026-12-27 | v1.1.1 (2026-02-24) | active |
| MuJoCo | google-deepmind/mujoco | 2026-12-23 | 4.2.0 (2026-12-16) | active |
| OpenSubdiv | PixarAnimationStudios/OpenSubdiv | 2026-10-26 | v3_8_0 (2026-10-23) | active |
| ONNX Runtime | microsoft/onnxruntime | 2026-12-28 | plugin-ep-webgpu/v0.6.0 (2026-11-16) | active |
| Candle | huggingface/candle | 2026-12-12 | — | active |
| Recast/Detour | recastnavigation/recastnavigation | 2026-02-27 | v1.6.0 (2023-05-21) | **inactive — replaced by own `tork_nav` + engine navigation server (no release since 2023-05-21)**; see `docs/library-evaluation.md` |
| Draco | google/draco | 2026-11-16 | 1.5.9 (2026-10-16) | active |
| FluidSynth | FluidSynth/fluidsynth | 2026-12-28 | v2.6.4 (2026-12-13) | active |
| OpenAL Soft | kcat/openal-soft | 2026-12-28 | utils (2026-12-28) | active |
| Bruneton atmosphere | ebruneton/precomputed_atmospheric_scattering | 2025-10-05 | — | **inactive — replaced by Godot PhysicalSkyMaterial + queued own Hillaire-style LUT pass (inactive since 2025-10-05)** |
| OpenVDB / NanoVDB | AcademySoftwareFoundation/openvdb | 2026-12-18 | v14.0.0 (2026-10-29) | active |
| AMD Capsaicin | GPUOpen-LibrariesAndSDKs/Capsaicin | 2025-11-18 | v1.3 (2025-11-20) | **inactive — replaced by Falcor (NVIDIAGameWorks/Falcor, pushed 2026-09-21) as study reference only (inactive since 2025-11-20)**; engine RT path stays RenderingDevice + OIDN/Embree bake |
| DualSPHysics | DualSPHysics/DualSPHysics | 2026-12-15 | — | active |
| SPlisHSPlasH | InteractiveComputerGraphics/SPlisHSPlasH | 2026-12-01 | 3.0.0 (2026-12-01) | active |
| ChucK | ccrma/chuck | 2026-11-06 | — | active |
| Faust | grame-cncm/faust | 2026-12-27 | 2.95.5 (2026-11-28) | active |
| Real-ESRGAN | xinntao/Real-ESRGAN | 2024-04-02 | v0.3.0 (2022-09-20) | **inactive — replaced by NCNN inference of ESRGAN-class weights (inactive since 2024-04-02)**; Upscayl (pushed 2026-12-28) is the active reference app |
| NCNN | Tencent/ncnn | 2026-12-27 | 20261020 (2026-10-20) | active |

Summary: 28 of 33 active. Replaced: godot-egui (dead),
Recast/Detour, Bruneton atmosphere, AMD Capsaicin and
Real-ESRGAN (inactive) — each with the active alternative
named above. No inactive/dead upstream is taken as a new
dependency.

## RavEngine / DiligentEngine / WickedEngine study

Three engines studied from source (ideas only, no code copied;
licences: RavEngine Apache-2.0, DiligentEngine Apache-2.0 with
commercial-only Metal backend, WickedEngine MIT). None replaces
the Godot base: RavEngine has no graphical editor and is early
alpha, DiligentEngine is an RHI/framework rather than a game
engine, WickedEngine has no Android. TorkEngine's editor +
phone-proven path stays the base; the items below are the best
of the three, reconciled against this roadmap. Production rule
applies to every item: full production-grade implementation
with tests and measured proof, or honest queued/in-progress
status — no demo/stub ships, and nothing is claimed integrated
until the registry and a real-device run say so.

### Merged into existing items (no duplicate entry)
- GPU-driven cull compute + indirect draw + depth pyramid
  (RavEngine) -> occlusion-culling item above; CPU references
  `tork_hiz`/`tork_meshlet` exist, GPU dispatch queued.
- Explicit task graph (RavEngine/Taskflow) -> parallel system
  executor item above, over `tork_tasks`.
- Resource-state tracking + binding-by-frequency +
  multithreaded command generation + validation rigour
  (DiligentEngine) -> `tork_gpu` frame-graph item above.
- Multiple GI tiers selectable at runtime (WickedEngine) ->
  `tork_gi` item above; one interface, one default, tiers as
  a scalability ladder.
- Far impostor + cluster LOD + terrain chunk-scale consistency
  (WickedEngine) -> `tork_crowdvat`/`tork_meshlet`/`tork_stream`
  item above.
- Compute skinning, GPU particles (RavEngine) -> already queued
  (VAT/GPU-skinning item; `tork_particle` compute port).
- Incremental shader compile (RavEngine) -> shader-pack item
  above. HLSL-everywhere (DiligentEngine) not adopted; GLSL/
  SPIR-V stays, validation discipline borrowed.
- Licence-per-backend check (DiligentEngine Metal) -> standing
  licence caution in Step A.
- RmlUi (RavEngine) -> Step D item 11. RPC components
  (RavEngine) -> already covered by the s&box-study RPC item
  for `tork_net`. Clustered forward+ lighting (RavEngine/
  WickedEngine) -> not rebuilt, Godot Forward+ owns it.
  PhysX/Steam Audio/GameNetworkingSockets/Jolt/Lua/ocean-FFT/
  SPH/hair (all three) -> already integrated or queued above.

### New items (genuinely not in the roadmap before)
1. **BufferedVRAM ECS<->GPU mirror** (RavEngine) — done (CPU
   staging/planning/transport layer): `modules/tork_vram`
   (13 tests). ECS component data that the GPU consumes every
   frame (transforms, instance data, skinning palettes)
   mirrored with per-slot coalesced dirty ranges, double/triple
   buffering with fence gating, budgeted upload plans, ECS
   column sync, batched through the one FFI bridge
   (`tork_bridge` `BufferUploadBatch`, 12 tests) for the
   RenderingDevice consumer. Measured: 100k instances, 1%
   moving = 126,933 upload bytes/frame vs 6.4 MB full (50.4x
   less; per-slot two-frame lag included). This is the data
   path the GPU-driven cull/indirect-draw item feeds from.
   RenderingDevice consumer wired (`gpu/tork_vram_rd.gd`:
   slot-ring storage buffers, dirty-range `buffer_update`,
   fence gating, budgeted plans, realloc; lavapipe readback +
   indirect-draw pixel assertions in CI, demo scene draw
   submitted every frame). Remaining: real-GPU frame-time
   measurement — no performance claim until then.
2. **Order-independent transparency tier (MLAB-style)**
   (RavEngine) — queued, optional tier. Moment-based layered
   transparency for foliage/water/glass-heavy scenes where
   sorted alpha breaks down; off by default, standard sorted
   transparency stays the baseline. Ships only with measured
   cost on a real GPU and a visual A/B against the baseline.
3. **Lock-free snapshot spatial audio** (RavEngine) — queued
   hardening of `tork_audio_spatial`. Audio thread reads an
   immutable snapshot of emitter/listener state published
   lock-free from the game thread, so spatialisation never
   blocks or tears against gameplay updates. Applies to the
   pure-Rust fallback first; Steam Audio path keeps its own
   threading contract, opt-in and never default.
4. **Editor terrain sculpt/paint tools** (WickedEngine) —
   queued evaluation-first. Terrain3D's existing editor tools
   are evaluated before any own implementation; own work only
   fills measured gaps (paint layers feeding `tork_pcg` masks
   and material-parameter globals), inside the existing editor
   plugin, not a second editor.

### Implement queue (in order)
1. BufferedVRAM mirror (new item 1) — done in `tork_vram`
   with RenderingDevice consumer + indirect demo draw
   (`gpu/tork_vram_rd.gd`, `gpu/tork_indirect_draw_rd.gd`,
   lavapipe-asserted); real-GPU measurement remains.
2. GPU-driven cull + depth pyramid + indirect dispatch
   (merged item) on RenderingDevice — cull/compaction/draw
   wired and lavapipe-asserted; real-GPU measurement remains.
3. `tork_gpu` resource-state/binding-by-frequency hardening +
   validation-clean CI gate (merged item).
4. Explicit task graph over `tork_tasks` for ECS/render/audio
   (merged item) — done: `FrameGraph` in `modules/tork_tasks`
   (23 tests): named nodes in ECS/render/audio priority pools,
   resource read/write conflict edges, deterministic plan
   (waves, critical path), cycle paths by name, deterministic
   inline execution. Profiling integration with the editor
   remains.
5. GI runtime tier choice with the `tork_gi` GPU port
   (merged item) — tiers implemented (cascade + brixel
   radiance-cache + SSGI, lavapipe-proven), the runtime
   selection/switch/cost/debug contract implemented in
   `tork_gpu::gi_tier`, and measured cost implemented in
   `tork_gpu::gi_cost` with harness timestamp measurement of
   all six modes in CI; remaining is a real-device cost table
   and visual verification per tier.
6. Far impostor + cluster LOD cook/runtime path (merged item) —
   CPU selection contracts (`far_impostor`, `cluster_lod`) and
   instanced impostor submission (`impostor_submit` + Godot
   MultiMesh consumer) implemented; remaining is the
   simplification/impostor cook with measured error and
   device measurement.
7. Lock-free snapshot audio (new item 3), incremental shader
   compile (merged item).
8. MLAB transparency tier (new item 2) and terrain sculpt/
   paint evaluation (new item 4) — last, optional tiers.

Honest status: every item in this section is queued or
in-progress as marked; the only existing proof is the CPU
references and SPIR-V compile checks already recorded above.
No GPU dispatch, frame-time win, or visual result is claimed
for any of them until measured on a real device.
