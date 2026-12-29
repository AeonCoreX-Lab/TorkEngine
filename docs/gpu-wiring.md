# GPU wiring — production depth

One renderer: Godot's RenderingDevice. Every standard-frame pass
now has a real compute shader + CompositorEffect dispatch in
`gpu/tork_gpu_harness.gd`, mirroring the Rust frame graph in
`modules/tork_gpu` (pass order, barriers, ceiling-division groups).

## Wired passes

| Pass | Module | Shader | Default |
|---|---|---|---|
| ocean_evolve/ifft/assemble | tork_ocean | Tessendorf FFT, 8 dispatches | off (runtime toggle) |
| deform_stamp | tork_deform | RG32F stamp queue API, bounding-box dispatch, validated/capped queue | off |
| foliage_bend | tork_foliage | spring bend field (CPU-parity cell centres + smoothstep falloff) | on |
| particle_integrate | tork_particle | unified SoA GPU particles (full forces, curves, analytic collision, bend sway, hash respawn) | on |
| atmosphere_sky + linear_depth | tork_postfx | Hillaire LUT builds on sun/parameter change, then per-frame compositing: reverse-Z -> ray-km conversion, aerial/sky/sun-disc apply, blit back (tier march steps 8/12/16) | off (`enable_atmosphere`, composite default on) |
| mlab_oit | tork_postfx | moment-based OIT clear/accumulate/resolve/composite over registered fragments, fixed-point atomics, tier fragment caps | off (`enable_mlab`, optional tier) |
| gi_update | tork_gi | legacy screen-space interval gather, half-res | off |
| gi_voxelise | tork_gi | registered triangle mesh -> sparse SDF brick atlas | off (`enable_gi_cascade`) |
| gi_probe_classify (per level) | tork_gi | probe relocation / deactivation from brick SDF | off |
| gi_cascade (top-down per level) | tork_gi | interval sphere trace, merge, diffuse bounce, temporal hysteresis | off |
| gi_cascade_sample | tork_gi | level-0 irradiance sampled to half-res GI texture | off |
| gi_brixel_inject + gi_brixel_cache_update | tork_gi | lit-output injection into per-brick 4^3 radiance cache (fixed-point atomics), temporal blend/decay | off (`enable_gi_brixel`) |
| gi_brixel_probe_spawn + gi_brixel_probe_fill | tork_gi | screen probes per tile, 8x8 octahedral rays sphere-traced through SDF bricks, radiance-cache shading | off |
| gi_brixel_probe_project + gi_brixel_irradiance_update | tork_gi | probe SH projection/emission into per-brick L2 irradiance cache, hysteresis + neighbour propagation | off |
| gi_brixel_resolve | tork_gi | SH diffuse resolve + mirror-ray specular to half-res GI texture | off |
| ssgi_raymarch | tork_postfx | hemisphere rays, depth-thickness march, temporal accumulation | off (`enable_ssgi`) |
| ssgi_denoise | tork_postfx | bilateral denoise; adds cascade GI in combined mode | off |
| hiz_downsample | tork_hiz | depth pyramid to 1x1 (ceiling-division levels, NaN/inf depth sanitised to far) | on |
| instance_cull/scan/compact/clear_tail | tork_hiz | GPU instancing: frustum + Hi-Z cull, prefix-sum scan, deterministic indirect compaction, zeroed tail | off (`enable_instancing`) |
| BufferedVRAM upload + indirect draw | tork_vram + tork_hiz | slot-ring dirty-range `buffer_update` consumer (`tork_vram_rd.gd`) + one `draw_list_draw_indirect` into scene colour/depth, records fetched via visible IDs (`tork_indirect_draw_rd.gd`) | off (`enable_indirect_draw`) |
| postfx + blit | tork_postfx | GI composite + CAS + contact darkening | off |
| upscale_fsr + blit | tork_upscale | reactive mask + RCAS-style sharpen | off |
| texstream_resolve | tork_texstream | finest resident mip -> stable full-size texture | on demand |
| texstream_feedback | tork_texstream | UV-derivative -> desired-mip histogram (atomic) | on demand |
| vat_bake / vat_deform | tork_crowdvat | skinned frames -> VAT textures; frame-blend deform | bake / on demand |
| impostor_bake | tork_crowdvat | triangle soup -> octahedral albedo+normal/depth atlas | bake |
| impostor billboards | tork_crowdvat | far-impostor LOD cut -> per-atlas MultiMesh billboard batches (`tork_impostor_submit.gd` + `impostor_billboard.gdshader`) | submission |

FSR is the default upscale backend; XeSS is opt-in only and never
configured here. Physics defaults to Jolt; no FleX pass exists.

## GI modes

The master `enable_gi` toggle gates all GI paths:

- Legacy: neither cascade nor SSGI enabled -> `gi_update`.
- Cascade: `enable_gi_cascade = true` and a mesh registered with
  `set_gi_mesh(positions, albedos, emissives, signed_mode)`.
  Positions are triangle soup (three `Vector3` per triangle);
  albedo/emissive are optional per-triangle `Color` arrays.
  `clear_gi_mesh()` unregisters it and `get_gi_stats()` reports
  triangle/brick/probe/ray counts and frame counters. If cascade
  mode is requested without a valid mesh/plan, the harness logs
  the reason and falls back to the legacy gather instead of
  dispatching invalid work.
- Brixel: `enable_gi_brixel = true` and a mesh registered with
  `set_gi_mesh(...)` -> two-level radiance-cache GI over the
  same voxelised bricks (inject -> cache update -> screen
  probes -> SH irradiance cache -> resolve). Alternative world
  tier to cascade; if both are enabled brixel runs (one world
  tier per frame). Without a valid mesh/plan it logs the reason
  and falls back to the legacy gather. Probe tile/octahedral
  resolution, cache blend/decay, hysteresis, propagation and
  specular strength are exported properties; tiers set the
  probe tile (mobile 32, balanced 24, all-on 16).
- SSGI: `enable_ssgi = true` -> ray march + denoise.
- Combined: cascade/brixel + SSGI -> the world tier writes its
  own texture and SSGI denoise adds it to the SSGI result before
  postfx composites the shared GI texture.

Cascade bounds/levels/spacing/octahedral resolution/interval,
merge-fix, bounce, hysteresis and voxel size are exported
properties; SSGI radius/rays/steps/thickness/intensity/temporal
weight/denoise radius/velocity scale are exported separately.
Forward+ can supply the normal/roughness buffer when
`gi_use_normal_texture` is enabled. The Mobile renderer has no
that buffer, so cascade sampling, brixel probe spawn/resolve
and SSGI fall back to depth-derivative normals. Motion-vector reprojection for SSGI is
only requested when `ssgi_velocity_scale > 0`; the scale must be
validated for the target project/device before relying on it.

## Texture streaming, PSO cache, VAT/impostor baking

Modular RenderingDevice layers beside the harness (each with a
Rust CPU ground truth; no new upstream dependency was added for
any of them — own implementations of the published patterns):

- `gpu/tork_texstream_rd.gd` (tork_texstream): per-mip RID
  residency, anchor mip uploaded at registration and never
  evicted, pinned textures exempt, budgeted uploads
  (coarsest-missing first, coverage priority), LRU eviction
  preferring finer-than-desired, and a stable full-size
  resolved texture materials bind once
  (`texstream_resolve.glsl` upscales the finest resident mip
  into it). `texstream_feedback.glsl` reduces a UV-derivative
  texture to a 16-bin desired-mip histogram on the GPU; the
  finest significantly-requested level feeds back as an
  observation. Caller owns IO/decompression; resolve target is
  RGBA8 (HDR format-parameterised resolve is queued).
- `gpu/tork_pso_rd.gd` (tork_pso): compute-pipeline cache keyed
  by canonical descriptor (name + shader + sorted defines,
  SHA-256), variant compilation via injected `#define`s,
  pre-warm queue under hard item + measured-ms budgets,
  manifest save/seed with engine+adapter stamp invalidation,
  optional LRU capacity. Graphics PSO creation stays with
  Godot's material system.
- `gpu/tork_vat_bake_rd.gd` (tork_crowdvat): `vat_bake.glsl`
  encodes skinned frames into RGBA32F position/normal VAT
  textures (bounds/encode identical to
  `tork_crowdvat::bake::VatBakePlan`), `vat_deform.glsl`
  blends two frames into a deformed vertex buffer, and
  `impostor_bake.glsl` raycasts the triangle soup per atlas
  texel into an octahedral albedo/coverage + normal/depth
  atlas (face normals on GPU; the CPU reference in
  `impostor_bake.rs` interpolates corner normals). Baking is
  O(texels x triangles) for impostors — a bake-time pass.
  MultiMesh draw submission remains the caller's.

Proof: `gpu/tork_gpu_selftest.gd` dispatches all of the above
on the RenderingDevice and asserts readback values (PSO cache
hit/variant/pre-warm/manifest, anchor->mip0 resolve colour
change, budget eviction keeping the anchor, feedback
histogram bin, VAT texel + deform blend, impostor coverage);
the gpu-shaders CI lavapipe job fails unless it reports
`CHUNK3_SELFTEST ok=true`. Lavapipe is CPU Vulkan: wiring and
data correctness, not real-GPU visual/performance proof.

## Sources (ideas, own implementation, no code copied)

- Godot docs, "Using compute shaders" and CompositorEffect /
 RenderingDevice class reference — dispatch, uniform sets,
 resolved color/depth, motion vectors:
 https://docs.godotengine.org/en/stable/tutorials/shaders/compute_shaders.html
 https://docs.godotengine.org/en/4.4/classes/class_renderingdevice.html
- J. Tessendorf, "Simulating Ocean Water", SIGGRAPH 2001 course
 notes — Phillips spectrum + IFFT ocean.
- A. Sannikov, "Radiance Cascades: A Novel Approach to
 Calculating Global Illumination", 2023 — near/far interval
 decomposition:
 https://github.com/Raikiri/RadianceCascadesPaper/raw/refs/heads/main/out_latexmk2/RadianceCascades.pdf
- C. M. J. Osborne & A. Sannikov, "Radiance Cascades: A Novel
 High-Resolution Formal Solution for Multidimensional Non-LTE
 Radiative Transfer", RAS Techniques and Instruments (2024),
 arXiv:2408.14425, doi:10.1093/rasti/rzae062 — interval merging
 and the bilinear/trilinear fix.
- AMD FidelityFX Brixelizer / Brixelizer GI (GPUOpen) — sparse
 SDF brick structure and the two-level radiance-cache GI
 (screen probes + world radiance/SH irradiance caches):
 https://gpuopen.com/fidelityfx-brixelizer/ and
 https://GPUOpen.com/manuals/fidelityfx_sdk/techniques/brixelizer-gi/
 (MIT; technique reimplemented, no code copied).
- R. Ramamoorthi & P. Hanrahan, SIGGRAPH 2001 — L2 SH
 irradiance convolution.
- M. McGuire & M. Mara, "Efficient GPU Screen-Space Ray
 Tracing", Journal of Computer Graphics Techniques 3(4), 2014 —
 depth-buffer ray marching and thickness-window hits behind the
 SSGI march.
- Godot CompositorEffect / RenderSceneBuffers documentation —
 `needs_normal_roughness` is Forward+-only and the
 normal/roughness texture is view-space; hence the
 depth-derivative fallback on Mobile.
- Texture-streaming feedback buffers and octahedral impostors
  are long-published production patterns (virtual-texturing
  feedback era; octahedral impostor atlases as popularised by
  Fortnite-era crowd rendering write-ups) — implemented here
  from the pattern, no third-party code. Upstream-activity
  rule: no inactive/dead dependency is added; where an
  upstream exists it must be active (see the FSR pin note in
  `docs/fsr-verification.md`).
- AMD FidelityFX CAS/FSR documentation — contrast-adaptive
 sharpening idea; shader here is an own RCAS-style implementation,
 not AMD code. The FSR 3.1 SDK temporal dispatch itself is
 proven on Mesa lavapipe (CPU Vulkan) in the `native-fsr`
 workflow — component + Vulkan backend source-built, shader
 blobs from TorkEngine's own generator
 (`modules/tork_upscale/native/gen_fsr_blobs.py`), two-frame
 dispatch + readback. It is wired into this harness through a patch-layer driver
 callback that exposes the frame graph's native command buffer
 (`patches/0002-fsr-command-buffer.patch`); dispatch is proven
 on lavapipe, which is not a real-GPU visual or performance
 proof for the SDK path.

## Verification

- `.github/workflows/gpu-shaders.yml`: every `gpu/shaders/*.glsl`
 compiles to SPIR-V with glslangValidator; harness wiring
 assertions; Godot 4.8 headless import parse-check; then the demo
 dispatches on Mesa lavapipe (CPU Vulkan) with
 `TORK_GPU_SELFTEST=1`: cascade + SSGI first, then the world
 tier switches to brixel radiance-cache GI and its caches
 converge before a second readback. The job fails on
 script/uniform/push-constant errors and asserts both GI
 readbacks are plausibly lit (mean/max/nonzero thresholds,
 plus brixel probe count/frame), proving the passes produced
 light rather than merely dispatching.
- `cargo test` in `modules/tork_gi` (49 tests), `tork_postfx`
 (45 tests + doctest) and `tork_gpu` (23 tests + doctest) covers
 the CPU solvers, packed layouts/plans and frame-graph wiring.
- Foliage/Hi-Z/particle/deform per-pass proof: the same lavapipe
 job prints `SIM_SELFTEST` from `debug_read_sim_stats()` —
 Hi-Z level count + coarsest/level-0 depth, bend max
 displacement (must be displaced yet within the clamp) +
 nonzero fraction, particle alive fraction + mean remaining
 life + lowest alive y (ground collision keeps it on/above
 the contact surface), deform min height + max darken from
 the queued stamp — and CI asserts every value. Lavapipe is
 CPU Vulkan: wiring/data correctness, not real-GPU proof. The
 phone result below exercised the older pass set (including
 these passes at tier sizes) but did not read values back.
- Atmosphere frame composite + MLAB parity: the same job's
 `CHUNK_D_SELFTEST` dispatches the linear-depth conversion
 (sky sentinel, 10 km centre, off-axis ray factor) into the
 apply mode and asserts the sky/aerial fixture colours and
 sky vertical orientation, then runs `mlab_oit` over the
 fixture scene asserting CPU-fixture parity, the
 sorted-alpha A/B (exact <= 3 layers, bounded at 8) and
 shuffled-order identity. `MLAB_HARNESS` asserts both
 passes dispatched inside the demo frame. CPU-Vulkan data
 correctness, not real-GPU visual/performance proof; MLAB
 frame cost and atmosphere composite cost on a phone are
 not measured yet, so MLAB stays off by default.
- Particle SoA + atmosphere numeric parity: the same job's
 `CHUNK2_SELFTEST` dispatches `particle_integrate` on the
 locked fixture (ground/sphere bounce with restitution +
 Coulomb friction, kill plane, full-force step with curl +
 attractor, hash respawn) and `atmosphere_sky` LUT builds +
 apply, asserting readback values against the Rust CPU
 references (`tork_particle/tests/gpu_parity.rs`,
 `tork_postfx/tests/atmosphere_gpu_parity.rs`) to float /
 half-float tolerance. `ATMO_SELFTEST` additionally asserts
 the harness-dispatched LUT texels. This is CPU-Vulkan data
 correctness, not real-GPU visual/performance proof.
- **Real-device proof (older pass set):** `examples/gpu_phone_test`
 runs the earlier pass set on a Redmi 15C through Godot's Mobile renderer (Forward
 Mobile, Vulkan RenderingDevice; desktop keeps Forward+ for
 comparison). After scalability-tier tuning — render scale,
 shadow cascade/atlas sizing, reduced simulation fields,
 half-rate simulation passes, motion-vector buffer only when FSR
 needs it — the scene holds **60 FPS on the mobile and balanced
 tiers** and **31 FPS on the all-on stress tier** in device
 playtesting, with box collision and orb collection working.
 The FSR shader pass runs only on the all-on tier; the
 mobile/balanced tiers use post-effect sharpening instead, so
 their 60 FPS is not an FSR result. Earlier all-on
 desktop-sized settings ran at 8–9 FPS on the same phone; the
 tiers, not a capability change, closed the gap. That phone
 result does **not** cover the newer mesh-voxelised cascade GI
 or SSGI ray-march passes; their current proof is CPU tests,
 SPIR-V compilation and lavapipe dispatch/readback.

## Measured GI cost

With `measure_gi_cost` the harness brackets the GI segment
with RenderingDevice timestamp markers and
`gpu/tork_gi_cost.gd` summarises per-mode median/p95
(warmup-discarded, provenance-labelled from the adapter
name). The self-test cycles all six modes and prints
`GI_COST` lines plus the `GI_COST_JSON` document that
`tork_gpu::gi_cost` parses for calibrated tier selection
and switcher gating; methodology and limits are in
`docs/gi-measured-cost.md`. Lavapipe values prove the
measurement path, never device performance.

Far-impostor submission (`gpu/tork_impostor_submit.gd`)
mirrors `tork_crowdvat::impostor_submit`: screen-error LOD
cut with hysteresis, octahedral tile selection, per-atlas
MultiMesh billboard batches with alpha-cutout stochastic
crossfade. The self-test asserts bake -> cut -> node and
draws a 24-tree demo ring through the billboard shader.

## Honest limits

- The 60/31 FPS figures are this test scene on one budget phone,
 not a guarantee for arbitrary games or devices. The all-on tier
 remains a stress setting.
- The FSR 3.1 SDK temporal dispatch is proven in-engine on Mesa
 lavapipe (CPU Vulkan), not yet on a real GPU; the phone result
 exercises the shader upscale pass only on the all-on tier.
- `gi_update` remains only the legacy screen-space fallback. The
 full cascade path is wired, but GPU voxelisation is
 rebuild-on-demand and tests allocated voxels against registered
 triangles with AABB rejection; large/dynamic meshes need the
 CPU BVH bake or a future GPU acceleration structure. There is
 no streaming/camera-following cascade volume, dynamic refit,
 brick compression, UV/texture material in bricks, direct-light
 or specular GI yet.
- SSGI only sees on-screen geometry for its detail term; combined
 mode adds cascade bounce but does not make SSGI itself
 world-space. Low ray/step counts can band/leak, and velocity
 reprojection scale is not device-validated yet.
- Cascade/brixel/SSGI visual quality and performance on a real
 GPU are not proven yet; lavapipe is CPU Vulkan and only proves
 wiring plus non-dark GI output. Brixel specifics: the harness
 injects current direct-lit colour (multi-bounce via the
 irradiance fallback + temporal accumulation, not composited
 feedback), specular resolve is a single mirror ray with no
 roughness input, and one SH record per brick can leak across
 sub-brick-thin geometry in the cache term.
- Ocean displacement/normal textures are exposed for material
 sampling; the demo does not draw an ocean surface yet.
- Particles/bend/deform buffers exposed; render-side instancing
 in the demo is queued. The GPU particle pool is fixed-size
 respawn (no emission-rate accumulator; harness exports a
 ground + one sphere collider, contract cap 16); mesh /
 depth-buffer collision and particle-particle interaction do
 not exist on either side. Atmosphere LUTs build in the
 harness and frame compositing (linear-depth conversion ->
 apply -> blit) plus the MLAB OIT pass are lavapipe
 readback-proven, but neither has a real-GPU/phone frame
 cost yet; Earth parameters are compiled into the shader
 (non-Earth sets CPU-only) and MLAB fragments are
 registered screen-space records, not scene transparents
 rasterised by the renderer. The bend buffer has no
 flatten channel (CPU field has one).
