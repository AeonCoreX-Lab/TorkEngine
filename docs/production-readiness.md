# Production readiness

What a production game can use today, and what still needs a real
device. Default physics is Jolt; there is one renderer (Godot
RenderingDevice); FleX and XeSS are never default.

## Usable now (verified)

- Editor/build/export: branded Godot 4.8 foundation, editor plugin
 (module panel, ECS inspector, PCG dock, sequencer dock; harness
 47/47), Linux/Windows/Android export verified in CI earlier.
- Simulation: Rust ECS, FFI batch bridge, task scheduler, streaming,
 crowd/navmesh/perception/ecosystem and the genre modules in the
 registry (88 modules, 84 integrated).
- GPU wiring: `modules/tork_gpu` frame graph (passes, barriers,
 lifetimes, dispatch sizing, PSO prewarm plan; 20 tests + doctest)
 plus `gpu/` CompositorEffect harness with Hi-Z, foliage-bend and
 particle-integrate compute shaders (SPIR-V compile-verified).
 FSR compositor example exists; FSR is the default upscale path.
 The FSR 3.1 SDK component + Vulkan backend are source-built in
 CI and temporal dispatch is proven on Mesa lavapipe (CPU
 Vulkan: context, pipelines, two frames, readback), which is
 not a real-GPU visual or performance proof.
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
 with hysteresis/multi-bounce (23 tests); own temporal-upscale
 core + GLSL (39 tests, FSR default, XeSS opt-in only); SSGI
 solver with temporal accumulation + denoise (23 tests);
 multithreaded flow (11 tests); particle collision/sorting/GPU
 packing (19 tests). CPU-verified; GPU visual proof still needs
 a real device.

## Still needs real-device verification (not claimed)

- GPU dispatch of the compute passes and FSR SDK dispatch on a real
 GPU (phone or Kaggle batch); this build environment has no GPU.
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
