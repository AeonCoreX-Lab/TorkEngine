# tork_material — global material parameter collections

Named collections of typed parameters (`weather`, `time_of_day`,
`post_process`, …) that shaders read as uniform blocks and gameplay
drives over time — the "global material parameter collection" pattern:
one authoritative place for values every material shares.

Pure Rust, zero dependencies, edition 2021. Modular: one file per
concern under `src/`.

## What works today

| Area | Module | Coverage |
|---|---|---|
| Typed values | `value` | Float, vec2/3/4, colour (a distinct type from vec4), bool, int; component-wise interpolation, bool/int switch at midpoint |
| Collections | `collection` | Define-once types, type-checked get/set with precise errors, non-finite rejection, defaults + reset, snapshots |
| Dirty tracking | `collection` | Generation counter (bumps only on effective change), coalesced dirty list drained by polling — change listeners without callbacks/re-entrancy |
| Uniform packing | `pack` | std140-style layout: scalar 4/4, vec2 8/8, vec3 16/12 (scalar packs into tail), vec4/colour 16/16, block rounded to 16, zero padding, per-field offsets, generation stamped on the block |
| Animation | `animation`, `collection` | Timed transitions to presets with Linear/SmoothStep/EaseIn/EaseOut, retarget-from-current, manual-set-wins, zero-duration instant apply, all-or-nothing validation |
| Weather presets | `animation` | `dry` / `drizzle` / `rain` / `storm` over `rain_intensity`, `wind_strength`, `wind_direction`, `wetness`, `puddle_amount`, `fog_density` |
| Registry | `system` | Named collections, aggregated dirty polling, per-frame transition updates, pack-by-name |

## Honest limits

- **No GPU upload.** `pack()` returns bytes + layout; creating/updating
  the actual uniform buffer and binding it is the renderer's job. The
  generation stamp exists so the renderer can skip unchanged uploads.
- Packing is std140-*style* for scalars/vectors only: no arrays, no
  nested structs, no matrices. If a shader block needs those, this
  crate's layout will not describe it — the field types and order in
  the shader declaration must match the collection definition exactly.
- Colours are stored as given (assumed linear RGBA); no sRGB
  conversion, no range clamping (HDR values > 1 are allowed).
- Interpolation is per-parameter linear in value space — no colour-space
  awareness, no curve assets, no keyframe tracks. Weather values are
  normalised 0–1 conventions, not physical units.
- Single-threaded; names are strings looked up in a hash map (define
  order is preserved for layout). Fine at global-parameter scale, not
  a per-instance material system.

## Licence

TorkEngine's own code here is MIT (see repo `LICENSE.md`).
