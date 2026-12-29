# tork_terrain — terrain authoring core (Rust)

Zero-dependency terrain authoring for TorkEngine. Terrain3D
remains the editor terrain addon; this crate is the gap layer
next to it (roadmap item: editor terrain sculpt/paint,
evaluation-first): the data model and operations an editor
plugin drives, headless-testable with no editor dependency.
Painted weights are the mask source for `tork_pcg` scatter and
material-parameter globals.

## How it works

- **Heightfield + paint** (`heightfield`, `paint`): regular
  height grid (bilinear sampling, full-resolution normals,
  slope) and up to 8 splat layers whose weights always sum to
  1 — every mutation re-normalises.
- **Brush** (`brush`): circular dabs with constant/linear/
  smooth falloff. Sculpt modes raise, lower, smooth (toward
  the pre-dab mean, no scan-order bias) and flatten (toward a
  target height); paint blends a layer toward full coverage,
  scaling the others proportionally. A dab returns the sparse
  delta patch it caused.
- **Command undo** (`command`): every edit is a command of
  sparse before/after deltas, never a full-field copy. A
  stroke (many dabs, sculpt + paint mixed) coalesces into one
  undo step — earliest `before`, latest `after`, no-ops
  dropped. History is bounded; a new edit clears redo.
- **Chunk LOD + apron** (`chunk`): square chunks at LOD step
  `1 << lod`, each with an apron (skirt) ring — border vertices
  duplicated and dropped by `apron_depth` — hiding cracks
  against coarser neighbours at any LOD difference. Normals
  and splat come from full resolution so they do not pop.
- **GPU upload** (`gpu_upload`): interleaved 48-byte vertices
  (position/normal/UV/splat), border- and normal-aware
  dirty-chunk tracking (a dab dirties only its footprint
  chunks plus border neighbours; undo/redo re-dirty the same
  chunks), and budgeted upload plans that defer the remainder
  to later frames with a one-chunk progress guarantee. The
  editor session (`command::TerrainEditor`) tracks the dirty
  set itself, starting all-dirty for the first upload.
- **Region grass** (`grass`): deterministic scatter inside an
  authored rectangle, filtered by slope, height and paint
  layer weight (painting rock over a meadow clears its grass),
  with minimum spacing (hash grid) and an instance cap. Same
  seed, same instances, every machine.

## Honest limits

Consumers: `gpu/tork_terrain_rd.gd` (RenderingDevice
vertex/index buffers, dirty-only `buffer_update` re-uploads,
offscreen draw proof on lavapipe) and the editor plugin's
chunked `ArrayMesh` terrain node with a 3D viewport brush
(dirty-chunk rebuilds, splat-texture shader, grass MultiMesh,
HeightMap collision). No Terrain3D file-format interop yet.
Aprons hide cracks but do not stitch; very deep aprons on
cliffs can show as skirt walls. Vertex splat carries paint
layers 0-3; layers 4-7 ride the editor material's second
splat texture. Lavapipe proof is wiring/rasterisation, not
real-GPU frame cost.

## Tests

`cargo test --release` — sculpt falloff + undo/redo, stroke
coalescing, paint sum-to-one, flatten/smooth, history limit,
chunk LOD/apron counts and shared-border agreement,
deterministic paint/slope-filtered grass with spacing, and
GPU packing layout / dirty-chunk border rules / budgeted
plans / editor dirty integration (`tests/gpu_upload.rs`).
