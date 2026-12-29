# tork_crowdvat — VAT / impostor crowd support (Rust)

Own implementation, zero external dependencies. CPU-side math for
rendering crowds cheaper than full skeletons:

- **LOD switcher** (`src/lod.rs`): tiers full skeleton -> vertex
  animation texture (VAT) -> impostor -> culled, selected by
  distance with a hysteresis dead band so agents at a boundary do
  not flicker. `assign_budget` allocates tiers under a total frame
  cost budget, nearest agents first, downgrading farther agents
  tier by tier when the budget runs out.
- **VAT sampling** (`src/vat.rs`): frame pair + blend factor for a
  playback time (looping wraps, one-shot clamps), texel-centre UVs
  for the columns-are-vertices / rows-are-frames layout, decoding
  normalised texture values to positions via clip bounds, and
  position interpolation between frames.
- **Octahedral impostors** (`src/impostor.rs`): direction
  encode/decode between a unit sphere and square UV space (Y up),
  plus nearest-frame selection in an impostor atlas grid.
- **VAT baking** (`src/bake.rs`): skinned frames -> normalised
  position/normal texels with padded clip bounds, quantisation
  error bound per storage format, packed GPU buffer layout.
- **Impostor baking** (`src/impostor_bake.rs`): octahedral atlas
  plan (tile directions/bases identical to playback selection),
  CPU reference rasteriser (per-texel orthographic raycast,
  albedo/coverage + normal/depth), packed GPU triangle layout.

- **Far impostors + screen-error LOD** (`src/far_impostor.rs`):
  the crowd impostor technique generalised to terrain/props/
  vegetation. Octahedral descriptor contract (atlas grid/tile,
  channels, bounding sphere, cook-declared geometric error,
  alpha threshold; validated, memory-accounted), playback tile
  selection with angular error using the identical bake mapping,
  and full-mesh / cluster-LOD / impostor / culled selection by
  projected screen-space error (same formula as
  `tork_meshlet::cluster_lod`) with per-kind thresholds,
  hysteresis + crossfade switcher, and screen-size-aware budget
  allocation.

- **Far-impostor submission** (`src/impostor_submit.rs`):
  LOD cut + octahedral tile selection -> per-atlas instanced
  billboard batches (64-byte packed instances: centre/radius,
  tile UV rect, billboard basis, alpha threshold, crossfade),
  frustum culling, front-to-back ordering, hard instance cap
  dropping smallest-on-screen first, exact accounting (every
  object in exactly one bucket), descriptor derivation from
  the bake plan.

GPU halves: `gpu/tork_vat_bake_rd.gd` + `gpu/shaders/vat_bake.glsl`,
`vat_deform.glsl`, `impostor_bake.glsl` on Godot's
RenderingDevice; submission consumer
`gpu/tork_impostor_submit.gd` (MultiMesh + billboard shader
`gpu/shaders/impostor_billboard.gdshader`, selection math
mirroring this crate). Lavapipe bake/deform/submission
readback self-test in the gpu-shaders CI job
(`CHUNK3_SELFTEST`, `IMPOSTOR_SUBMIT_SELFTEST`,
`IMPOSTOR_DEMO` ring draw).

## Tests (30, all passing)

Distance tier selection, hysteresis in both directions, budget
downgrading (far agents first, total within budget), VAT looping
wrap and non-looping clamp, UV/decode/interpolate values,
octahedral roundtrip including both poles, atlas grid selection,
VAT bake roundtrip/rejection/quantisation/packing, impostor bake
coverage + bake/selection tile agreement, basis orthonormality
including poles, plus far-impostor screen-error formula,
tier walk full->cluster->impostor->culled, descriptor
validation, octahedral bake/playback agreement, hysteresis
anti-flicker, crossfade monotonicity and screen-size budget,
plus submission cut accounting, tile/UV/basis agreement,
batch sorting, cap dropping, frustum culling, validation and
hysteresis persistence across frames.

## Honest limits

- Baking (CPU reference + GPU compute) and far-impostor draw
  submission (MultiMesh billboards) exist; VAT draw submission
  is still the caller's (bind the deformed buffer and draw).
  Impostor GPU bake uses face normals (CPU reference
  interpolates corner normals); VAT storage is RGBA32F (exact;
  16-bit storage is a queued format choice with a computed
  error bound, not a silent approximation).
- Tier costs (100/25/6/0) are planning units for the allocator,
  not measured GPU timings; tune per platform and character.
- VAT playback is uniform-rate per clip; per-agent phase/speed
  variation is the caller's offset into `sample(time)`. Normals in
  a second texture are not modelled here.
- Octahedral mapping distorts near the fold; atlas resolution and
  frame count decide quality, and lighting/shadow for impostors is
  out of scope.
- Crowd budget allocation is greedy nearest-first, not optimal
  packing, and ignores screen-space size; the far-object
  allocator (`assign_far_budget`) is screen-size aware instead.

- Far-impostor selection trusts the descriptor's declared
  geometric error; measuring it is the cook step's job (a
  labelled estimator ships for unmeasured cooks). Submission
  is proven on lavapipe (cut, batches, node, demo draw); no
  measured draw-call/frame-time proof on a real device yet.

Queued: 16-bit VAT storage option, cook-time measured
geometric error, real-device submission measurement.
