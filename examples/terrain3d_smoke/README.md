# Terrain3D smoke test

Headless proof that the pinned Terrain3D addon loads in a
TorkEngine (Godot 4.8) build and can create a terrain, import a
heightmap, and answer height queries. This is a smoke test, not
the Terrain3D integration itself: no editor sculpting, textures,
instancing, collision, navigation, or export is exercised.

## Pin

| | |
|---|---|
| Upstream | https://github.com/TokisanGames/Terrain3D |
| Version | 1.1.0, tag `v1.1.0-stable` |
| Commit | `629bbd65526bbdc3d1aa371840c7028055c30b02` |
| Licence | MIT (notice ships in the addon as `LICENSE.txt`) |
| Godot | 4.5–4.8+ per upstream; TorkEngine pins Godot 4.8 |
| Release zip SHA-256 | `51b78bc758f5759cbc8eaaab14e5cf4e8661717e265fdd760f5abf945f15b243` |

Verification background: `docs/step-b-verification.md`. The
SHA-256 is the digest published by the GitHub releases API for
`Terrain3D_v1.1.0-stable.zip`, confirmed against a local download
on 2026-12-26. The zip does not embed the commit hash, so the
binding pin is tag + SHA-256; the commit is recorded for anyone
building Terrain3D from source instead.

Terrain3D is a compile-time module in the two-tier module system
(`docs/module-toggles.md`): off means not built/shipped at all.
It is **not vendored** in this repo — `addons/` here is
git-ignored and populated by the fetch script.

## Run

```sh
cd examples/terrain3d_smoke
./fetch_terrain3d.sh                 # download + verify + install addon
./fetch_terrain3d.sh --check         # verify an existing install (offline)
godot --headless --import --path .   # one-time import
godot --headless --path . --quit-after 30
```

Use the TorkEngine binary in place of `godot` when testing our
own build. Offline: point `TORK_TERRAIN3D_ZIP` at a local copy of
the release zip; the checksum is still verified. Downloads are
cached under `~/.cache/torkengine/` (`TORK_CACHE` overrides).

## What the smoke does

`main.gd` (test harness only; engine code is Rust) checks, in
order:

1. `addons/terrain_3d/terrain.gdextension` exists.
2. The native `Terrain3D` class is registered (ClassDB lookup —
   the script never names the class directly, so it still parses
   when the addon is absent).
3. A `Terrain3D` node instantiates, enters the tree, and reports
   version `1.1.0`; `data`, `material`, and `assets` are non-null.
4. A synthetic 256×256 ramp heightmap imports via
   `Terrain3DData.import_images` (the same entry point as the
   upstream code-generated demo), producing at least one region.
5. `Terrain3DData.get_height()` at the centre returns a finite,
   plausible value (~5.0 for the ramp).

## Markers and exit codes

Grep the marker, not just the exit code:

| Marker | Meaning | Exit |
|---|---|---|
| `TERRAIN3D_SMOKE_OK version=1.1.0 regions=N centre_height=H` | Addon present and working | 0 |
| `TERRAIN3D_SMOKE_SKIPPED reason=...` | Addon not fetched yet | 0, or 1 if `TORK_TERRAIN3D_REQUIRED=1` |
| `TERRAIN3D_SMOKE_FAILED reason=...` | Addon present but broken (class not registered, version mismatch, import/height failure) | 1 |

CI that has run the fetch step should set
`TORK_TERRAIN3D_REQUIRED=1` so a missing addon cannot pass
silently as a skip.

## Honest limits

- Verified on Linux x86_64 headless only (see the commit/report
  that added this). Android/Windows/macOS/Web binaries ship in
  the same zip but were not run here; upstream calls mobile and
  web experimental.
- Headless uses the dummy rendering driver: this proves the
  GDExtension loads and the data path works, not that terrain
  renders correctly. A visual check in the editor (Forward+ and
  Compatibility; the project defaults to GL Compatibility like
  `examples/smoke/`) is still required before claiming more.
- The editor plugin is enabled in `project.godot` for editor
  use; the runtime smoke does not depend on it.
- Prebuilt upstream binaries are used for the smoke. Building
  Terrain3D from the pinned commit (SCons + pinned godot-cpp)
  remains the preferred long-term path for shipped builds, e.g.
  for macOS signing.
