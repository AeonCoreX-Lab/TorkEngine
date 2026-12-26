# tork_gi — voxel SDF bricks + radiance cascades (Rust)

Global-illumination building blocks, own implementation from the
published methods — no external GI SDK is a dependency or a
default, and no other project's code was copied:

- **Voxel SDF brick grid (Brixelizer-style)**, after AMD's
  Brixelizer / FidelityFX Brixelizer GI idea of sparse SDF bricks
  for ray-traced GI/AO. Sphere and axis-aligned-box occluders
  (albedo + emissive) are baked into sparse 8x8x8-voxel bricks;
  only bricks near or inside geometry are allocated. Empty space
  allocates nothing and samples as the narrow-band width — a
  conservative lower bound on true distance, which keeps sphere
  tracing safe. Trilinear SDF/material sampling, gradient normals,
  sphere-trace ray queries (hit distance/point/normal/albedo/
  emissive), and an SDF ambient-occlusion estimate (march along
  the normal, accumulate surface intrusion).
- **2D radiance cascades**, after Sannikov, "Radiance Cascades"
  (2023). Each level doubles probe spacing and ray directions and
  covers the next distance interval `[(2^l - 1)L, (2^(l+1) - 1)L]`,
  so intervals tile with no gaps. Levels merge top-down through
  per-ray transmittance (own interval hit + transmittance x upper
  cascade sampled bilinearly in space, linearly in angle, with a
  uniform background beyond the farthest interval). Scene
  occluders are emissive circles and segments (walls/emitters).
  Sample merged radiance in a direction or mean irradiance at a
  point.

API sketch:

```rust
use tork_gi::{sphere_trace, BrickGrid, CascadeOccluder, CascadeSettings,
              Occluder, RadianceCascades, Scene2D, Vec2, Vec3};

let occ = vec![Occluder::sphere(Vec3::ZERO, 1.0)
    .with_emissive(Vec3::new(2.0, 1.0, 0.5))];
let grid = BrickGrid::build(&occ, Vec3::splat(-2.0), 0.0625, [8, 8, 8], 0.0);
let d = grid.sample_sdf(Vec3::new(1.5, 0.0, 0.0)); // ~0.5
let hit = sphere_trace(&grid, Vec3::new(-1.9, 0.0, 0.0),
                       Vec3::new(1.0, 0.0, 0.0), 10.0);

let mut scene = Scene2D::new();
scene.add(CascadeOccluder::circle(Vec2::new(6.0, 4.0), 0.75, Vec3::splat(3.0)));
let rc = RadianceCascades::build(&scene, CascadeSettings::default());
let irradiance = rc.sample_irradiance(Vec2::new(5.0, 4.0));
```

Tests: 10 (SDF sign/distance/monotonicity, box SDF + material,
brick sparsity + far-field band value, ray hit/miss/cutoff,
occlusion darker in a corner than open floor, cascade structure
— doubling spacing/directions, gapless intervals — brighter near
emissive than far, wall occludes, background shows through,
bitwise determinism). Run: `cargo test --release`.

Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs under
parallel load): `cargo run --release --example bench`

- Brick bake, 16^3 bricks at 6.25 cm voxels (8 m region, sphere +
  floor + emissive box): 76 ms, 1,752 of 4,096 bricks allocated,
  ~24 MiB (28 bytes/voxel: SDF + albedo + emissive)
- 4,096 sphere traces against that grid: 27 ms (2,332 hits)
- Cascade bake, 5 levels over 8x8 m: 1.1 ms, 5,496 probe rays,
  reach 15.5 m

Absolute numbers are inflated by the shared/throttled VM —
re-measure on target hardware before quoting them elsewhere.

Honest limits: **CPU reference implementation** — no GPU compute
or hardware ray-tracing port yet (same math, queued); that port
is where this becomes a per-frame GI system rather than a
bake/query library. Brick grid bakes analytic sphere/box
occluders only (no mesh voxelisation, no dynamic refit, no
compression — 28 bytes/voxel is uncompressed). Cascades are 2D
only and lit by emissive surfaces + uniform background (no
diffuse albedo bounce, no 3D cascades yet); coarse upper levels
can leak light around thin walls, as radiance cascades do.
Sphere tracing steps at 90% of sampled distance to stay safe
under trilinear interpolation error.
