# Next-gen suggestion reconcile

Each external suggestion was checked against what already exists
in the registry/module tree before anything was built. Licence
rule applied: MIT / Apache-2.0 / zlib / BSD only.

## 1. meshoptimizer meshlets + GPU culling — IMPLEMENTED (CPU layer)

meshoptimizer is MIT; the `meshopt` crate already in use is
MIT OR Apache-2.0 and exposes `build_meshlets` /
`compute_meshlet_bounds`. New `modules/tork_meshlet`: validated
cluster building, per-meshlet sphere+cone bounds, conservative
frustum/cone culling reference, indirect-draw commands in the
same layout tork_hiz compaction produces. Not Nanite: no LOD
DAG, streaming or software rasteriser, and no GPU dispatch yet —
RenderingDevice compute wiring is queued, no GPU run claimed.

## 2. gpu-allocator / vk-mem — REJECTED (architecture conflict)

Licences are fine (gpu-allocator MIT OR Apache-2.0; VMA MIT,
vk-mem MIT OR Apache-2.0), but Godot's RenderingDevice owns the
Vulkan device and all allocations, and exposes no native
VkDevice/VkBuffer handles for an external allocator to manage.
Using one would require a second Vulkan device — a second
renderer, which the engine forbids. Revisit only if an upstream
patch exposes native handles (same blocker as FSR SDK temporal
wiring in docs/gpu-wiring.md).

## 3. Utility AI / GOAP scorer — DUPLICATE (already integrated)

`modules/tork_ecosystem` already ships utility scoring
(response curves, inertia), a GOAP A* planner, routines and an
abstract background sim. Layering for the zoo game: utility AI
for animal needs (hunger/welfare/social), LimboAI behaviour
trees for scripted keeper/guest logic, tork_perception EQS for
habitat/target queries. Adding a second scorer would split the
AI stack; nothing new built.

## 4. glam / wide SIMD — IMPLEMENTED as optional module

glam MIT OR Apache-2.0, wide Zlib OR Apache-2.0 OR MIT
(transitive safe_arch same). Not put inside tork_ecs core: it is
generic storage with no math types. New `modules/tork_simd`:
SoA f32x8 kernels + scalar twins + glam interop, measured bench
in its README (distance2 ~2x on the dev VM; integrate
inconclusive/noisy; NEON unmeasured, AVX2 needs build flags —
wide has no runtime detection).

## 5. egui live tweaker — DUPLICATE (already integrated)

egui is MIT OR Apache-2.0 and actively maintained, but
`modules/tork_debugui` already provides the immediate-mode
overlay with live sliders/checkboxes, ECS inspector, perf graphs
and gizmos. egui would add a second UI stack (own font/render
backend) whose API is explicitly still breaking between
releases. Nothing new built; the queued work is tork_debugui's
GPU render wiring, not a new UI library.

## 6. proptest fuzzing invariants — IMPLEMENTED (dev-only)

proptest MIT OR Apache-2.0, passive maintenance, feature
complete. Added as dev-dependency with real invariants in
tork_meshlet (meshlets partition the input, limits/bounds hold,
culling conservative) and tork_simd (SIMD equals scalar for
arbitrary inputs/lengths). Runs in CI via
`.github/workflows/nextgen-tests.yml`. Dev-only: no shipping
binary weight. Extending the same pattern to older modules is
follow-up work, module by module.
