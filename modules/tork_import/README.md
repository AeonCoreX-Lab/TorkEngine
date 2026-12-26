# tork_import — asset import pipeline core (Rust)

One cooked `Scene` type (meshes: positions/normals/UVs/triangle
indices/material; PBR-ish materials; node graph with column-major
transforms) produced by three backends, so downstream engine code
never cares which importer ran:

| Backend | Formats | Availability |
|---|---|---|
| Native OBJ (+MTL) | `.obj` | always, pure Rust, zero dependencies |
| Native glTF 2.0 | `.gltf`, `.glb` | always, pure Rust, zero dependencies |
| Assimp FFI | FBX, Collada, STL, PLY, 3DS, X, ... (Assimp's full list) | opt-in Cargo feature `assimp`, links the Assimp C library |

`import_path()` dispatches by extension: OBJ/glTF/GLB go to the
native core; anything else goes to Assimp when the feature is on and
is an honest `Unsupported` error when it is not. The native core is
the pipeline default (no C++ dependency, deterministic, testable);
Assimp is the long-tail backend for formats artists actually hand
over (above all FBX).

## Assimp licence verdict (verified from source, 2026-12-26)

- Source: `github.com/assimp/assimp`, `LICENSE` file read at
  main `443680bc3b414fe2044114676067eeb1ee177d17` (2026-12-25) and
  release tag **v6.0.6** (`a79ff6bbce54d3e01186a918dc6374ed55317426`),
  which is the pinned version for this module.
- **BSD-3-Clause** — © 2006-2026 assimp team. Redistribution in
  source/binary form permitted with copyright notice + disclaimer;
  no endorsement by name. Compatible with TorkEngine's MIT parts:
  keep the Assimp copyright/licence notice in binary distributions
  (NOTICE/licence screen) when the `assimp` feature ships.
- The bundled Poly2Tri component is also BSD-3-Clause (same file).
- Exception in the same file: `test/models-nonbsd/` models are under
  their creators' terms — never ship or copy those. This module uses
  none of them; test fixtures are hand-written/generated here.
- No Assimp source is vendored into this repo. The FFI layouts in
  `src/assimp_ffi.rs` are transcribed from the v6.0.6 C headers
  (`scene.h`, `mesh.h`, `material.h`, `types.h`, `postprocess.h`).

## Building the Assimp backend

```sh
git clone --depth 1 --branch v6.0.6 https://github.com/assimp/assimp
cmake -S assimp -B assimp-build -DCMAKE_BUILD_TYPE=Release \
      -DBUILD_SHARED_LIBS=OFF -DASSIMP_BUILD_TESTS=OFF \
      -DASSIMP_BUILD_ASSIMP_TOOLS=OFF -DASSIMP_NO_EXPORT=ON
cmake --build assimp-build -j4
ASSIMP_LIB_DIR=$PWD/assimp-build/lib ASSIMP_STATIC=1 \
  cargo test --release --features assimp
```

`ASSIMP_LIB_DIR` points at the directory holding `libassimp`;
omit `ASSIMP_STATIC=1` for a shared library. Post-processing
requested: triangulate, join identical vertices, sort by primitive
type, tangent-space calculation, plus smooth normals / UV flip when
`ImportOptions` asks.

## Native backend coverage

OBJ: `v`/`vt`/`vn`, all four face index forms, negative relative
indices, polygon fan triangulation, `o`/`g` groups and `usemtl`
runs split into meshes, `mtllib` (`newmtl`, `Kd`, `d`/`Tr`, `Ns` ->
roughness via sqrt(2/(Ns+2)), `map_Kd`), per-mesh vertex dedup on
the (position, uv, normal) tuple, smooth-normal generation.

glTF 2.0/GLB: embedded base64 and external buffers, GLB binary
chunk, interleaved buffer views (byteStride), all component types
with normalized-integer conversion, POSITION/NORMAL/TEXCOORD_0,
indexed or sequential primitives, triangle list/strip/fan, PBR
metallic-roughness materials with base-colour texture reference,
node graph (matrix or TRS).

## Honest limits

- No skins, animations, morph targets, cameras or lights in `Scene`
  yet — from any backend, Assimp included. They need their own
  pipeline stage (skeleton/animation types), not a silent drop
  disguised as support; mesh/material/node import is what this
  module claims.
- glTF sparse accessors are rejected with `Unsupported`, not misread.
  Extra UV sets, vertex colours and tangents are not imported yet.
- OBJ free-form geometry (`curv`/`surf`) and line/point elements are
  ignored; faces are the mesh.
- Texture references are names/URIs only; decoding/cooking textures
  belongs to the asset cooker (`tork_assets` graph).
- The Assimp backend needs a locally built/installed libassimp at
  link time; CI without it builds the native core only. Android/
  Windows Assimp builds are not verified yet.

## Tests and bench

Tests: `tests/import.rs` with fixtures in `tests/fixtures/`
(hand-written cube OBJ+MTL, generated quad glTF). 9 tests in the
native build; with `--features assimp` the Assimp OBJ + STL
end-to-end test runs instead of the no-Assimp error test (STL is a
format the native core does not cover). Verified 2026-12-26 against
a locally built static Assimp v6.0.6.

Bench (`examples/bench.rs`, generated 400x400 grid = 160,000
vertices / 318,402 triangles, 2026-12-26, release):
- native OBJ: 12.7 MB text in, ~290-330 ms (~1.0 Mtri/s)
- native GLB: 7.0 MB binary in, ~36-40 ms (~8-9 Mtri/s)
- Assimp backend on the same OBJ: ~1.17 s (includes tangent-space
  calculation and vertex joining post-processing)
