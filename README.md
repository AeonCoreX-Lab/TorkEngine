<p align="center">
 <img src="branding/logo.png" alt="TorkEngine logo" width="320">
</p>

<h1 align="center">TorkEngine</h1>

<p align="center">
 AeonCoreX's modular game engine: a pinned Godot 4.8 foundation,
 extended with TorkEngine's own Rust modules.
</p>

<p align="center">
 <a href="https://aeoncorex-lab.github.io/torkengine-website/"><strong>Website</strong></a> ·
 <a href="https://aeoncorex-lab.github.io/tork-store/"><strong>Tork Store</strong></a> ·
 <a href="https://github.com/AeonCoreX-Lab/TorkForge"><strong>TorkForge</strong></a>
</p>

> **Status: under active construction.** The editor build,
> module test suite, and Linux/Windows/Android export pipeline have been
> verified in CI; the official Android editor app
> (branded TorkEngine, arm64 + x86_64) builds in CI, macOS arm64 (Apple Silicon) editor + export template
> build in CI on the `macos-15` arm64 runner, and a headless playable slice runs through real Jolt
> physics, and the GPU phone-test scene holds 60 FPS on a real Redmi
> 15C (mobile and balanced tiers, Mobile renderer; 31 FPS on the
> all-on stress tier with the FSR shader pass on). This is a
> pre-release engine (0.x), not a finished product: some optional native
> SDK links are still queued (see [Honest limits](#honest-limits)).
> No claim of parity with any established commercial engine is made.

## What TorkEngine is

TorkEngine is an independent AeonCoreX project built on the open-source
[Godot Engine](https://godotengine.org) 4.8 (`4.8-stable`, pinned by
commit in [`upstream.json`](upstream.json)). It follows a patch-layer
model: upstream Godot source is fetched at the pinned revision at build
time and is never vendored into this repository. TorkEngine's own
changes live in a small, reviewable layer on top:

- `patches/` — numbered patches to upstream (branding first, then
 customisation where a module cannot do the job)
- `branding/` — TorkEngine logo, splash, and app icon, overlaid at
 apply time
- `modules/` — TorkEngine's own engine modules, written in Rust
- `editor/` — the Tork editor plugin (module panel, ECS inspector,
 PCG, sequencer, Hub, terrain sculpt/paint and render-settings
 docks, Tork theme; desktop + Android)
- `scripts/` — fetch upstream, apply patches, build, smoke-test, export
- `examples/` — smoke projects, benchmarks, a playable slice, and
 three vertical-slice wiring harnesses (`examples/slices/`)
- `docs/` — architecture, roadmap, licence audit, and design studies

On an upstream update the pin moves and the patches re-apply, so
conflicts stay small. See
[`docs/upstream-sync.md`](docs/upstream-sync.md) and
[`docs/architecture.md`](docs/architecture.md).

### Design rules

- **One renderer.** All rendering goes through Godot's
 `RenderingDevice`. TorkEngine adds custom render passes and compute
 work on top of it; there is no second renderer.
- **Default physics is Jolt** (Godot's built-in). Other backends are
 optional, per-game choices behind feature flags in `tork_physics` —
 never defaults.
- **Everything TorkEngine adds is Rust.** New engine core and features
 are Rust modules (GDExtension where they bind to Godot); GDScript is
 used only in throwaway test/bench harness scenes.
- **Fully modular.** Every core system and feature is its own module
 with a narrow interface. No monolith, no giant single files.
- **Licence discipline.** Every third-party component's licence is
 verified from source before integration and recorded in
 [`docs/licence-audit.md`](docs/licence-audit.md). Upstream copyright
 and licence notices are never removed.
- **Honest status.** A module counts as integrated only when its
 registry entry says so, with tests behind it. CPU references are
 labelled as CPU references; a GPU run is never claimed without a
 real device.

## Features

- **Rust ECS simulation core** (`modules/tork_ecs/`) — archetype/chunk
 storage, typed queries with parallel iteration, schedules, resources,
 events, change detection, deferred commands, and plugins, plus a
 Godot binding crate. Measured bench: 100k entities at 0.30 ms/step
 serial (see `examples/bench/`).
- **FFI batch bridge** (`modules/tork_bridge/`) — one batched crossing
 per system instead of per-entity FFI calls, with generational handles
 and a C ABI + header. Rust ECS ↔ Godot C++ data crosses only here.
- **Physics** (`modules/tork_physics/`) — Jolt by default through
 Godot; optional Rapier (implemented), an own-code Avian-style XPBD
 backend, and build-verified upstream Bullet, ReactPhysics3D, Newton
 Dynamics, and Avian integrations behind feature flags. NVIDIA PhysX
 is conditional and optional only (source-built SDK required; see
 limits below).
- **GPU layer** (`modules/tork_gpu/`, `gpu/`) — a frame graph (passes,
 barriers, resource lifetimes, dispatch sizing, PSO pre-warm plan)
 over `RenderingDevice`, plus a `CompositorEffect` harness with
 11 compute passes (Hi-Z, foliage-bend, particles, FFT ocean, RVT
 deformation, screen-space GI, post effects, FSR reactive mask +
 sharpening) wired to real `RenderingDevice` dispatch and SPIR-V
 compile-verified in CI. FSR 3.1 is the default upscale path; XeSS
 is opt-in only. See [`docs/gpu-wiring.md`](docs/gpu-wiring.md).
- **World and simulation systems** — world streaming and LOD rings,
 data-driven content blocks, an asset dependency graph, crowd
 navigation (own ORCA implementation), dynamic navmesh tiles,
 perception/EQS, living-ecosystem and ecology simulation, and a set
 of genre modules (vehicle/tire, traversal, combat timing, city
 traffic, base automation, competitive netcode, and more).
- **Networking and session** (`modules/tork_net/`,
 `modules/tork_session/`) — reliable/unreliable UDP channels with
 fragmentation, ack/retransmit, and congestion control, plus a
 Noise IK encrypted transport (X25519 + ChaCha20-Poly1305, replay
 window) and an end-to-end-encrypted relay, plus an opt-in
 post-quantum hybrid handshake (X25519 + ML-KEM-768, HKDF-SHA-384,
 `pqc` feature, default off — see [`docs/pqc.md`](docs/pqc.md));
 versioned
 CRC-checked saves, dirty-flag delta replication, interest filtering,
 rollback netcode, and replay/observer support.
- **Data and assets** — FlatBuffers serialisation (verified on load),
 unified zstd + LZ4 compression with a save-pack container, native
 OBJ/glTF import with Assimp behind a feature flag, Basis/KTX2
 texture handling, and an asset pipeline script that validates and
 manifests assets with hashes and attribution enforcement
 ([`docs/asset-pipeline.md`](docs/asset-pipeline.md)).
- **Editor tooling** — module on/off panel with two-tier ticks, ECS
 inspector, PCG graph dock, sequencer timeline dock, in-editor
 modeling core (primitives, extrusion, lathe, SDF booleans), scene
 diff/asset locks, and a debug overlay with gizmos and perf graphs.
 The **Tork theme** (dark navy, orange accent) is the editor's
 default colour preset on desktop and Android, and the plugin is
 embedded in the editor binary: opening a project installs and
 enables the docks automatically, once, with no manual addon copy.
 The editor layout itself stays Godot's, so Godot plugins keep
 working.
- **Playable slice** (`examples/playable_slice/`) — a small end-to-end
 project seed with a deterministic headless self-test
 (`PLAYABLE_SLICE_OK collected=5/5`) running through real Jolt
 physics.
- **Vertical slices** (`examples/slices/`) — three deterministic
 headless wiring harnesses: drive-and-destroy (vehicle, deformable
 tracks, fracture), living crowd (ORCA agents, dynamic navmesh
 replanning, 10,000-agent stress measured), and tactical netcode
 (128-tick clock, lag-compensation rewind, anti-wallhack culling).
 Logic-wiring proofs, labelled as such — not playable scenes.
- **Multiplatform export** — Linux, Windows, macOS arm64, Android
 (arm64), and Googlebook OS presets with GDExtension support,
 verified as produced artifacts in CI. Native first; web is for
 light demos only. Googlebook development paths (native Android
 editor app and the Linux editor in the pKVM Linux environment) are
 documented in [`docs/googlebook.md`](docs/googlebook.md); the official
  Android editor is documented in [`docs/android-editor.md`](docs/android-editor.md).
- **Platform support** — editor builds are CI-proven green for Linux
 x64, Linux arm64, Windows x86_64, Windows arm64, macOS arm64 (Apple
 Silicon) and Android (official editor app, arm64 + x86_64), each with
 branding verification and a headless smoke run. Game exports target
 Linux, Windows,
 macOS arm64, Android arm64 and Googlebook OS. Every release ships
 all platform editors (Linux x64/arm64, Windows x64/arm64, macOS
 arm64, Android) plus heavy-backend prebuilt packs for Linux
 x86_64 and arm64; Windows/macOS/Android backends build from
 source for now.
- **Tork Store** ([website](https://aeoncorex-lab.github.io/tork-store/),
 [index repo](https://github.com/AeonCoreX-Lab/tork-store)) — the
 decentralised plugin/asset store: no store server, one TOML entry per
 package in a public index, publish by pull request with automated
 validation and maintainer manual approval (no auto-merge), mandatory
 Ed25519 signature with an additive post-quantum ML-DSA-65 hybrid
 leg, verified publisher identity, a crates.io-style sparse index
 for single-package metadata fetches, Orama search, and editor
 browsing next to the Godot Asset Library. Mirrors can be hosted
 by anyone. See [`docs/asset-store.md`](docs/asset-store.md).
- **TorkForge** ([repo](https://github.com/AeonCoreX-Lab/TorkForge),
 GPL-3.0) — a separate Android build-environment app that helps build
 and export TorkEngine games from an Android device, with rootless
 User Mode Linux, QEMU VM and chroot engines over a Debian guest.
 CI-built; first on-device boot test of the fork is still pending, and
 heavy builds remain best done in CI.

## Module registry

Every add-on is recorded in the registry at
[`modules/tork_modules/src/lib.rs`](modules/tork_modules/src/lib.rs)
with its purpose, verified licence, integration status, toggle tier,
and default state. The registry holds **93 modules:
89 integrated** (real implementation in this repo, tests passing),
**3 Godot addons** (LimboAI, Yarn Spinner, Terrain3D — pinned
GDExtension/addon installs, smoke-verified headless), and **1 queued**
(Intel XeSS).

| Category | Modules | Integrated | Representative entries |
| --- | ---: | ---: | --- |
| Core runtime & data | 14 | 14 | FFI batch bridge, enkiTS-style task scheduler, LZ4, zstd, FlatBuffers, Assimp import, meshoptimizer, mimalloc (opt-in), encrypted VFS, session/save/replication, Tracy profiler, debug overlay, sandboxed modding VM |
| Rendering & GPU | 17 | 16 | BufferedVRAM ECS-GPU mirror, GPU frame graph, Hi-Z occlusion, contact shadows/CAS/SSGI, Brixelizer-style SDF GI, radiance cascades, FSR 3.1, XeSS (queued), Basis/KTX2, PSO cache, async texture streaming, material parameters, RVT deformation, NPR shading, VAT/impostor crowd, GPU particles |
| World, terrain & procedural | 11 | 10 | WaveFunctionCollapse, FastNoiseLite, PCG graph, FFT ocean (CPU + compute), Terrain3D (addon), terrain sculpt/paint with undo, procedural city/traffic, mega-city streaming, foliage/fire, flight-sim profile |
| Physics, fluids & destruction | 12 | 12 | Own PBF/XPBD solvers, SPH fluid, Blast-style fracture, Flow-style grid fluid (CPU reference), vehicle & tire, structural integrity, active ragdoll, cloth/hair spring-bones, crash deformation, tactical destruction, MuJoCo articulated contact dynamics (optional backend, Apache-2.0) |
| Character, animation & traversal | 9 | 9 | ozz-animation pipeline, learned motion matching, IK retargeting, quadruped locomotion, camera rig, parkour/grapple, qinggong, martial combat timing, kinesthetic combat |
| AI, crowd & living world | 10 | 9 | LimboAI (addon), ORCA crowd, Detour-style tile navmesh, perception/EQS, living ecosystem, persistent world/encounters, social memory/bounty, witness/wanted AI, living ecology, base automation/creatures |
| Networking & competitive | 4 | 4 | UDP transport (own implementation), rollback netcode, 128-tick competitive netcode, replay/observer/voice framing |
| Audio, narrative & music | 7 | 6 | Steam Audio spatial fallback + FFI feature, own synth (libpd/SoLoud concepts), FluidSynth SoundFont (LGPL, dynamic opt-in, never default), interactive music, Ink runtime, Yarn Spinner (addon) |
| Editor & production tools | 6 | 6 | Tork editor plugin, in-editor modeling, cinematic sequencer, unified input/haptics, localization/accessibility, scene diff/asset locks |
| Scripting | 3 | 3 | daslang (default enabled, GDScript alongside), Quirrel and Lua hosts (optional) |
| **Total** | **93** | **89** | Full list with per-module licence and status: `modules/tork_modules/src/lib.rs` |

"Integrated" means the module's own implementation and tests live in
this repo. Where a module is currently a CPU reference or logic layer
with GPU/editor wiring still queued, its registry entry and README say
so explicitly — see [Honest limits](#honest-limits).

### Module on/off: two tiers

Every registry module carries a toggle tier and a default state
(full rule: [`docs/module-toggles.md`](docs/module-toggles.md)):

1. **Compile-time tier** (21 modules) — heavy native/GPU backends and
 GDExtension addons (Steam Audio, ozz-animation, Basis, FSR, XeSS,
 Terrain3D, the optional scripting hosts, …). Controlled by a build
 feature flag; off means **not built** — no binary weight, no
 licence surface, no runtime cost. Changing one needs a rebuild.
 Compile-time modules default **off**, except daslang Scripting,
 which defaults on (GDScript stays on alongside it).
2. **Runtime tier** (71 modules) — ordinary Rust/logic modules already
 in the binary. Controlled by an editor tick with **no rebuild**;
 tick state is saved per project in `tork_modules.cfg`. Integrated
 runtime modules default **on** (the own-PBF entry is the one
 deliberate exception, defaulting off).

Export ships **only enabled modules**: the export manifest lists
exactly what enters the shipped game, disabled backends are not even
compiled, and the runtime config carries the ticks so disabled runtime
modules stay off.

## Scripting

| Language | Status |
| --- | --- |
| GDScript | Available from the Godot foundation. In this repo it is used only in test/bench harness scenes; engine code is Rust. |
| C# | Available through Godot's.NET build (the shipping path for Yarn Spinner dialogue). Not used for TorkEngine's own modules. |
| Lua 5.4 | Optional (`modules/tork_lua/`, feature `lua`, default off): real sandboxed Lua via `mlua` — no `os`/`io`/`package`/`debug`, instruction and memory limits, host whitelist. |
| daslang | **Default enabled** (`modules/tork_daslang/`, GDScript stays on alongside): manifest, bindings, hot reload, sandbox limits + native SDK (daScript v0.6.5, BSD-3-Clause) source-built and linked behind `daslang-ffi`, interpreter compile/call CI-proven (`native-daslang` workflow); AOT/JIT not linked (explicit error). |
| Quirrel | Optional (`modules/tork_quirrel/`): dynamic values, classes/generators, GC/stack budgets, hot reload + native VM (pinned commit, MIT) source-built and linked behind `quirrel-ffi`, compile/call/generator CI-proven (`native-quirrel` workflow); never default scripting. |
| Sandboxed modding VM | Own deterministic bytecode VM (`modules/tork_modding/`) for game mods: fuel/memory/call limits, host whitelist, manifest permissions, no filesystem/network opcodes. |

## Building

Prerequisites: Git, Python 3, SCons, a C/C++ toolchain (gcc/g++ or
clang) with the platform libraries Godot needs (see Godot's build
docs), and a Rust toolchain for the modules.

```sh
scripts/fetch-upstream.sh # pinned Godot 4.8 source -> upstream/ (exact commit checked)
scripts/apply-patches.sh # patches/ + branding overlay
scripts/build-linux.sh # scons editor build (headless-capable)
scripts/smoke-headless.sh # --headless --version + smoke project
scripts/build-ecs.sh # Rust ECS GDExtension
```

### Exporting

```sh
scripts/build-ecs.sh # Rust ECS library for this OS
scripts/install-ecs.sh examples/smoke
scripts/export.sh Linux # or "Windows Desktop" / Android
```

`scripts/export.sh` downloads the official Godot 4.8 export templates
once, imports the project, and runs `--export-release`. Android
additionally needs the Android SDK and a keystore configured in editor
settings (CI generates a debug keystore automatically; a real release
needs your own). Details: [`docs/export.md`](docs/export.md).

### CI workflows

| Workflow | Trigger | What it verifies |
| --- | --- | --- |
| `.github/workflows/build-linux.yml` | manual dispatch | Full TorkEngine editor build from pinned upstream + patches, headless smoke |
| `.github/workflows/module-tests.yml` | push + manual | Headless Rust module test suite |
| `.github/workflows/export.yml` | manual dispatch | Linux + Windows artifacts and Android APK export |
| `.github/workflows/steam-audio.yml` | push + manual | Steam Audio v4.8.1 native build from source, IPP off, symbol/linkage checks |
| `.github/workflows/gpu-shaders.yml` | push + manual | SPIR-V compile, wiring assertions, lavapipe dispatch + GI readback for the GPU compute passes |
| `.github/workflows/playable-android.yml` | manual dispatch | Playable slice Android APK (branding assertions included) |
| `.github/workflows/build-android-editor.yml` | manual dispatch | Official branded Android editor APK (arm64 + x86_64, branding assertions included) |
| `.github/workflows/native-*.yml` | manual dispatch | Pinned native SDK/VM source builds + link/run proofs (daslang, Quirrel, PhysX, Basis, Manifold, libpd/SoLoud, FSR) |
| `.github/workflows/release.yml` | tag push | Release audit + GitHub Release from the changelog section |

## Honest limits

What is **not** done or not yet verified, stated plainly (detail:
[`docs/production-readiness.md`](docs/production-readiness.md) and
[`docs/roadmap.md`](docs/roadmap.md)):

- **GPU passes are real-device verified.** The GPU phone-test scene
 (`examples/gpu_phone_test`) runs the compute passes (Hi-Z, foliage,
 particles, FFT ocean, deformation, GI, post effects and the FSR
 shader upscale pass) through Godot's Mobile renderer on a Redmi
 15C, holding **60 FPS on both the mobile and balanced scalability
 tiers** in device playtesting, with collision and orb collection
 working; the all-on stress tier, where the FSR shader pass is
 on, runs at **31 FPS** on the same phone. The mobile and
 balanced tiers keep that pass off and use post-effect sharpening
 instead, so their 60 FPS is not an FSR result. The newer
 mesh-voxelised cascade GI and SSGI ray-march passes are
 SPIR-V-compiled and lavapipe-dispatched with GI readback in CI,
 but are not yet covered by that phone result. That is a
 test-scene result on one budget phone, not a
 guarantee for every game or device. The FSR 3.1 SDK temporal
 dispatch is proven end to end in-engine on Mesa lavapipe (CPU
 Vulkan) in CI — context, pipelines, two frames, readback — but
 the SDK dispatch path itself has not yet been run on a real GPU;
 the phone result above exercises the shader upscale pass only
 on the all-on tier.
- **Native SDK/VM links are CI-proven.**
 daslang, Quirrel, PhysX (source-built), Basis codec, Manifold,
 libpd and SoLoud are source-built from pinned, licence-verified
 upstreams and link/run-tested in their `native-*` workflows
 (ubuntu-24.04). FSR 3.1's SDK component and Vulkan backend are
 source-built and linked, shader blobs generated by TorkEngine's
 own glslang/SPIR-V-reflection generator (no FidelityFX_SC),
 CPU entry points and lavapipe dispatch proven; in-engine dispatch records into the frame graph through a
 patch-layer driver callback (proven on lavapipe).
 daslang AOT/JIT are not linked (explicit error).
- **Steam Audio native build** (source build, IPP off) is verified in
 CI with symbol and IPP-linkage checks. The pure-Rust spatial
 fallback also works today.
- **PhysX is optional only.** The SDK is built from pinned source
 (`ovphysx-0.8.1`, Apache-2.0 `physx/`) in the `native-physx`
 workflow and the upstream contract tests pass there; it requires
 a source-built SDK via `TORK_PHYSX_DIR`, NVIDIA prebuilt binaries
 are never shipped, and default physics stays Jolt.
- **FleX and XeSS are never defaults.** NVIDIA FleX is proprietary —
 TorkEngine ships its own PBF solver instead and does not use the
 FleX binary. Intel XeSS is binary-only under the Intel Simplified
 Software License, is descriptor-only/queued, and has no
 Linux/Android Vulkan library; FSR is the default upscale path.
- **Many genre/world modules are CPU logic layers** with GPU, editor,
 or net wiring still queued, as noted per module. Three
 vertical-slice harnesses (`examples/slices/`) now wire
 vehicle/fracture/deform, crowd/navmesh and 128-tick netcode
 together deterministically, but they are headless logic proofs,
 not playable Godot scenes or a shipped game loop.
- **Exports are verified as CI artifacts, and the playable slice APK
 has been installed and playtested on a real Android phone.** The
 branded editor binary is re-run verified in CI and the editor docks
 are screenshot-checked; a full human editor session and macOS x86_64
 branded builds are still unverified; Windows x86_64 editor +
 template build in CI on `windows-2022`. macOS arm64 builds are
 unsigned/not notarized yet (Gatekeeper right-click Open may be
 needed) and heavy-backend prebuilt packs ship for Linux x86_64 and arm64.
  Googlebook OS support is documented and CI-built (Linux x64/arm64
  editor for its Linux environment, Android export for native apps)
  but not yet verified on Googlebook hardware. The Android editor APK
  is CI-built and debug-signed; a full human phone editing session is
  still to be verified (see `docs/android-editor.md`).
- **The encrypted VFS crypto is unaudited** (ChaCha20+HMAC from RFC
 test vectors). Key generation, XOR-split obfuscated shares and
 build-time embedding exist, and an ML-KEM-768 key-wrap suite is
 available behind the `pqc` feature, but splitting is obfuscation,
 not secrecy. Do not treat it as production-grade security yet.
- **Post-quantum support is hybrid and opt-in.** The ML-KEM/ML-DSA
 crates are pre-1.0 and unaudited; classical paths stay the
 default, the netcode hybrid needs Noise identity binding at the
 call site, and official Tork Store entries have not yet been
 re-signed with the ML-DSA leg. See [`docs/pqc.md`](docs/pqc.md).
- Crash reporting has consent, redaction, an on-disk queue, and a
 `TORKDMP1` minidump container (TorkEngine's own format, not
 Microsoft MDMP) capturing panics; native crashes are not captured
 yet.

## Licence and attribution

TorkEngine's own work (patches, branding, scripts, docs, modules) is
**MIT licensed, © 2026 AeonCoreX** — see [`LICENSE`](LICENSE).

The Godot Engine foundation is also **MIT licensed** — © 2014-present
Godot Engine contributors, © 2007-2014 Juan Linietsky and Ariel
Manzur. The full upstream licence text ships in the Godot source as
`LICENSE.txt` and must be preserved in any distribution; third-party
components bundled with Godot keep their own licences (upstream
`COPYRIGHT.txt`).

TorkEngine is not affiliated with, endorsed by, or sponsored by the
Godot Engine project, the Godot Foundation, or W4 Games. "Godot" and
the Godot logo are trademarks of their respective owners and are not
used as TorkEngine branding — see [`NOTICE.md`](NOTICE.md).

Third-party components were licence-verified from source before
integration; the full audit is in
[`docs/licence-audit.md`](docs/licence-audit.md). Summary:

| Component | Licence | How TorkEngine uses it |
| --- | --- | --- |
| Godot Engine 4.8 | MIT | Foundation (pinned upstream + patch layer); notices preserved |
| Bevy | MIT OR Apache-2.0 | Design study only (ECS/schedules); own Rust implementation, no code copied |
| Dagor Engine | BSD-3-Clause | Study only (streaming/LOD ideas); no code taken |
| O3DE | Apache-2.0 or MIT | Study only; no code taken (per-file checks required before any reuse) |
| EdenSpark | Proprietary Terms of Use | Nothing taken — no code, no assets |
| Jolt (default physics) | MIT | Godot built-in |
| Rapier / Avian | Apache-2.0 / MIT OR Apache-2.0 | Optional physics backends, pinned |
| Bullet / ReactPhysics3D / Newton Dynamics | zlib | Optional physics backends, pinned tags, excluded trees never compiled |
| NVIDIA PhysX | Apache-2.0 (`physx/` source at pinned tag); prebuilt binaries under NVIDIA Omniverse terms | Optional only, source build required, binaries never shipped, CI build/link/run-verified |
| meshoptimizer, LimboAI, Terrain3D, Ink, ozz-animation, FastNoiseLite, WaveFunctionCollapse | MIT | Integrated or pinned addons (WFC sample tilesets excluded) |
| Steam Audio | Apache-2.0 | Optional; prebuilt library contains proprietary Intel IPP, so build from source with IPP off, never default |
| Basis Universal, FlatBuffers | Apache-2.0 | Integrated (ship NOTICE for Basis) |
| Assimp, Tracy Profiler, Pure Data (libpd), daslang | BSD-3-Clause | Integrated/optional with attribution; daslang default enabled, native SDK CI-linked |
| LZ4 | BSD-2-Clause (library) | Integrated via the `lz4_flex` crate |
| zstd | BSD-3-Clause (C library) | Integrated |
| SoLoud | zlib/libpng | Own synth shipped (default) + SoLoud FFI opt-in, CI-linked |
| enkiTS | zlib | Own implementation shipped; concepts only |
| FidelityFX FSR 3.1 | MIT | Default upscale path; SDK component + Vulkan backend CI-linked, dispatch proven on lavapipe (CPU Vulkan), in-engine dispatch proven on lavapipe; SDK dispatch on a real GPU still queued |
| Quirrel, Lua + mlua, mimalloc | MIT | Optional scripting/allocator, attribution required where applicable |
| Yarn Spinner | C# MIT; GDScript addon under YSPL (alpha, fetch-on-demand, not vendored) | Addon smoke-verified; shipping path is upstream C# |
| Intel XeSS | Intel Simplified Software License (not open source) | Queued/descriptor-only, opt-in, never default, ship Intel notices |
| NVIDIA FleX / Flow | Proprietary | Not used; own PBF/grid-fluid implementations instead, never default |
| Horde3D | EPL-1.0 (editor GPLv3, excluded) | Study list only |
| OpenAL Soft | LGPL-2.0-or-later | Optional backend candidate, dynamic linking only |

This summary is an engineering record, not legal advice; re-verify
licences from source before relying on it for a release.

## Documentation

- [`docs/architecture.md`](docs/architecture.md) — patch-layer model and design rules
- [`docs/roadmap.md`](docs/roadmap.md) — phases, module expansion history, and what is queued
- [`docs/production-readiness.md`](docs/production-readiness.md) — usable now vs. needs a real device
- [`docs/module-toggles.md`](docs/module-toggles.md) — the two-tier module on/off rule
- [`docs/export.md`](docs/export.md) — export presets, local export, CI
- [`docs/asset-pipeline.md`](docs/asset-pipeline.md) — asset validation and manifesting
- [`docs/gpu-wiring.md`](docs/gpu-wiring.md) — RenderingDevice compute passes and their proof level
- [`docs/releasing.md`](docs/releasing.md) — version policy and pre-tag checklist
- [`docs/android-editor.md`](docs/android-editor.md) — official Android editor app: branding, build, limits
- [`docs/prebuilt.md`](docs/prebuilt.md) — prebuilt editor and heavy-backend pack: download, unpack, enable
- [`docs/module-hub.md`](docs/module-hub.md) — Tork Module Hub: manifests, resolver, `tork.lock`, offline cache, download-on-demand
- [`docs/asset-store.md`](docs/asset-store.md) — Tork Store: decentralised plugin/asset index, PR publishing, mandatory signing with ML-DSA-65 hybrid leg, sparse index, editor browse next to the Godot Asset Library ([website](https://aeoncorex-lab.github.io/tork-store/))
- [`docs/pqc.md`](docs/pqc.md) — post-quantum hybrid: ML-KEM-768 netcode/VFS, ML-DSA-65 store leg, crypto-suite registry, honest limits
- [`CHANGELOG.md`](CHANGELOG.md) — unreleased changes (Keep a Changelog)
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — how to contribute; [`SECURITY.md`](SECURITY.md) — private vulnerability reporting
- [`docs/licence-audit.md`](docs/licence-audit.md) — third-party licence audit
- [`docs/upstream-sync.md`](docs/upstream-sync.md) — moving the upstream pin
- [`docs/step-b-verification.md`](docs/step-b-verification.md) — Terrain3D/ozz/Steam Audio verification notes
- Study notes (ideas only, no code copied):
 [`docs/study-notes.md`](docs/study-notes.md),
 [`docs/o3de-study.md`](docs/o3de-study.md),
 [`docs/sbox-study.md`](docs/sbox-study.md),
 [`docs/borealis-study.md`](docs/borealis-study.md)

## Repository layout

```
branding/ logo, splash, app icon
docs/ architecture, roadmap, licence audit, studies
editor/ Tork editor plugin
examples/ smoke, bench, playable slice, vertical slices, addon smokes
gpu/ RenderingDevice compositor harness + compute shaders
modules/ TorkEngine's own Rust modules (tork_*)
patches/ numbered patches over pinned Godot upstream
scripts/ fetch / apply / build / smoke / export / asset pipeline
upstream.json pinned Godot tag + commit
```

## Built by

TorkEngine is built by **AeonCoreX** — core developer [cybernahid-dev](https://github.com/cybernahid-dev) (Nahid Hasan, Bangladesh).
