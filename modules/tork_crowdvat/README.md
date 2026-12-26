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

## Tests (8, all passing)

Distance tier selection, hysteresis in both directions, budget
downgrading (far agents first, total within budget), VAT looping
wrap and non-looping clamp, UV/decode/interpolate values,
octahedral roundtrip including both poles, atlas grid selection.

## Honest limits

- Math only: no baking tool (skeleton animation -> VAT texture),
  no impostor atlas capture, no shaders, no renderer/Godot
  integration. The caller owns textures and draw submission.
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

Queued: Godot MultiMesh wrapper, VAT bake tooling, screen-size
aware budget scoring.
