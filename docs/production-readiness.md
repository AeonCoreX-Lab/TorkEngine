# Production readiness

What a production game can use today, and what still needs a real
device. Default physics is Jolt; there is one renderer (Godot
RenderingDevice); FleX and XeSS are never default.

## Usable now (verified)

- Editor/build/export: branded Godot 4.8 foundation, editor plugin
 (module panel, ECS inspector, PCG dock, sequencer dock, Module
 Hub dock; harness 122/122), Linux/Windows/Android export verified in CI earlier.
- Simulation: Rust ECS, FFI batch bridge, task scheduler, streaming,
 crowd/navmesh/perception/ecosystem and the genre modules in the
 registry (89 modules, 85 integrated).
- GPU wiring: `modules/tork_gpu` frame graph (passes, barriers,
 lifetimes, dispatch sizing, PSO prewarm plan; 23 tests + doctest)
 plus `gpu/` CompositorEffect harness with the full compute pass
 set (SPIR-V compile-verified; cascade GI, brixel
 radiance-cache GI + SSGI also dispatch on Mesa lavapipe in CI
 with lit GI readback assertions for both world tiers). The GPU phone-test scene runs
 these passes on a real Redmi 15C through Godot's Mobile renderer
 at **60 FPS on the mobile and balanced scalability tiers** and
 **31 FPS on the all-on stress tier** in device playtesting.
 The FSR shader pass runs only on the all-on tier; the
 mobile/balanced tiers use post-effect sharpening instead, so
 their 60 FPS is not an FSR result. FSR is the default upscale path; the FSR 3.1
 SDK component + Vulkan backend are source-built in CI and
 in-engine temporal dispatch is proven on Mesa lavapipe (CPU
 Vulkan: context, pipelines, two frames, readback) — the SDK
 dispatch path itself is not yet real-GPU proven; the phone
 result exercises the shader upscale pass only on the all-on tier.
- Distribution: Tork Module Hub (`tork_hub`) — module manifests,
 dependency resolver, `tork.lock` lockfile, content-addressed
 offline cache with SHA-256 pin verification, editor dock; and a
 prebuilt system shipping the branded editor plus a heavy-backend
 pack with releases (see `docs/module-hub.md` and
 `docs/prebuilt.md`), so enabling a heavy backend needs no local
 engine rebuild. TorkEngine's own work is MIT licensed
 (`LICENSE`); Godot attribution lives in `NOTICE.md`.
- Playable slice: `examples/playable_slice` runs headless with a
 deterministic self-test (`PLAYABLE_SLICE_OK collected=5/5...`)
 through real Jolt physics.
- Asset pipeline: `scripts/asset-pipeline.py` validates and
 manifests assets with hashes and attribution enforcement; see
 `docs/asset-pipeline.md`.
- Allocator/modding/debug/scripting: `tork_alloc` (mimalloc
 opt-in feature, MIT), `tork_modding` sandboxed VM, `tork_debugui`
 draw-list overlay/gizmos, `tork_daslang` default-enabled scripting host (GDScript alongside)
 (BSD-3-Clause, native SDK source-built and CI-linked), crash reporting in
 `tork_crash` (consent + redaction + queue).
- Session/net/save: `modules/tork_session` (16 tests) save format,
 delta replication, interest filtering over `tork_net` transport.
- Production depth: netcode Noise IK authenticated
 encryption + E2E relay (76 tests); 3D radiance-cascades GI solver
 plus Brixelizer-style two-level radiance-cache GI (screen
 probes, SH irradiance cache) with mesh voxelisation,
 hysteresis/multi-bounce and GPU layout plans (49 tests); own temporal-upscale core + GLSL (39 tests,
 FSR default, XeSS opt-in only); SSGI CPU solver + GPU
 ray-march/denoise plan (24 tests + doctest);
 multithreaded flow (11 tests); particle collision/sorting/GPU
 packing (19 tests). CPU-verified; the GPU pass set itself is
 real-device verified in the phone test above.

## Still needs real-device verification (not claimed)

- Cascade GI / SSGI visual quality and performance on a real GPU
 (current proof is CPU tests, SPIR-V compilation and lavapipe
 dispatch/readback; the older phone result does not cover these
 new passes).
- FSR 3.1 SDK temporal dispatch on a real GPU (the shader upscale
 pass is phone-verified at 31 FPS on the all-on stress tier;
 SDK dispatch is lavapipe-proven in-engine).
 Broader device coverage beyond the Redmi 15C test phone.
- Steam Audio native IPP-off build + link test: CI success at
 ebd8ff4 (minimal deps only, AVX off for GCC 13).
- Branded-binary re-run of addon smokes (Terrain3D/LimboAI/Yarn);
 the playable slice APK is phone-install/playtest verified and the
 editor docks are screenshot-checked, but a full human editor
 session is still unverified.
- PhysX SDK build/link (optional only), Basis codec FFI, editor
 graph/timeline visual polish.

## Starting a game

1. Copy `examples/playable_slice` as the project seed.
2. Toggle modules in the editor panel (runtime) and feature flags
 (compile-time heavy backends); export ships only enabled modules.
3. Run assets through `scripts/asset-pipeline.py --require-attribution`.
4. Keep the headless self-test pattern for every gameplay system.
