# tork_gi — mesh voxelisation, SDF bricks, radiance cascades + two-level radiance-cache GI (Rust + GPU port)

Global-illumination solver, own modular Rust implementation from
the published methods — no external GI SDK is a dependency or a
default, and no other project's code was copied. Sources studied
and cited below; the design follows their ideas in this module's
own structure.

## What is implemented

- **Voxel SDF brick grid (Brixelizer-style)** (`brick`, `occluder`,
 `trace`), after AMD's Brixelizer / FidelityFX Brixelizer GI idea
 of sparse SDF bricks for ray-traced GI/AO. Sphere and
 axis-aligned-box occluders (albedo + emissive) are baked into
 sparse 8x8x8-voxel bricks; only bricks near or inside geometry
 are allocated. Empty space allocates nothing and samples as the
 narrow-band width — a conservative lower bound on true distance,
 which keeps sphere tracing safe. Trilinear SDF/material
 sampling, gradient normals, sphere-trace ray queries (hit
 distance/point/normal/albedo/emissive), and an SDF
 ambient-occlusion estimate.
- **2D radiance cascades** (`cascade`), after Sannikov, "Radiance
 Cascades" (2023). Each level doubles probe spacing and ray
 directions and covers the next distance interval
 `[(2^l - 1)L, (2^(l+1) - 1)L]`; levels merge top-down through
 per-ray transmittance. Kept as the flatland reference.
- **3D radiance cascades solver** (`cascade3`, `octa`, `interval`,
 `scene3`, `solver`) — the production-depth path:
 - **Probe grid + octahedral rays.** Level 0 is a dense 3D probe
 grid with a low-resolution octahedral ray set per probe
 (default 4x4 = 16 rays). Per level, probe spacing doubles
 (1/8 the probes), octahedral resolution doubles per axis
 (4x rays/probe), and the traced interval doubles — so each
 level holds half the rays of the one below and total storage
 stays under 2x level 0 (the 3D penumbra-condition scaling).
 Octahedral texels subdivide exactly, so merging averages four
 true child directions.
 - **Interval merging.** Level `l` traces only
 `[(2^l - 1)L, (2^(l+1) - 1)L]`; intervals tile with no gaps
 or double-counted light. A ray interval is
 `(radiance, transmittance)` and merging is the associative
 radiative-transfer composition `L = L_near + T_near * L_far`,
 `T = T_near * T_far`, applied top-down. Two modes: `Plain`
 (trilinear sample of the upper level) and `TrilinearFix` —
 the 3D analogue of the bilinear fix (Osborne & Sannikov 2024,
 Appendix A): slanted segment traces to each of the 8
 surrounding upper probes, merged per-neighbour before
 averaging, so merged rays are continuous. Measured below:
 thin-wall leak ratio 0.136 (fix) vs 0.437 (plain) on the
 bench scene, at ~2-4x build cost.
 - **Emissive/occluder scene.** `Scene3D` traces analytic
 spheres/boxes exactly (a shape covering an interval's start
 still blocks it — no band-boundary leak). The same solver
 also runs on the `BrickGrid` SDF backend via the
 `IntervalScene` trait, so whatever bakes into bricks feeds
 GI unchanged. Hits shade as
 `emissive + albedo/pi * E_prev(hit)`: diffuse bounce fed by
 the previous iteration's irradiance field.
 - **Probe classification/relocation.** Probes buried in
 geometry relocate along the SDF gradient when shallow (within
 half the spacing) and deactivate when deep; sampling
 renormalises trilinear weights over active probes only.
 - **Temporal hysteresis + convergence** (`GiSolver3D`). Each
 `update` rebuilds cascades with bounce feedback from the
 previous field, then blends over history with hysteresis
 (default 0.9; DDGI reports 0.85-0.98), adaptively decaying
 hysteresis where the field changed a lot so lighting switches
 respond in a few updates instead of lagging. `solve` iterates
 a static scene to a mean-delta tolerance and reports every
 delta (contraction evidence), honestly returning
 `converged: false` if the budget runs out.
 - **Sampling.** Directional merged radiance (trilinear space x
 bilinear octahedral angle), cosine-weighted irradiance
 (`E = pi * sum(w_i L_i)/sum(w_i)`, exact `pi * L` for a
 constant field), and full-sphere mean radiance.
- **Triangle-mesh voxelisation** (`mesh`, `voxelise`). Validated
 triangle soup / indexed meshes, exact closest-point-on-triangle
 queries accelerated by a BVH, angle-weighted pseudo-normal
 signed distance for closed consistently wound meshes, and an
 unsigned mode for open shells. Voxel centres store exact
 distance plus the closest triangle's albedo/emissive in the
 same sparse 8x8x8 brick grid; conservative triangle/AABB tests
 count surface voxels and select candidate bricks for GPU work.
- **Brixelizer-style two-level radiance-cache GI** (`brixel_gi`,
 `radiance_cache`, `screen_probe`, `irradiance_cache`, `sh`,
 `brick_map`) — the GI-1.0 structure FidelityFX Brixelizer GI
 documents, reimplemented in this module's own form, as a
 runtime tier beside the cascades (`tork_gpu::GiMode::Brixel`):
 - **Level 1, world radiance cache.** Each allocated SDF brick
  owns a 4x4x4 block of radiance texels (half the 8^3 SDF
  resolution per axis) with per-texel validity. Previous-frame
  lit output is injected at world positions (direct-only = one
  bounce; composited = multi-bounce feedback); validity decays
  so moved geometry stops glowing, and sampling is trilinear
  renormalised by validity with an explicit confidence.
 - **Screen probes.** Probes spawn on visible surfaces (one per
  screen tile in the harness), each holding incoming radiance
  on an 8x8 octahedral grid. Fill sphere-traces every direction
  through the brick SDF; hits shade from the radiance cache
  blended by confidence against the material fallback
  (`emissive + albedo/pi * E_cache(hit)`), misses as sky.
  Surface placement is the leak defence world probe grids lack.
 - **Level 2, SH irradiance cache.** Probe radiance projects to
  L2 spherical harmonics (2x2 sub-sampled quadrature, weights
  summing to 4*pi, so constant fields are exact) and emits into
  the probe's brick with hysteresis; records propagate into
  neighbouring bricks at discounted validity, filling
  off-screen/disoccluded bricks. Resolve convolves the sampled
  SH with the surface normal; specular traces the mirror ray
  through the bricks and shades the hit the same way.
 - **Dynamic bricks.** `sync_to_grid` reconciles both caches
  with a rebuilt brick grid: surviving bricks keep cached
  light, removed bricks drop it.
- **GPU layout + dispatch plans** (`gpu_layout`,
 `brixel_gpu_layout`). Packed std430 triangle,
 brick-index/list/atlas, cascade-config, probe and ray buffers
 are the layout contract consumed by `gpu/shaders/gi_voxelise.glsl`,
 `gi_probe_classify.glsl`, `gi_cascade.glsl` and
 `gi_cascade_sample.glsl`; the brixel contract (radiance cache
 + fixed-point accumulators, SH ping-pong + accumulators,
 screen-probe info/rays, 8-vec4 config) is consumed by
 `gi_brixel_inject.glsl`, `gi_brixel_cache_update.glsl`,
 `gi_brixel_probe_spawn.glsl`, `gi_brixel_probe_fill.glsl`,
 `gi_brixel_probe_project.glsl`,
 `gi_brixel_irradiance_update.glsl` and
 `gi_brixel_resolve.glsl`. Plans mirror the CPU solvers'
 structure; caps reject oversized allocations before upload.
 Fixed-point integer atomics (not float) accumulate injection
 and SH emission, so no shader extension is required.

API sketch:

```rust
use tork_gi::{Cascade3Settings, GiSolver3D, MergeMode, Scene3D,
 TemporalSettings, Vec3};

let mut scene = Scene3D::new(Vec3::splat(0.02)); // background
scene.add_diffuse_box(Vec3::new(-4.0, -2.0, -4.0),
 Vec3::new(4.0, -1.0, 4.0),
 Vec3::new(0.8, 0.25, 0.2)); // red floor
scene.add_emissive_sphere(Vec3::new(2.0, 1.5, 0.0), 0.5, Vec3::splat(4.0));

let mut solver = GiSolver3D::new(Cascade3Settings { merge_mode: MergeMode::TrilinearFix,
..Cascade3Settings::default },
 TemporalSettings::default, // hysteresis 0.9, adaptive);
let stats = solver.update(&scene); // per frame
let irradiance = solver.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
// or, static scene: solver.solve(&scene, 1e-4, 80)
```

## Tests

49 tests (`cargo test --release`): the original 10 (SDF
sign/distance/monotonicity, box SDF + material, brick sparsity,
ray hit/miss/cutoff, AO corner, 2D cascade structure/occlusion/
background, determinism) plus 13 for the 3D solver (octahedral
roundtrip/child tiling/bilinear weights, interval-merge
associativity/opacity/identity, 3D structure — spacing/octa
doubling, gapless intervals, shrinking ray counts, physical ray
values — exact background field `pi * L`, emissive
near/far/directional, wall occlusion with fix leaking < 0.6x
plain's ratio, interval-covering-start blocking, probe
classification/relocation, red-floor bounce feedback,
fixed-point convergence contraction, hysteresis lag + adaptive
response + reset, brick-backend parity, bitwise determinism),
plus 12 mesh/GPU tests (mesh validation, signed distance at
faces/edges/corners, BVH versus brute force, conservative
triangle-box overlap, deterministic voxelisation/material/stats,
voxelised-mesh cascade bounce, unsigned shells, packed-atlas
sampling parity, packed triangle layout, candidate-brick
coverage, GPU-plan/CPU-solver structure parity, and plan
validation), plus 14 two-level-cache tests (SH constant-field
exactness and directional lobe, radiance-cache
inject/sample/sparsity, temporal blend/decay/clear,
irradiance emit/propagate/sample, screen probe vs emissive
block, injected-radiance-driven shading with no emissive
geometry, wall occlusion, solver update/resolve/temporal
convergence/reset, specular hit + roughness attenuation,
dynamic-brick sync preservation, settings validation, GPU
plan contract vs CPU packs, bitwise determinism).

## Bench, this VM (AMD EPYC, 1.5 shared CPUs under parallel
load — timings swung ~4x between runs; re-measure on target
hardware before quoting): `cargo run --release --example bench`

- Brick bake, 16^3 bricks at 6.25 cm voxels: ~210 ms, 1,752 of
 4,096 bricks, ~24 MiB (28 bytes/voxel uncompressed)
- 4,096 sphere traces: ~70-110 ms (2,332 hits)
- 2D cascade bake, 5 levels over 8x8 m: ~1-2 ms, 5,496 rays
- 3D cascade build, 4 levels over 6x6x6 m (spacing 0.5 m, octa
 4->32, reach 7.5 m, 81,680 rays, ~1.3 MiB): Plain ~20-90 ms,
 TrilinearFix ~80-175 ms. Per level probes/rays:
 2197/35152, 343/21952, 64/16384, 8/8192
- Wall leak (black wall between emitter and sample): plain
 behind/open = 0.437, trilinear fix = 0.136
- 3D build on brick grid (452 bricks, 12.5 cm voxels): ~280-410
 ms — sphere tracing per interval ray is the cost; the analytic
 backend is the fast reference today
- Convergence, bench room, hysteresis 0.9 + bounce: 56 updates
 to mean delta < 1e-4 (0.0459 -> 0.000094, contraction ratio
 0.002); converged down-facing irradiance is red-tinted by the
 floor bounce (0.158, 0.058, 0.050)
- Brixel GI frame, CPU reference (49 screen probes x 64 rays
 sphere-traced on the 452-brick grid, inject + SH
 emit/propagate): ~16 ms/frame, mean probe irradiance 0.269.
 The CPU path is the correctness reference; the GPU port is
 the production path.
- 4,096 irradiance samples: ~2.5 ms

## Honest limits

The CPU solvers remain the tested references. The
RenderingDevice compute ports (cascade and brixel tiers) are
wired in `gpu/`; their current proof level is SPIR-V
compilation plus Mesa lavapipe dispatch/readback in CI (the
demo asserts lit GI readback for both tiers), not real-GPU
visual quality or performance (see `docs/gpu-wiring.md`).
There is no hardware ray-tracing path. For the two-level
cache tier specifically: one SH record per brick leaks across
geometry thinner than a brick in the cache term (screen
probes themselves are surface-placed and do not); specular is
a single mirror ray with roughness attenuation only (no cone
tracing, no GGX lobe; the harness resolve reads no roughness
buffer); radiance texels store outgoing radiance without
direction, so glossy transport through the cache is
diffuse-approximated; the harness injects the current frame's
direct-lit colour, so cache multi-bounce arrives through the
irradiance fallback + temporal accumulation rather than
composited-frame feedback (the CPU API accepts composited
samples where a caller has them).
GPU voxelisation is rebuild-on-demand and currently tests each
allocated voxel against the registered triangles with AABB
rejection, so large/dynamic meshes should use the CPU BVH bake
or wait for a GPU acceleration structure; there is no dynamic
refit, streaming/camera-following cascade volume, or brick
compression yet. Brick material is per-triangle albedo/emissive
only (no UV/texture sampling). No analytic direct lights yet:
light sources are
emissive surfaces + uniform background + diffuse bounce (no
specular/glossy, no translucent occluders — transmittance is
0/1 from tracing, though the interval algebra supports partial
values). Convergence needs effective reflectance < 1; a sealed
unit-albedo room will report `converged: false`. Plain merging
leaks around thin walls (measured above); the fix reduces but
does not eliminate leak, and coarse upper levels can still leak
past geometry thinner than their spacing. Octahedral sampling
clamps at the fold seam instead of wrapping (small seam error in
`sample_radiance` only; merging uses exact children). Probe
relocation is one gradient step, not iterative; deactivated
probes renormalise away, which can brighten cells inside thin
geometry. Sphere tracing steps at 90% of sampled distance to
stay safe under trilinear interpolation error.

## Sources (studied, ideas reimplemented — no code copied)

- A. Sannikov, "Radiance Cascades: A Novel Approach to
 Calculating Global Illumination" (2023 preprint):
 https://github.com/Raikiri/RadianceCascadesPaper/raw/refs/heads/main/out_latexmk2/RadianceCascades.pdf
- C. M. J. Osborne & A. Sannikov, "Radiance Cascades: A Novel
 High-Resolution Formal Solution for Multidimensional Non-LTE
 Radiative Transfer", RAS Techniques and Instruments (2024),
 arXiv:2408.14425, doi:10.1093/rasti/rzae062 — formal interval
 merging and the bilinear fix (Appendix A) adapted here to 3D
 trilinear form.
- Z. Majercik, J.-P. Guertin, D. Nowrouzezahrai, M. McGuire,
 "Dynamic Diffuse Global Illumination with Ray-Traced
 Irradiance Fields", JCGT 8(2), 2019:
 https://jcgt.org/published/0008/02/01/paper-lowres.pdf —
 hysteresis range, recursive multi-bounce feedback, probe
 classification/relocation ideas.
- Z. Majercik, M. Mara, P. Shirley, M. McGuire, "Scaling
 Probe-Based Real-Time Dynamic Global Illumination for
 Production", JCGT 10(2), 2021:
 https://jcgt.org/published/0010/02/01/paper-lowres.pdf —
 fast convergence / large-change hysteresis response.
- AMD FidelityFX Brixelizer / Brixelizer GI (GPUOpen):
 https://gpuopen.com/fidelityfx-brixelizer/ , technique manual
 https://GPUOpen.com/manuals/fidelityfx_sdk/techniques/brixelizer-gi/
 and GDC 2024 presentation:
 https://gpuopen.com/gdc-presentations/2024/GDC2024_GI_with_AMD_FidelityFX_Brixelizer.pdf
 — sparse 8^3 SDF bricks, two-level caching (screen probes
 backed by world radiance + SH irradiance caches), 4^3
 radiance texels per brick, 8x8 octahedral screen probes.
 FidelityFX is MIT-licensed; no code was copied, the technique
 was reimplemented in this module's own structure.
- R. Ramamoorthi & P. Hanrahan, "An Efficient Representation
 for Irradiance Environment Maps", SIGGRAPH 2001 — L2 SH
 irradiance convolution factors.
- J. A. Bærentzen & H. Aanæs, "Signed Distance Computation
 Using the Angle Weighted Pseudonormal", IEEE Transactions on
 Visualization and Computer Graphics 11(3), 2005 — mesh sign.
- C. Ericson, *Real-Time Collision Detection*, Morgan Kaufmann,
 2005 — closest-point-on-triangle region classification.
- T. Akenine-Möller, "Fast 3D Triangle-Box Overlap Testing",
 2001 — conservative triangle/AABB overlap.
- Z. H. Cigolle et al., "A Survey of Efficient Representations
 for Independent Unit Vectors", JCGT 3(2), 2014:
 http://faculty.digipen.edu/~gherron/references/References/EnvironmentMapping/Cigolle2014Vector.pdf
 — octahedral (`oct`) direction mapping.

- Gaijin Entertainment, "Scalable Real-Time Global Illumination
  for Large Scenes", GDC 2019: https://enlisted.net/en/news/show/25/current/
  — daGI clipmap design, implemented here as `clipmap` +
  `ambient_cube` in own style; Dagor is BSD-3-Clause, no code
  reused. See `docs/dagi-study.md`.
