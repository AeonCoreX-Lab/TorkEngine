# Asset pipeline

How art, audio and scenes get from source files into a TorkEngine
game, and the gates they must pass. Engine logic is Rust; the
validator below is a stdlib-only Python build script, like the other
scripts in `scripts/`.

## Flow

```
source assets + ATTRIBUTION.md
        |
        v
scripts/asset-pipeline.py     validate extensions/sizes, SHA-256,
        |                     emit manifest JSON, fail on unknown
        |                     or oversize files
        v
cooking (Rust modules)
  meshes/scenes  -> tork_import   (native OBJ + glTF 2.0 by default;
  |                                Assimp backend opt-in for FBX and
  |                                the long tail)
  |              -> meshoptimizer (simplification / LOD generation,
  |                                via the Rust `meshopt` crate)
  textures       -> tork_basis    (KTX2 container, ETC1S/UASTC
  |                                planning, per-device transcode
  |                                ladder: ASTC -> BC7 -> ETC2 -> ...)
  audio          -> as-is for now (WAV/OGG/MP3/FLAC)
        |
        v
cooked assets + manifest ship in the export
```

Defaults stay the standing TorkEngine rules: Jolt physics, one
renderer (Godot RenderingDevice), FleX/XeSS never defaults. The asset
pipeline changes none of that; it only decides what is allowed in.

## Step 1: validate and manifest

```sh
scripts/asset-pipeline.py path/to/assets --require-attribution
scripts/asset-pipeline.py path/to/assets --out build/asset-manifest.json
```

The script scans recursively and, for every file:

- classifies it by extension into `mesh`, `texture`, `audio` or
  `scene` (table below) — an unknown extension **fails** the run,
  because adding a format is a deliberate pipeline decision;
- checks the size against the per-kind cap and rejects empty files;
- computes the SHA-256, so cooked output can be matched to exact
  source bytes and unchanged assets skip re-cooking
  (`tork_assets` holds the dependency graph / incremental recook set);
- with `--require-attribution`, checks that `ATTRIBUTION.md` at the
  assets root has a row for every asset (see Licence rule).

Metadata beside the assets is skipped, not failed: `ATTRIBUTION.md`,
`README.md`, licence files, Godot `.import` sidecars and `.uid`
files. The manifest lists them under `skipped` so nothing is silently
ignored.

Exit codes: `0` valid, `2` validation failed (no manifest written),
`1` usage/IO error. The manifest is deterministic (sorted paths, no
timestamps) so it can be diffed and committed:

```json
{
  "version": 1,
  "root": "assets",
  "asset_count": 4,
  "total_bytes": 12112,
  "assets": [
    {"path": "meshes/crate.obj", "kind": "mesh", "size": 644,
     "sha256": "..."}
  ],
  "skipped": ["ATTRIBUTION.md"]
}
```

### Allowed extensions and size caps

| Kind | Extensions | Cap per file |
|---|---|---|
| mesh | `.obj .gltf .glb .fbx .dae .stl .ply .3ds .x .blend` | 64 MiB |
| texture | `.png .jpg .jpeg .webp .tga .exr .hdr .svg .ktx2 .basis` | 32 MiB |
| audio | `.wav .ogg .mp3 .flac` | 32 MiB |
| scene | `.tscn .scn` | 16 MiB |

`--max-file-bytes N` overrides every cap (tight mobile budgets,
tests). Caps are for source assets; cooked size is a separate budget.

## Step 2: cook meshes and scenes — `tork_import`

`modules/tork_import/` produces one cooked `Scene` type (meshes,
PBR-ish materials, node graph) from three backends, so downstream
code never cares which importer ran:

- **Native OBJ (+MTL)** and **native glTF 2.0** (`.gltf`/`.glb`):
  always available, pure Rust, zero dependencies. This is the
  pipeline default — prefer glTF/GLB for new art.
- **Assimp FFI** (opt-in Cargo feature `assimp`, pinned Assimp
  v6.0.6, BSD-3-Clause): FBX, Collada, STL, PLY, 3DS, X and the rest
  of Assimp's list, for formats artists actually hand over. When the
  feature is off, those extensions are an honest `Unsupported` error,
  not a silent skip. Keep the Assimp copyright/licence notice in
  binary distributions when the feature ships (see
  `modules/tork_import/README.md` and `docs/licence-audit.md`).

After import, **meshoptimizer** (MIT, integrated via the Rust
`meshopt` crate) simplifies meshes and generates LODs. Simplification
is a cook-time step: source meshes stay untouched, LODs are derived
and recorded against the source hash from the manifest.

## Step 3: cook textures — `tork_basis`

`modules/tork_basis/` is the KTX2 / Basis Universal container and
planning layer: one intermediate encoding (ETC1S for small files,
UASTC for high quality) inside a KTX2 container, transcoded at load
time to the GPU's format (ASTC on mobile, BC7 on desktop, ETC2 as the
OpenGL ES 3.0 baseline, RGBA32 fallback). It validates containers,
plans the transcode ladder, packs atlases and plans mip streaming.

Honest limit: the Basis codec itself (ETC1S/UASTC encode at cook
time, transcode at load time) is **available** behind the `basis-ffi`
Cargo feature; today cooked `.ktx2` files come from external Basis
tools and `tork_basis` handles everything around the codec. Do not
document Basis encoding as built-in until that feature lands.

## Licence rule (non-negotiable)

Every asset needs a row in `ATTRIBUTION.md` at the assets root:
path, source, author, licence, notes. Only two categories ship:

1. **CC0 / royalty-free** assets, or
2. assets with a **recorded licence** that permits the intended use
   (commercial release, redistribution inside a built game).

If the licence cannot be recorded, the asset does not ship — no
"found it online", no placeholder art of unknown origin in a release
build. `--require-attribution` enforces the row's existence; a human
still checks that the recorded licence actually permits the use.
Template: `examples/playable_slice/assets/ATTRIBUTION.md`.

## Worked example

`examples/playable_slice/assets/` is a complete miniature: a
hand-written OBJ crate, a generated checker PNG, a generated collect
blip WAV, a marker scene, and their `ATTRIBUTION.md` (all CC0,
generated/hand-made for the slice).

```sh
scripts/asset-pipeline.py examples/playable_slice/assets \
    --require-attribution
```

## Honest limits

- The validator checks extension, size, emptiness, hash and
  attribution presence. It does **not** parse file contents: a corrupt
  PNG with a `.png` name passes here and fails later in
  `tork_import`/`tork_basis`/Godot import, which is where content
  validation lives.
- Cooking is not one command yet: validation/manifest is scripted,
  `tork_import`/`tork_basis`/meshoptimizer are Rust modules used by
  the engine and tools, and Godot's own importer still handles
  in-editor import. A single `cook` driver tying them together is
  future work, not claimed here.
- Basis encode/transcode is CI-proven via the native codec (see above); Assimp is opt-in and
  needs its pinned library built out-of-tree.
