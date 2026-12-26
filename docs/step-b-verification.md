# Step B verification: Terrain3D pin, ozz-animation, Steam Audio

Verified 2026-12-26 by web search plus shallow clones of the pinned
tags into `/tmp` (`/tmp/t3d`, `/tmp/ozz`, `/tmp/sa`), reading the
licence and build files in the clones. Nothing here was built or run
inside TorkEngine; integration is still to do. This is an engineering
summary, not legal advice. TorkEngine's upstream pin at verification
time: Godot `4.8-stable`, commit
`6b1d9928daae3867beddb1110a99468b4b09cf34` (`upstream.json`).

## 1. Terrain3D — pin v1.1.0-stable

- **Latest release:** v1.1.0, tag `v1.1.0-stable`, tag object
  `f1034f45a4fe2435404d2c8ad5c3c8e5e087ecb8`, peeled commit
  `629bbd65526bbdc3d1aa371840c7028055c30b02` (commit dated
  2026-11-02, "Update terrain.gdextension with potential platforms";
  `git ls-remote --tags` 2026-12-26 shows no newer tag). Release
  listings date the v1.1.0 release 2026-10-30; the tag commit date
  being later suggests the tag/assets were touched after first
  publication — one more reason to pin the commit, not just the tag
  name.
- **Godot 4.8 compatibility: yes, explicitly.** The v1.1.0 release
  notes state "Supports Godot 4.5-4.8+" and headline "support for
  Godot 4.8, C# bindings, an ocean mesh…, texture displacement, AO
  texture support, better web and mobile support, and over 380
  updates". The shipped `terrain.gdextension` in the clone declares
  `compatibility_minimum = 4.5` and no `compatibility_maximum`, with
  library entries for Windows (x86_64, arm64), Linux (x86_64, arm64),
  macOS, Android (arm64, arm32, x86_64), iOS and Web (wasm32,
  threads/no-threads). Release notes still call mobile and web
  experimental. The previous line, v1.0.2-stable, supports Godot
  4.4–4.7 only, so 1.1.0 is the first line usable on our 4.8 pin.
  Note the 1.0 → 1.1 API changed; there is no legacy API to preserve
  in TorkEngine yet, so adopt 1.1 directly.
- **Licence: MIT**, read in the clone at `LICENSE.txt`:
  "Copyright (c) 2023-2026 Cory Petkovsek, Roope Palmroos, and
  Contributors", standard MIT terms (retain copyright + permission
  notice in all copies/substantial portions). README repeats MIT.
  No other licence file at repo root; the `godot-cpp` submodule
  (pinned in-tree at `60b5a4196de8442b43b32ba68ebe1e79cfcb762f`,
  branch `master` in `.gitmodules`) is Godot's own MIT code, only
  needed if building from source.
- **Recommended pin (exact):**
  - Repo: https://github.com/TokisanGames/Terrain3D
  - Tag: `v1.1.0-stable`
  - Commit: `629bbd65526bbdc3d1aa371840c7028055c30b02`
  - Record both in the module registry when integrated; fetch by
    commit so a moved tag cannot silently change the code.
- **Integration path:** it is a C++ GDExtension addon
  (`addons/terrain_3d`), not engine-core code, so it fits the
  patch-layer model: vendor/fetch the pinned release zip
  (`Terrain3D_v1.1.0-stable.zip`) or build from source with SCons +
  the pinned godot-cpp, enable the plugin in the project, ship the
  MIT notice. Building from source is preferable long-term (own
  signing on macOS, matches our Godot build), but the prebuilt zip
  is the fastest way to smoke-test on 4.8 first. Docs in the clone
  (`doc/docs/installation.md`, `platforms.md`,
  `building_from_source.md`) cover install/upgrade and per-platform
  caveats (macOS quarantine on release binaries, iOS unsigned).

## 2. ozz-animation — MIT, latest 0.17.0

- **Licence: MIT, verified from source.** `LICENSE.md` in the clone
  at tag `0.17.0`: "ozz-animation is hosted at
  http://github.com/guillaumeblanc/ozz-animation and distributed
  under the MIT License (MIT). Copyright (c) 2020 Guillaume Blanc",
  followed by the standard MIT text. (GitHub's licence detector
  shows "Other/NOASSERTION" because of the preamble line; the file
  itself is plain MIT.) Obligation: retain the copyright/permission
  notice in copies/substantial portions.
- **Latest version: 0.17.0** (`git ls-remote --tags` 2026-12-26;
  tag object `83b35f166a2a7891b17c9839e79ade7602720962`, peeled
  commit `744eb9d99f606eda849acb0b1204f7a3dc20bca1`, dated
  2026-08-01; `CHANGES.md` top entry is "Release version 0.17.0").
  Pin tag `0.17.0` + that commit.
- **Scope/dependencies:** C++ skeletal-animation runtime (loading,
  sampling, blending, IK) plus offline conversion tools. Runtime
  libraries (`ozz_base`, `ozz_animation`, `ozz_geometry`) depend
  only on C++17 and the C/C++ standard libraries, no OS-specific
  code (README); tested upstream on Linux/macOS/Windows/WebAssembly,
  x86/x86-64/ARM. Bundled `extern/` (glfw, gtest, jsoncpp) serves
  samples/tests/tools only and need not ship. Toolchain converts
  glTF/FBX/Collada/Obj/3ds/dxf to ozz runtime format; the FBX path
  needs Autodesk's FBX SDK (proprietary, not checked here) — keep
  `ozz_build_fbx` off and use glTF (`gltf2ozz`, tinygltf) offline.
- **Integration path:** build only the runtime via CMake with
  `ozz_build_tools/samples/howtos/tests` off (tools built separately,
  offline, for asset cooking), expose it to Rust/Godot through the
  `tork_bridge` batched C ABI (one crossing per animation batch, per
  the Step A bridge design) rather than per-joint calls. No Godot
  binding exists upstream; the bridge shim is ours to write. This
  complements, not replaces, Godot's AnimationTree for simple cases;
  ozz earns its place for crowd/ECS-driven skeletal playback.

## 3. Steam Audio — Apache-2.0, latest 4.8.1, IPP is optional

- **Latest version: 4.8.1** (`git ls-remote --tags` 2026-12-26;
  tag/commit `0da18255cca520771f363ee01f100572b39a308e`, dated
  2026-02-11; README in clone: "Steam Audio 4.8.1"). Pin tag
  `v4.8.1` + that commit. Platforms per README: Windows, Linux,
  macOS, Android (armv7/arm64/x86/x64), iOS.
- **Licence: Apache-2.0** for Valve's code, read in the clone at
  `LICENSE.md` (full Apache License 2.0 text). Full source of SDK +
  plugins was published under Apache-2.0 with 4.5.2 in February
  2024. Trademark is separate: `TRADEMARK_RIGHTS.md` grants no
  licence to the Valve/Steam marks beyond reasonable descriptive
  use; no implied endorsement/affiliation — factual attribution
  only, same rule as our other upstreams.
- **The IPP issue, precisely:** the *prebuilt* `phonon` library
  statically contains Intel IPP under the Intel Simplified Software
  License (October 2022, binary-only, no reverse engineering,
  redistribute unmodified with notices) — full text in
  `core/THIRDPARTY.md`, alongside FFTS, PFFFT, MySOFA (BSD),
  Embree (Apache-2.0), RadeonRays, TrueAudio Next, CIPIC HRTF and
  Google spherical-harmonics notices. Shipping the prebuilt binary
  therefore means shipping `LICENSE.md` + `THIRDPARTY.md` and the
  result is not 100% open source.
- **Build-from-source feasibility: yes, and IPP can be excluded.**
  Upstream `core/doc/build-instructions.rst` (in clone) states IPP
  is an *optional, closed-source* dependency: without it Steam
  Audio "will fall back to using built-in vector math
  implementations, and PFFFT for FFT implementations", with IPP
  only "recommended… to achieve the same performance as the
  binaries shipped with Steam Audio releases". Concretely:
  - `python build.py --minimal` builds SDK + unit tests with
    minimal dependencies and explicitly disables IPP (also Embree,
    Radeon Rays, TrueAudio Next, docs/samples/benchmarks).
  - Or CMake directly with `-DSTEAMAUDIO_ENABLE_IPP=OFF`
    (default ON on Windows/Linux/macOS, but auto-disabled if IPP
    is not found under `deps/ipp`; `core/CMakeLists.txt` lines
    106, 214–220). RadeonRays/TrueAudio Next are Windows-x64
    "extra" deps — leave off. Embree (Apache-2.0) is optional
    ray-tracing acceleration; can be enabled later on its own
    licence merits.
  - `python get_dependencies.py --platform <platform>` fetches and
    builds the remaining third-party deps from source at pinned
    commits (`core/build/dependencies.json`): required ones are
    FlatBuffers (tool), PFFFT, zlib, MySOFA; FFTS on Android.
    Requirements: CMake ≥ 3.17, Python ≥ 3.4, plus platform
    toolchains (VS on Windows, g++ on Linux, Xcode on macOS/iOS,
    Android SDK/NDK). Android toolchain files ship in
    `core/build/`.
  - So a fully open-source build is achievable: Apache-2.0 Steam
    Audio + permissive deps, no IPP, at some unmeasured FFT/vector
    performance cost on Intel PCs (Android/ARM never used IPP).
- **Recommendation:** integrate Steam Audio as an opt-in module
  built from the pinned source with IPP off (`--minimal` profile
  as the baseline, Embree evaluated separately), C API via
  `tork_bridge`; never ship Valve's prebuilt binary as a default.
  If prebuilt binaries are ever used for convenience, ship
  `LICENSE.md` + `THIRDPARTY.md` and mark the module non-open in
  the registry, per the Step A licence-caution rule.

## What could not be verified

- Nothing was built or run: Terrain3D was not loaded in our Godot
  4.8 build, ozz was not compiled, Steam Audio was not compiled
  (with or without IPP). Compatibility claims rest on upstream
  release notes, the `.gdextension` file, and build docs in the
  clones — a smoke test in the editor + Linux/Windows/Android
  exports is still required before claiming integration.
- Terrain3D release-zip contents/checksums were not downloaded;
  Asset Library listing metadata (which search results showed as
  inconsistent about minimum Godot version) was not checked
  first-hand. The godot-cpp submodule commit's corresponding Godot
  version was not identified.
- The performance cost of Steam Audio without IPP is upstream's
  qualitative warning only; no numbers were measured. Android and
  WebAssembly Steam Audio builds were not attempted (wasm support
  is described as experimental in secondary sources; the clone's
  dependency config contains wasm flags but no wasm build was
  verified).
- ozz's FBX SDK terms and the licences of every sample dataset
  (e.g. the Quaternius data added in 0.17.0 samples) were not
  checked; both are excluded by the integration path above, but
  re-check before using either.
- "Latest" means latest tag visible on 2026-12-26; unreleased
  `main`/`develop` work was not audited for any of the three.

## Sources (accessed 2026-12-26)

- Terrain3D releases (v1.1.0 notes, Godot 4.5–4.8+):
  https://github.com/TokisanGames/Terrain3D/releases
- Terrain3D clone at `v1.1.0-stable`
  (`629bbd65526bbdc3d1aa371840c7028055c30b02`): `LICENSE.txt`,
  `project/addons/terrain_3d/terrain.gdextension`, `README.md`,
  `doc/docs/installation.md`, `doc/docs/platforms.md`,
  `doc/docs/building_from_source.md` —
  https://github.com/TokisanGames/Terrain3D
- ozz-animation clone at `0.17.0`
  (`744eb9d99f606eda849acb0b1204f7a3dc20bca1`): `LICENSE.md`,
  `README.md`, `CHANGES.md`, `CMakeLists.txt` —
  https://github.com/guillaumeblanc/ozz-animation
- Steam Audio clone at `v4.8.1`
  (`0da18255cca520771f363ee01f100572b39a308e`): `LICENSE.md`,
  `TRADEMARK_RIGHTS.md`, `README.md`, `core/THIRDPARTY.md`,
  `core/doc/build-instructions.rst`, `core/CMakeLists.txt`,
  `core/build/dependencies.json` —
  https://github.com/ValveSoftware/steam-audio
- Secondary confirmation of versions/dates: Terrain3D 1.1
  (2026-10-30) https://indietooling.com/posts/terrain3d-1-1-godot ;
  ozz 0.17.0 (2026-08-01)
  https://bestgithubrepositories.com/guillaumeblanc/ozz-animation ;
  Steam Audio 4.8.1 (2026-02-11) and Apache-2.0 since 4.5.2
  (Feb 2024) https://vrarwiki.com/wiki/Steam_Audio ; Godot 4.8
  stable 2026-12-10 https://indietooling.com/posts/godot-4-8-stable
