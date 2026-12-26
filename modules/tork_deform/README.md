# tork_deform — Runtime Virtual Texturing + deformation (Rust)

Godot has neither RVT nor runtime terrain/texture deformation
built in. This module provides both cores, own implementation:

- **Deformation field** (`src/field.rs`): world-space grid of
  height offset + darkening. Stamps: mud/snow tracks along a
  segment, bullet/impact holes (dent + dark centre), raise
  (snow/dirt piles), paint (scorch/oil). Cosine falloff, depth
  clamp, recovery (snow refills tracks), dirty-rect tracking
  for partial GPU upload, bilinear sampling for feet/physics.
- **RVT page cache** (`src/pages.rs`): tile residency in a
  fixed-size GPU atlas, LRU eviction, nearest-first render
  priority, hit/miss/eviction stats.
- **Compute shader** (`shaders/deform_stamp.glsl`): the same
  stamp math for a Godot RenderingDevice RG32F storage image
  (render-target deformation). Written, **not yet GPU-verified**
  (no GPU in the build environment) — queued verification, not
  claimed working.

Resolution note: feature size must match field texel size
(e.g. a 0.1 m bullet hole needs a field finer than ~0.2 m/texel
or it dilutes across texels — measured in tests).

Tests: 6 (track depress/darken, bullet hole, clamp+recover+
reset, out-of-bounds safety, LRU eviction, tile priority).
Bench (2026-12-26, CPU): 1200 track stamps on a 1024x1024
field 0.57 ms total; 1000 bullet stamps 0.08 ms total.

Queued: Godot RenderingDevice atlas/page-table wiring, terrain
shader sampling the field, GPU verification of the shader.
