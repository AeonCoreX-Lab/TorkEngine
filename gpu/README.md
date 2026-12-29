# gpu/ — Godot-side GPU wiring harness

The executor half of TorkEngine's GPU wiring layer. The Rust crate
`modules/tork_gpu` plans the frame (pass graph, barriers,
lifetimes, dispatch sizing, PSO prewarm plan); this folder runs a
pass list on Godot's RenderingDevice — TorkEngine's one renderer —
through a `CompositorEffect`.

## Contents

- `tork_gpu_harness.gd` — `TorkGpuHarness`, a `CompositorEffect`
 (post-opaque callback, resolved depth access) that builds a
 pass list each frame and executes it in one compute list,
 placing `compute_list_add_barrier` exactly where the frame
 graph puts barrier steps. Workgroup counts use the same
 ceiling division as `tork_gpu::dispatch_groups`.
- `shaders/hiz_downsample.glsl` — Hi-Z depth-pyramid level build
 (mirrors `tork_hiz`): 2x2 max reduction in the tork_hiz depth
 convention (0 = near, 1 = far); level 0 converts Godot's
 reverse-Z depth. The harness chains levels down to 1x1 with a
 barrier between levels. Levels are readable via
 `get_hiz_texture(level)`.
- `tork_gi_cost.gd` — measured GI cost collector: harness
 timestamp markers bracket the GI segment
 (`measure_gi_cost`), per-mode median/p95 summaries with
 warmup discard and adapter-derived provenance, emitted as
 the `tork_gi_cost` JSON document (`docs/gi-measured-cost.md`).
- `tork_impostor_submit.gd` + `shaders/impostor_billboard.gdshader`
 — far-impostor submission: screen-error LOD cut (mirroring
 `tork_crowdvat::impostor_submit`) to per-atlas MultiMesh
 billboard batches over the baked octahedral atlas.
- `tork_instancing_rd.gd` + `shaders/instance_cull.glsl`,
  `instance_scan.glsl`, `instance_compact.glsl`,
  `instance_clear_tail.glsl` — GPU instancing (mirrors
  `tork_hiz::instance`): frustum AABB + Hi-Z occlusion cull of
  64-byte instance records, prefix-sum scan, deterministic
  input-order compaction into indirect draw commands + visible
  IDs, zeroed tail for explicit-count indirect draws. Tier
  budgets (mobile/balanced/desktop), dirty-range partial
  uploads. Harness: `enable_instancing` +
  `register_instances(...)`; the pyramid tested is this
  frame's, feeding the next submission.
- `tork_vram_rd.gd` — `TorkVramRd`, the BufferedVRAM
  RenderingDevice consumer (executor half of `modules/tork_vram`):
  CPU staging + double/triple-buffered slot ring of real storage
  buffers, per-slot coalesced dirty ranges uploaded with
  `buffer_update`, fence gating (`slot_busy` refusal), budgeted
  plans with deferred remainder, growth realloc per slot,
  byte-exact slot readback for verification. Godot exposes no
  fence object, so completion is caller-reported
  (`complete_fence`, local-device `sync_and_complete_all`, or the
  bounded-latency `note_presented` ring model) — stated, not
  hidden.
- `tork_indirect_draw_rd.gd` — `TorkIndirectDrawRd`, the
  scene-draw consumer of the instancing chain: one indexed cube
  drawn with a single `draw_list_draw_indirect` over the
  compacted commands, per-instance 32-byte records (centre +
  half-extent, colour) fetched in the vertex shader via
  `visible_ids[gl_InstanceIndex]` from the BufferedVRAM slot
  buffer. `draw_to_scene` draws into the scene colour/depth
  (reverse-Z) from the harness post-opaque callback
  (`enable_indirect_draw` + `register_draw_records`);
  `draw_offscreen` + pixel readback is the self-test path.
- `shaders/foliage_bend.glsl` — foliage bend-field update
 (mirrors `tork_foliage`): persistent per-cell displacement +
 spring velocity, up to 8 interactors with radial falloff,
 damped-spring recovery. Buffer exposed via `get_bend_buffer`.
- `shaders/particle_integrate.glsl` — GPU particle step
 (mirrors `tork_particle`): unified SoA pool
 (position+size / velocity+age / lifetime-alpha-seed),
 full force set, lifetime curves, analytic collision
 (ground/sphere/container/stick/kill), sway sampled from the
 foliage bend field (hence the barrier before it),
 deterministic hash respawn. Buffers exposed via
 `get_particle_buffer` / `get_particle_buffers`.
- `shaders/atmosphere_sky.glsl` + `shaders/linear_depth.glsl`
 — Hillaire atmosphere LUTs and frame compositing (mirrors
 `tork_postfx::atmosphere`): transmittance, multi-scatter
 and sky-view builds dispatched by the harness on
 sun/parameter change (`enable_atmosphere`), then per frame
 linear-depth conversion (reverse-Z -> ray km, 0 = sky) ->
 apply (aerial perspective + sky + sun disc) -> blit back
 into colour. LUTs exposed via `get_atmosphere_luts`;
 `atmosphere_composite=false` keeps LUT-only sky materials.
- `shaders/mlab_oit.glsl` — moment-based OIT (mirrors
 `tork_postfx::mlab`): clear/accumulate/resolve/composite
 over registered transparent fragments
 (`enable_mlab` + `register_mlab_fragments`), fixed-point
 int32 atomics, optional tier off by default; sorted alpha
 stays the baseline and the same transparents must not
 draw both ways.
- `shaders/gi_voxelise.glsl`, `gi_probe_classify.glsl`,
 `gi_cascade.glsl`, `gi_cascade_sample.glsl` — mesh voxelisation
 into sparse SDF bricks, probe classification/relocation,
 top-down radiance-cascade trace/merge/bounce/temporal update,
 and half-resolution irradiance sampling (mirrors `tork_gi`).
 Register geometry with `set_gi_mesh(...)`; inspect counts with
 `get_gi_stats()`.
- `shaders/gi_brixel_inject.glsl`, `gi_brixel_cache_update.glsl`,
  `gi_brixel_probe_spawn.glsl`, `gi_brixel_probe_fill.glsl`,
  `gi_brixel_probe_project.glsl`,
  `gi_brixel_irradiance_update.glsl`, `gi_brixel_resolve.glsl` —
  two-level radiance-cache GI over the same SDF bricks:
  lit-output injection into per-brick 4^3 radiance texels,
  screen probes (8x8 octahedral) traced through the bricks,
  L2 SH irradiance cache with propagation, diffuse+specular
  resolve (mirrors `tork_gi::BrixelGi`). Enable with
  `enable_gi_brixel` (takes precedence over cascade; combined
  with SSGI like cascade).
- `shaders/ssgi_raymarch.glsl`, `ssgi_denoise.glsl` — SSGI
 hemisphere ray march with depth-thickness hits and temporal
 accumulation, then bilateral denoise that can add cascade GI
 in combined mode (mirrors `tork_postfx`).
- `project.godot`, `main.tscn`, `main.gd` — minimal demo project
 (Forward+): ground, boxes for depth structure, an interactor
 circling through the bend field, and a registered GI mesh
 (red floor, wall, emissive block, blue block) so cascade GI +
 SSGI actually dispatch. With `TORK_GPU_SELFTEST=1`, the demo
 reads the GI texture back after 30 frames and prints
 `GI_SELFTEST ...` statistics for CI. Particles/bend live in GPU
 buffers and are not drawn by the demo yet.

Shaders use Godot's `#[compute]` import marker convention, as in
`examples/fsr_compositor`; the harness strips the marker and
compiles through `shader_compile_spirv_from_source` at runtime,
so the same files work copied into a game project (adjust the
exported `shader_dir`). The harness injects
`GL_EXT_samplerless_texture_functions` when a shader samples a
samplerless `texture2D`, because strict Vulkan drivers require
the extension explicitly. Call `shutdown()` from the owning
scene's `_exit_tree()` to free RenderingDevice resources before
engine teardown.

All standard-frame passes are now wired: ocean FFT
(evolve/IFFT/assemble), deform stamps, legacy GI gather,
mesh-voxelised cascade GI, SSGI ray march/denoise, postfx
(GI composite + CAS + contact darkening) and the FSR reactive-mask
+ sharpen pass join Hi-Z/foliage/particles in one pass list.
GI/SSGI passes are runtime toggles, off by default; combined
cascade+SSGI is supported, with legacy fallback when cascade
mode has no valid registered mesh/plan. See
`docs/gpu-wiring.md` for sources and honest limits. FSR is the default upscale backend; XeSS is opt-in
only and is never configured here. Physics defaults to Jolt;
there is no FleX pass.

## Verification

- Every shader compiles to SPIR-V with `glslang -V -S comp` in
 the `gpu-shaders` workflow. Samplerless `texture2D` shaders get
 the `GL_EXT_samplerless_texture_functions` extension injected
 into the check copy and at harness runtime.
- The same workflow runs the demo on Mesa lavapipe (CPU Vulkan)
 with `TORK_GPU_SELFTEST=1`, fails on script/uniform/push-
 constant errors, and asserts GI readback mean/max/nonzero
 thresholds. That proves dispatch wiring and non-dark GI output,
 not real-GPU visual quality or performance.
- CPU contracts are verified by `cargo test` in `tork_gi`
 (49 tests), `tork_postfx` (45 tests + doctest), `tork_gpu`
 (24 tests + doctest) and `tork_hiz` (30 tests + doctest).
- The lavapipe job also asserts `CHUNK_D_SELFTEST`:
 atmosphere frame-composite chain (linear-depth conversion
 + apply fixture colours + sky orientation) and the MLAB
 GPU pass vs the CPU fixture and sorted-alpha A/B,
 including shuffled-order identity; `MLAB_HARNESS` proves
 both dispatched inside the demo frame.
- The lavapipe job also asserts `TERRAIN_SELFTEST`
 (`tork_terrain_rd.gd`, the RenderingDevice consumer of
 `tork_terrain::gpu_upload`): dirty-chunk packing into
 48-byte interleaved vertex/index buffers, byte-exact
 readback, budgeted deferral, one-chunk dirty re-upload via
 `buffer_update`, and offscreen rasterisation pixel counts
 before/after a paint+sculpt change.
- The lavapipe job also asserts `INSTANCING_SELFTEST`: the
 instance cull chain's visible IDs/stats/command layout match
 the `tork_hiz` CPU reference scene, compaction order is exact
 over 1,000 instances, and the mobile tier cap reports
 overflow instead of silently dropping instances.

## Honest limits

- **Cascade GI / brixel GI / SSGI are not real-GPU proven
  yet.** Current proof is SPIR-V compilation plus lavapipe
  dispatch/readback (both world tiers asserted lit).
 Visual quality, frame cost and Mobile-renderer behaviour still
 need a real device run; do not claim phone FPS for these passes
 from the older GPU phone-test result.
- GPU voxelisation is rebuild-on-demand and brute-force over
 registered triangles per allocated voxel (with AABB rejection);
 large/dynamic meshes should use the CPU BVH bake or a future
 GPU acceleration structure. No streaming cascade volume,
 dynamic refit, brick texture material, direct-light or specular
 GI yet.
- The GDScript harness is wiring code per TorkEngine rules; the
 canonical pass logic lives in the Rust modules and `tork_gpu`.
- One compute list, full barriers, no async compute — matching
 the graph's single-queue model.
- Buffer/texture recreation is handled for render-size and depth
 RID changes; changing particle count or foliage grid at runtime
 after the first frame is not (set them before the effect runs).
- Instancing produces the compacted indirect buffer but no demo
 scene draws from it yet; vertex-array/material binding and
 per-instance transform fetch via visible IDs are renderer work
 still owed, and no real-GPU instancing run is claimed.
