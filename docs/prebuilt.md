# Prebuilt editor and heavy-backend pack

Heavy native backends are compile-time modules (see
[module-toggles.md](module-toggles.md)): turning one on used to mean
building its SDK from source yourself. The prebuilt system removes
that step. CI builds everything from pinned sources and ships it as
release assets, so enabling a heavy backend is a download, not a
build.

## What a release ships

| Asset | Contents |
|---|---|
| `torkengine-<version>-source.tar.gz` | Full source archive |
| `torkengine-linux-editor.tar.gz` | Branded TorkEngine editor (Linux x64) |
| `torkengine-linux-arm64-editor.tar.gz` | Branded editor (Linux arm64) |
| `torkengine-windows-x64-editor.tar.gz` | Branded editor + export template (Windows x86_64) |
| `torkengine-windows-arm64-editor.tar.gz` | Branded editor + export template (Windows arm64) |
| `torkengine-macos-arm64-editor.tar.gz` | Branded editor `.app` + export template (macOS arm64 / Apple Silicon) |
| `torkengine-android-editor.tar.gz` | Official Android editor APKs (arm64 + x86_64, debug-signed) |
| `tork-heavy-backends-linux-x64.tar.gz` | Heavy-backend pack (Linux x86_64, below) |
| `tork-heavy-backends-linux-arm64.tar.gz` | Heavy-backend pack (Linux arm64, below) |
| `SHA256SUMS.txt` | Checksums for the prebuilt assets |

The heavy-backend pack contains one directory per backend, each with
its libraries, headers and licence/NOTICE files, plus a
`MANIFEST.txt` listing every file:

- Basis Universal (Apache-2.0) — texture codec
- daslang (BSD-3) — default scripting, GDScript stays on alongside
- AMD FidelityFX FSR 3.1 (MIT) — default upscaler
- Manifold (Apache-2.0) — exact CSG
- NVIDIA PhysX (Apache-2.0, **source-built only**) — optional
  physics; default physics stays Jolt
- Quirrel (MIT) — optional scripting, never default
- libpd (BSD-3) + SoLoud (zlib) — synth/audio
- Steam Audio (Apache-2.0, **IPP-off source build**) — spatial audio

NVIDIA FleX and Intel XeSS are **not included** and are never
defaults. No NVIDIA or Valve prebuilt binary is redistributed;
every library in the pack is built in CI from its pinned source.

## Download and enable

1. Download the heavy-backend pack for your architecture
   (`tork-heavy-backends-linux-x64.tar.gz` or
   `tork-heavy-backends-linux-arm64.tar.gz`) and
   `SHA256SUMS.txt` from the release, verify the checksum
   (`sha256sum -c SHA256SUMS.txt`), and unpack:

   ```sh
   tar -xzf tork-heavy-backends-linux-x64.tar.gz
   ```

2. Point each module you want at its unpacked directory. The Rust
   FFI crates read `TORK_<NAME>_LIB_DIR` (and `_INCLUDE_DIR` where
   headers are needed), for example:

   ```sh
   export TORK_DASLANG_LIB_DIR="$PWD/heavy-backends/libdaslang-linux-x64-v0.6.5-bsd3"
   export TORK_BASIS_LIB_DIR="$PWD/heavy-backends/libbasis-linux-x64-v2_50-apache2"
   export TORK_FSR_SDK_LIB_DIR="$PWD/heavy-backends/libffx-fsr3upscaler-vk-linux-x64-v1.1.4-mit"
   ```

   Exact directory names are listed in `heavy-backends/MANIFEST.txt`.

3. Tick the module on in the editor module panel (compile-time tier)
   or enable its Cargo feature (for example `daslang-ffi`,
   `basis-ffi`, `fsr-sdk`). The module links against the prebuilt
   library — no SDK source build, no engine rebuild for the backend
   itself.

4. Export as usual: only enabled modules ship in the exported game.

## How it is built

`.github/workflows/prebuilt.yml` runs the branded editor build and
each `native-*` / `steam-audio` workflow as reusable workflows,
then packs their artifacts with a manifest and SHA-256 checksums.
It runs on demand (`workflow_dispatch`) and automatically as part
of every tagged release (`.github/workflows/release.yml`), which
attaches every platform editor (Linux x64/arm64, Windows
x64/arm64, macOS arm64, Android) and the heavy-backend packs for
both x86_64 and arm64 to the GitHub Release.

## Limits

- Prebuilt editor/template assets cover **Linux x64** and
  **macOS arm64** (Apple Silicon, built on the `macos-15` arm64
  runner), **Windows x86_64** (`windows-2022`), **Linux arm64**
  (`ubuntu-24.04-arm`) and **Windows arm64** (`windows-11-arm`). The
  heavy-backend packs ship for Linux x86_64 and Linux arm64;
  Windows, macOS and Android heavy backends still build from
  source. macOS builds are unsigned/not notarized yet, so
  Gatekeeper may require right-click Open on first launch.
- The pack is built from the same pinned sources as a source build;
  it changes who compiles the SDK, not what is compiled.
- Restricted components keep their rules: FleX/XeSS absent and never
  defaults, PhysX optional, Steam Audio IPP-off.
