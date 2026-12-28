# tork_meshlet

Meshlet cluster building plus a conservative CPU culling reference
for TorkEngine.

- Building: meshoptimizer (MIT) via the `meshopt` crate
  (MIT OR Apache-2.0) — `build_meshlets` with validated input,
  per-meshlet bounds (sphere + normal cone) from
  `compute_meshlet_bounds`.
- Culling: frustum-sphere and normal-cone backface tests
  (`cull_meshlets`), conservative by construction, plus
  `VkDrawIndexedIndirectCommand`-layout commands over
  `expand_indices()` — the same shape tork_hiz compaction feeds.
- Tests: partition/limits/bounds/conservativeness, including a
  proptest invariant suite (`cargo test`, 6 tests).

## Honest limits

Cluster building and culling only. No cluster LOD DAG, no
streaming, no software rasteriser, no GPU dispatch — this is not
Nanite and is not claimed as such. Godot's RenderingDevice owns
the Vulkan device and memory; wiring these clusters into its
compute/indirect path (with tork_hiz occlusion) is queued work,
and no GPU run is claimed until it is verified on a real device.
