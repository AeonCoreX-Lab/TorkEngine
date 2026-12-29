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
- **Region grass** (`grass`): deterministic scatter inside an
  authored rectangle, filtered by slope, height and paint
  layer weight (painting rock over a meadow clears its grass),
  with minimum spacing (hash grid) and an instance cap. Same
  seed, same instances, every machine.

## Honest limits

CPU authoring core only: no GPU upload, no editor UI wiring,
no Terrain3D file-format interop yet — that is the
editor-plugin step consuming this crate. Aprons hide cracks
but do not stitch; very deep aprons on cliffs can show as
skirt walls. Grass is instance data, not a renderer.

## Tests

`cargo test --release` — sculpt falloff + undo/redo, stroke
coalescing, paint sum-to-one, flatten/smooth, history limit,
chunk LOD/apron counts and shared-border agreement,
deterministic paint/slope-filtered grass with spacing.
