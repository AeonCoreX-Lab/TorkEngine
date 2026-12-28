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

GPU halves: `gpu/tork_vat_bake_rd.gd` + `gpu/shaders/vat_bake.glsl`,
`vat_deform.glsl`, `impostor_bake.glsl` on Godot's
RenderingDevice; lavapipe bake/deform readback self-test in the
gpu-shaders CI job (`CHUNK3_SELFTEST`).

## Tests (15, all passing)

Distance tier selection, hysteresis in both directions, budget
downgrading (far agents first, total within budget), VAT looping
wrap and non-looping clamp, UV/decode/interpolate values,
octahedral roundtrip including both poles, atlas grid selection,
VAT bake roundtrip/rejection/quantisation/packing, impostor bake
coverage + bake/selection tile agreement, basis orthonormality
including poles.

## Honest limits

- Baking exists (CPU reference + GPU compute), but draw
  submission does not: no MultiMesh wrapper yet — the caller
  binds the baked textures / deformed buffer and draws.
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
- Budget allocation is greedy nearest-first, not optimal packing,
  and ignores screen-space size (a near but tiny agent still wins
  budget over a far large one).

Queued: Godot MultiMesh wrapper, screen-size aware budget
scoring, 16-bit VAT storage option.
