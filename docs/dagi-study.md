# daGI study — clipmap GI for large worlds

Study date 2026-12-30. Primary sources: Gaijin's own written
summary of their GDC 2019 talk "Scalable Real-Time Global
Illumination for Large Scenes"
(https://enlisted.net/en/news/show/25/current/), the GDC Vault
session page (https://gdcvault.com/play/1026469/Scalable-Real-Time-Global-Illumination),
the Dagor documentation overview
(https://gaijinentertainment.github.io/DagorEngine/dagor-home/dagor_engine.html)
and the Dagor Engine 5.0 devblog
(https://warthunder.com/en/news/5338-development-dagor-engine-5-0-light-and-shadows-global-illumination-contact-shadows-shadows-on-effects-en.html?page=7).

## Licence note

Dagor Engine is **BSD-3-Clause** (Copyright (c) 2023, Gaijin
Entertainment): https://github.com/GaijinEntertainment/DagorEngine
— code reuse would be permitted with attribution, but first-party
components and 100+ third-party libraries carry separate licences,
so per-file checks would be required before any reuse. **We reuse
none**: the implementation below follows the published algorithm
ideas in TorkEngine's own modular Rust style, as with the earlier
O3DE/Dagor study (`docs/o3de-dagor-study.md`).

## What daGI does (published design)

- A **voxelised lit scene** in nested 3D clipmap grids around the
  camera (toroidal addressing, so movement copies nothing), plus
  nested **irradiance grids** storing ambient cubes.
- The scene clipmap is filled **temporally from the G-buffer**:
  stochastically chosen shaded pixels are relit with the current
  irradiance field and exponentially averaged into voxels, which
  is what produces multi-bounce transport.
- Irradiance cells refresh under a **budget** (queues prioritising
  never-updated geometry-intersecting cells, then age-weighted
  stochastic selection), ray-casting the voxel scene brute-force
  rather than cone tracing, so thin geometry is not skipped.
- **Semi-transparent voxel opacity** for foliage, fill-in of fresh
  cells from coarser levels / heightmap / collision so light does
  not bleed, **invalidation** boxes for destruction, cascade seam
  blending at shading time, sky/environment radiance on ray miss.
- Reported by Gaijin: under 1 ms on PS4-class hardware, ~31 MB
  total for their configuration. Those are their numbers on their
  hardware, not ours.

## What TorkEngine already had, and the gap

`tork_gi` already had sparse SDF bricks (Brixelizer-style) and a
3D radiance-cascade solver — strong for a bounded volume solved
per update, but not a camera-following large-world structure with
temporal amortisation. The daGI-shaped gap was exactly that:
toroidal clipmaps, lit-voxel feedback, budgeted refresh.

## Implemented (own style, `modules/tork_gi`)

- `ambient_cube.rs` — ambient-cube directional irradiance,
  squared-component resolve.
- `clipmap.rs` — `ClipmapGi`: nested toroidal levels (same texel
  count, doubling cell size/extent), `move_to` fill-in from the
  coarser level, `inject_surface` lit-radiance + opacity feedback
  (multi-bounce by iteration), `invalidate_box`, budgeted
  stochastic `update` (never-updated geometry cells first, then
  age-weighted), brute-force voxel ray traversal with
  accumulate-and-extinct for foliage opacity, trilinear sampling
  with cascade seam blending, sky on miss/outside.

## Honest limits

CPU reference implementation. No RenderingDevice compute pass,
G-buffer injection, or volume-texture upload consumes this yet —
that GPU wiring is the queued next step, and no frame-time or
phone claim is made before it is measured on device. Ray
traversal is fixed-step marching, not DDA; scene injection is
per-sample API, not mesh voxelisation.
