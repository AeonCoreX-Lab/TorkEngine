# tork_npr — anime / NPR shading CPU reference (Rust)

Zero dependencies. This crate is the **CPU reference** for
TorkEngine's anime/NPR shading terms: the same algebra the GPU
shaders will run, kept in plain Rust so every term is unit-testable
without a renderer. GPU shader ports and editor/material wiring
are queued separately and do not exist yet.

Modules:

- `toon` — two-tone and three-tone ramps over a half-Lambert term
  (`dot(n, l) * 0.5 + 0.5`), with softened thresholds, shadow
  levels, a cool-tint shadow colour, and hard `tone_index` masks.
  Inverted/out-of-range parameters are sanitised, and shading is
  monotonic in the light term by construction.
- `face_shadow` — SDF face-shadow thresholding: a painted gradient
  texture value is compared against a threshold derived from the
  light azimuth (ahead = fully lit, 90° = half, behind = shadow),
  with left/right mirrored sampling and a fade-out when the light
  is near-vertical and azimuth is meaningless.
- `rim` — fresnel rim light with a crisp threshold cut and light
  gating (lit side only, everywhere, or shadow side only).
- `outline` — inverse-hull outline extrusion width: fixed world
  width or constant-screen-width scaling with min/max clamps, a
  pixels-to-world-width helper, and an optional depth offset.
- `hair` — quantised anisotropic hair highlight band (Kajiya-Kay
  axis, band centre/width/softness/shift) for the flat "angel
  ring" stripe.
- `interior` — interior mapping: view ray into a unit box behind a
  window quad, first interior face (back/side/floor/ceiling) and
  its UV, deterministic per-window room selection from grid
  coordinates, and room-atlas UV mapping.

All helpers are total: NaN/degenerate input is sanitised instead
of propagating into colours.

## Licence note (concept references)

lilToon and Poiyomi shaders were consulted **only as concept
references** for which shading terms an anime material needs
(toon ramps, SDF face shadow, rim, outline, hair band). No code,
shader source, texture, or asset from either project is copied,
ported line-by-line, or included here; every formula above is a
standard published technique (half-Lambert ramps, fresnel rim,
Kajiya-Kay, inverse hull, interior mapping) implemented from
scratch. **Verify before upstream:** before any of this is wired
into a shipped shader or compared against those projects'
behaviour, re-check their current licences and terms — this note
records intent, it is not a licence audit.

## Honest limits

- **CPU reference only.** No GLSL/WGSL, no Godot RenderingDevice
  material, no editor UI. A term existing here does not mean it
  renders; GPU/editor wiring is queued.
- No texture sampling: SDF values, tangents, and outline normals
  are inputs the caller supplies. Painted SDF face textures and
  smoothed outline normals are art-pipeline work, not done here.
- Interior mapping assumes a unit box per window with the window
  on the front face; per-room depth scaling, parallax-corrected
  cubemaps, and lit-window emissive variation are not modelled.
- Colours are linear RGB multipliers; tone mapping, colour-space
  conversion, and light colour/intensity belong to the renderer.
- One light direction per term; multi-light toon accumulation
  policy is a renderer decision, not made here.
