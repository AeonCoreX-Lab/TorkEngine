# TorkEngine roadmap

Engine first, game later.

Direction: mobile later. The current focus is a PC-level game engine — while games built with
it must stay multiplatform-optimised (Android/Windows/Linux export
pipeline kept working from the start, performance budgets measured).

## Phase 0 — bootstrap (done)
- [x] Repo, upstream pin (Godot 4.8-stable), branding patch + assets
- [x] Fetch/apply/build/smoke scripts, headless smoke project
- [x] MIT licence + Godot attribution (LICENSE, NOTICE.md)
- [x] Licence audit: Godot MIT, Bevy MIT/Apache, Dagor BSD-3,
 EdenSpark proprietary Terms (`docs/licence-audit.md`)
- [x] Brave model verified: patch layer + pinned fetch, no vendoring
- [x] Full editor build verified in CI (build-linux success)

## Phase 1 — engine core
- [x] ECS core, real implementation: archetype/chunk storage, typed
 query + parallel iteration, schedule, resources, events, change
 detection, deferred commands, plugins (`tork_ecs_core`, 7 tests)
 + Godot binding crate; bench 100k entities 0.30 ms/step serial
- [x] Export pipeline verified: Linux + Windows + Android APK in CI
 (export run success, head 59ed90b; Android APK
 debug-keystore signed in CI, real release needs own keystore;
 real-phone install/playtest still manual)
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
- [ ] Public release decision (repo currently private)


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
hot-reload of data + systems.

## Module expansion plan

Order of steps; each module: licence verified from source first,
real implementation, tests/benchmarks, English docs, registry
entry in `tork_modules`. Nothing here is claimed integrated
until its registry status says so.

### Step A — foundations first (done)
1. **FFI batch bridge** — done: `modules/tork_bridge` (command buffer,
 generational handles, C ABI + header, 8 tests). Original plan:: batched C/C++ FFI calls (one crossing per
 system batch, not per entity) so Bullet/PhysX/Steam Audio/
 libpd/SoLoud backends do not pay per-call overhead.
2. **Physics feature flags** — done: Cargo features + runtime
 `Backend` selection in `tork_physics`, default Jolt. Original plan:: every physics backend behind a
 Cargo feature + runtime selection; default stays **Jolt**,
 others opt-in per game type (Rapier done; Bullet, Avian,
 ReactPhysics3D, Newton, PhysX queued).
3. **Licence caution (standing rule)**: NVIDIA FleX (proprietary
 EULA) and Intel XeSS (Intel Simplified Software License,
 binary-only) are **never defaults** and never required;
 own PBF/XPBD and FSR paths come first. Same caution for any
 non-open component (e.g. Steam Audio prebuilt IPP).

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
12. **Wasmtime / LuaJIT modding** (sandboxed game mods) —
 licences to verify (Wasmtime expected Apache-2.0 with LLVM
 exception; LuaJIT expected MIT); sandbox limits documented
 before any mod loading ships.

### Step E — performance
13. **mimalloc** (allocator) — licence to verify (expected
 MIT); adopt only if bench shows a real win on our workloads.

### Study list additions
- **Horde3D** — study only for now: lightweight renderer that
 ran well on budget phones. Licence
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

### Performance/rendering lessons (Payback 3 study, user)
Queued as engine features, own implementation, measured before
any claim:
- **Dynamic resolution + TAA**: render scale adapts to frame
 time budget; temporal anti-aliasing on the scaled target
 (pairs with FSR/XeSS compositor passes, never requires them).
- **Precompiled shader pack + loading pack**: shaders compiled
 at export/cook time into a pack; first-load pack with the
 assets needed for the first playable frame, rest streamed.
- **Texture group atlas + ASTC + mip hints**: group textures by
 use into atlases, ASTC compression on mobile, per-texture mip
 bias/streaming hints in the asset pipeline (`tork_assets`).
- **Occlusion culling + BVH + quadtree**: BVH for raycast/
 visibility queries, quadtree for 2D spatial partitioning,
 occlusion culling feeding the RVT page requests
 (`tork_deform` pages) and world streaming (`tork_stream`).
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

## Continue run (evening)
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

## Production layer (design suggestions, design decision)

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

## Continue run (late evening)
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

## Continue run (production layer)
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
- GI `modules/tork_gi` (10 tests): Brixelizer-style sparse SDF
 bricks + 2D radiance cascades, own implementation, GPU queued.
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

## Continue run (next-gen layer)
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
 backends stay by design, default Jolt.

## Continue run (genre layer: Ananta/Wuxia/MSFS/GTA)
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
- GTA/mega-city: `tork_crowdvat` VAT/impostor crowd LOD (8),
 `tork_crash` vehicle vertex deformation + breakable joints (8),
 `tork_wanted` witness/wanted/perimeter AI (9),
 `tork_megacity` predictive streaming, buoyancy, interest
 management (8).

## Continue run (Battlefield/RDR3/Palworld/Valorant)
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
 shipping path is upstream C# (MIT,.NET build).
- FFT Ocean compute shaders SPIR-V compile-verified (GPU dispatch
 queued); FSR 3.1 SDK v1.1.4 dispatch descriptors + FFI (MIT);
 XeSS v3.0.2 descriptor-only, Intel Simplified licence, never
 default, no Linux/Android Vulkan library.

## Production wiring run
GPU/editor/net wiring, asset pipeline and a playable slice so a
production game can start. Registry 80 -> 82 modules, 76 -> 78
integrated. Default physics stays Jolt, one renderer (Godot
RenderingDevice), FleX/XeSS never default.

- GPU: `modules/tork_gpu` frame graph (20 tests + doctest) and
 `gpu/` CompositorEffect harness; Hi-Z/foliage/particle compute
 shaders SPIR-V compile-verified, dispatch needs a real GPU.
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

## Allocator / modding / debug / scripting run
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


## Native SDK/VM linking run (night)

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

## Module Hub, prebuilt distribution and real-device GPU proof

- Tork Module Hub (`tork_hub`, registry 89 modules / 85 integrated):
  module manifests, dependency resolver, `tork.lock` lockfile,
  content-addressed offline cache with SHA-256 pin verification, and
  an editor download-on-demand dock. No own server: manifests live in
  the repo and prebuilt packs ship as release assets.
- Prebuilt system: releases carry the branded editor plus a
  heavy-backend pack (Basis, daslang, FSR, Manifold, source-built
  PhysX, Quirrel, libpd/SoLoud, Steam Audio IPP-off) with checksums,
  so enabling a heavy backend needs no local engine rebuild. FleX and
  XeSS are never in the pack and never default; default physics stays
  Jolt, daslang default with GDScript alongside.
- Licence: TorkEngine's own work is MIT (`LICENSE`, detected as MIT
  by GitHub); Godot attribution is preserved in `NOTICE.md`.
- Real-device GPU proof: `examples/gpu_phone_test` runs the GPU pass
  set on a Redmi 15C through Godot's Mobile renderer and holds
  **60 FPS on the mobile and balanced scalability tiers** and
  **31 FPS on the all-on stress tier** (the only tier with the
  FSR shader pass on) in device playtesting, collision and orb
  collection working. FSR 3.1 SDK
  temporal dispatch is proven in-engine on Mesa lavapipe through the
  patch-layer command-buffer callback; SDK dispatch on a real GPU
  and broader device coverage remain queued.
