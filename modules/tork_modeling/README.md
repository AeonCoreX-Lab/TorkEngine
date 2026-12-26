# tork_modeling — in-editor mesh modeling core (Rust)

Own implementation, zero dependencies, edition 2021.

- **Mesh**: indexed triangles (positions/normals/indices), signed
  volume, surface area, AABB bounds, affine transform (translate /
  scale / axis-angle rotate / mirror with winding fix), merge,
  area-weighted normal recompute, closed-manifold edge check.
- **Primitives**: box (flat-shaded), UV sphere, capped cylinder,
  cone — closed, outward-wound, Y-up, centred at origin.
- **Extrusion**: simple-polygon (concave OK) extrusion along +Z with
  ear-clipped caps; CW or CCW input.
- **Lathe/revolve**: `[radius, y]` profile swept around Y, end caps.
- **SDF booleans**: box / sphere / cylinder / capsule fields with
  union, intersection, difference and polynomial smooth union,
  plus translate. Marching-tetrahedra extraction turns any boolean
  tree into a real, watertight mesh with gradient normals.

## Relation to Manifold

Exact CSG is available behind the `manifold-ffi` feature via the
upstream Manifold library (elalish/manifold **v4.0.0**,
Apache-2.0, verified at the pin 2026-12-26): cube/sphere,
translate, union/difference/intersection, volume, and mesh
round-trip through its C API (`manifoldc`). Build the SDK from
the pinned source (`.github/workflows/native-manifold.yml` does
exactly this on ubuntu-24.04 and link-tests it), then:

    TORK_MANIFOLD_LIB_DIR=<dir with libmanifoldc.a/libmanifold.a> \
      cargo test --features manifold-ffi

Without the feature, `manifold_ffi` entry points return a typed
`Queued` error — never a silent SDF fallback. The SDF core above
stays the always-available default backend; no Manifold code is
copied into this repository.

## Honest limits

- Booleans are grid-resolution limited: features thinner than a grid
  cell can vanish or merge; sharp edges come out slightly rounded at
  cell scale. Cost grows cubically with cells per axis.
- SDF boolean distance is exact in sign/on-surface, a lower bound
  elsewhere; smooth union is a blend field, not a true SDF.
- No UVs, no material/face groups, no bevel/fillet, no mesh repair,
  no exact (B-rep) CSG. Extrusion rejects self-intersecting polygons
  (ear clipping fails) rather than healing them. Lathe cap rims shade
  slightly soft (shared rim vertices).
- Extraction bounds must pad past the surface or the mesh is open
  where the surface touches the grid edge (`extract_auto` pads).

Tests: `cargo test --release` (see `tests/modeling.rs`).
