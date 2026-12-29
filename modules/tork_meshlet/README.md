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
- Cluster LOD (`cluster_lod`): validated cluster hierarchy
  (parent-after-child, monotone geometric error, leaf error 0),
  screen-space-error cut selection (coarsest clusters within a
  pixel budget; cut property and error bound test-asserted),
  per-node hysteresis selector so threshold-hovering clusters
  do not pop, frustum subtree pruning, and a deterministic
  hierarchy planner over built meshlets (spatial grouping,
  enclosing-sphere bounds). Same screen-error formula as
  `tork_crowdvat::far_impostor`, so cluster and impostor
  transitions agree.
- Tests: partition/limits/bounds/conservativeness including a
  proptest invariant suite, plus cluster-LOD validation, cut
  guarantee, planner containment/determinism, frustum pruning
  and hysteresis (`cargo test`, 13 tests).

## Honest limits

Cluster building, culling and the cluster-LOD cut contract.
The planner groups meshlets and bounds parent error
conservatively (0.25 x bounds radius); it does not simplify
geometry or measure error — a simplification cook must replace
the bound with measured values before cut quality is claimed.
No streaming, no software rasteriser, no GPU dispatch — this is
not Nanite and is not claimed as such. Godot's RenderingDevice owns
the Vulkan device and memory; wiring these clusters into its
compute/indirect path (with tork_hiz occlusion) is queued work,
and no GPU run is claimed until it is verified on a real device.
