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

The CSG approach follows the idea of the Manifold library
(elalish/manifold; Apache-2.0 expected — verify at integration time).
No Manifold code is used or copied here. An FFI binding to Manifold
for exact, guaranteed-manifold booleans is queued; until then this
SDF core is the in-editor modeling backend.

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
