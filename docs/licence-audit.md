# Licence audit (verified)

What TorkEngine may take from neighbouring engines, and on what terms.
Sources checked online; re-verify before relying on this
later. This is an engineering summary, not legal advice.

## Godot Engine — MIT

Our foundation. Code may be used, modified and redistributed
commercially with the copyright/licence notice retained. We keep the
notices, use our own branding, and state non-affiliation (`NOTICE.md`).

## Bevy — MIT OR Apache-2.0 (dual, at our option)

Bevy's code is dual-licensed MIT/Apache-2.0; some files carry extra
notices from external origins (mostly BSD-like). We may reuse Bevy code
with attribution. So far we have taken design only (ECS, data-oriented
columns, systems/schedules, plugins, resources, events, change
detection, deferred commands) and implemented it ourselves in Rust
(`modules/tork_ecs/`). If Bevy code is ever copied, its MIT notice
goes into that module and this file gets an entry.

## Dagor Engine — BSD-3-Clause

Gaijin open-sourced Dagor in 2023 under BSD-3-Clause. Code may be
reused/modified/redistributed, including commercially, provided the
copyright notice and conditions are retained, and neither Gaijin's nor
contributors' names are used to endorse derived products. Caveats:
some first-party and third-party components inside Dagor carry their
own licences that can differ significantly, and console-platform code
is not in the open release. So: Dagor ideas (world streaming, LOD,
data-driven content, asset pipeline) are free to learn from; Dagor code
may be ported file-by-file only after checking that file's own licence
header, with the BSD notice preserved. No Dagor code has been taken
yet.

## EdenSpark — proprietary Terms of Use (not a code licence)

EdenSpark is Gaijin's platform/service built on Dagor + Daslang. Its
Terms of Use govern access to the service; they do not grant rights to
reuse EdenSpark's own code, tools or AI technology in our engine.
EdenSpark source had not been released under a FOSS licence at audit
time. We take nothing from EdenSpark — no code, no assets, no terms
acceptance needed for TorkEngine.

## Rules that follow

- Ideas/architecture from anywhere: fine, implement in our own style.
- MIT/Apache/BSD code: only with notice preserved and an entry here.
- Proprietary/EULA material (EdenSpark, console SDKs): never copied.
- Trademarks (Godot, Dagor, EdenSpark, Bevy names/logos): factual
 attribution only, never TorkEngine branding or endorsement claims.


## Source study record

- **Bevy cloned** (shallow, `~/workspace/study/bevy`, outside this
 repo): LICENSE-MIT read in the clone — MIT OR Apache-2.0 confirmed.
 ECS design studied (table vs sparse-set storage, tick-based change
 detection, query archetype caching, schedule executors). Ideas
 implemented in our own Rust; no Bevy code copied.
- **Dagor cloned** (shallow, `~/workspace/study/dagor`, outside this
 repo): LICENSE read in the clone — **BSD 3-Clause, Copyright (c)
 2023 Gaijin Entertainment**, confirmed. Conditions: retain copyright
 notice in source redistribution, reproduce notice in binary
 redistribution docs, no endorsement use of names. First/third-party
 components under `prog/1stPartyLibs` / `prog/3rdPartyLibs` carry
 their own licences and must be checked per file before any use.
 Study only so far; no Dagor code taken. If code is ever ported, the
 BSD notice goes into NOTICE and this audit in the same commit.
- **EdenSpark**: proprietary service terms, no code reuse. Nothing taken.
- **O3DE cloned** (shallow, `~/workspace/study/o3de`, outside this
 repo): `LICENSE.txt` read in the clone — **Apache License 2.0 or
 MIT at the user's option**, contributions under both. Third-party
 components carry separate licences, including copyleft (Qt,
 LGPLv3); per-file checks required before any reuse. Study only;
 no O3DE code taken. Feature notes: `docs/o3de-study.md`.

## Physics backends
- Default physics: **Jolt** (MIT, Godot built-in). Others chosen per
 game type when needed; every backend below is opt-in, never a
 default. Full pins/sources/build status:
 `modules/tork_physics/docs/upstream-backends.md`. Licences were
 read in each official repo at the exact pinned tag.
- Rapier: Apache-2.0 (verified, dimforge/rapier). Implemented in
 `modules/tork_physics` as a dependency, attribution here + README.
- Avian: MIT OR Apache-2.0 (verified, avianphysics/avian tag v0.8.0,
 LICENSE-MIT/LICENSE-APACHE). Integrated as `avian-upstream`
 (avian3d =0.8.0 exact pin, Bevy 0.20); own-code Avian-style
 backend remains for games that do not want a second ECS.
 Build-verified.
- Bullet: zlib, Extras and examples/ThirdPartyLibs excluded
 (verified, bulletphysics/bullet3 tag 3.25 LICENSE.txt).
 Integrated as `bullet-upstream` (C++ FFI bridge, core
 BulletCollision/BulletDynamics/LinearMath only; excluded trees
 never compiled). Build-verified.
- ReactPhysics3D: zlib (verified, DanielChappuis/reactphysics3d
 tag v0.10.2 LICENSE). Integrated as `reactphysics3d-upstream`
 (C++ FFI). Build-verified.
- Newton Dynamics: zlib (verified, MADEAPPS/newton-dynamics tag
 v4.02 LICENSE). Integrated as `newton-upstream` (C++ FFI over
 ndWorld; applications/thirdParty/profiler/AVX2-CUDA-OpenCL
 extensions excluded). Build-verified.
- NVIDIA PhysX: **conditional**. At tag ovphysx-0.8.1 (SDK 5.13.0)
 the `physx/` source is Apache-2.0 (physx/LICENSE.md, exceptions
 in physx/THIRD_PARTY_NOTICES.md; licence changed from BSD-3 at
 SDK 5.11, so pin and licence are a pair). Prebuilt binaries/SDK
 distributions are under NVIDIA Omniverse terms, not Apache-2.0:
 source build only, never ship NVIDIA binaries, optional only,
 never a default. Integrated as `physx-upstream` (C++ FFI,
 requires a user-built-from-source SDK via TORK_PHYSX_DIR);
 bridge compiled against pinned headers + Rust FFI type-checked, SDK not
 build-verified in this environment.
- MuJoCo: Apache-2.0 (verified, google-deepmind/mujoco tag 4.2.0
 LICENSE, Copyright 2021 DeepMind Technologies Limited; doc/ is
 CC BY 4.0, unused; Menagerie models per-model licences, excluded).
 Integrated as `mujoco-upstream` (C FFI bridge, requires a
 source-built install tree via TORK_MUJOCO_DIR; ship the Apache
 notice + libmujoco with games that enable it). Optional only,
 never default. Build-verified in native-mujoco CI.

## Add-on modules (see modules/tork_modules)
- meshoptimizer MIT (verified) — integrated via Rust meshopt crate.
- Steam Audio Apache-2.0 (verified); prebuilt contains Intel IPP
 proprietary — build from source or ship LICENSE/THIRDPARTY.
- LimboAI MIT, Terrain3D MIT (verified) — Godot GDExtension addons.
- Tracy Profiler BSD-3-Clause (verified) — dev builds only.
- ozz-animation, RVO2, GameNetworkingSockets: verify licence from
 source before use. NVIDIA Blast/Flow: BSD-3 historically in the
 PhysX repo; pin version and verify.

- WaveFunctionCollapse MIT (verified; sample tilesets excluded) —
 own solver in tork_procgen. FastNoiseLite MIT (verified) — own
 fractal noise in tork_procgen.
- Learned Motion Matching: reference code MIT (orangeduck,
 verified); LAFAN1 dataset CC BY-NC-ND — never for commercial
 games. Queued; needs own mocap data.
- Basis Universal Apache-2.0 (verified, Binomial LLC; ship NOTICE).
 Queued. LZ4 BSD-2-Clause lib (verified) — integrated via
 lz4_flex, roundtrip tested.

- FFT Ocean: Tessendorf algorithm, own implementation in
 tork_ocean. enkiTS zlib (verified). Brixelizer MIT (verified,
 AMD FidelityFX SDK). Radiance Cascades: algorithm/paper, own
 implementation planned; verify reference code licences first.

- FidelityFX FSR 3.1 MIT (verified; SDK 1.1.x has Vulkan backend).
 Intel XeSS: Intel Simplified Software License (verified) — binary
 redistributable unmodified, NOT open source; ship Intel notices.
 Both queued as Godot Vulkan RenderingDevice compositor passes.

- SPlisHSPlasH MIT (verified; extern deps separate). NVIDIA FleX:
 proprietary EULA to verify — own PBF implementation preferred.
 Custom FFT ocean compute shader: own code, GPU port of tork_ocean.

- XPBD solver: own implementation from Macklin et al. papers
 (2016/2019) in modules/tork_xpbd. No third-party code.
- Runtime Virtual Texturing / deformation: own implementation
 in modules/tork_deform (CPU reference + own GLSL compute
 stamp; GPU verification queued).
- Ink (Inkle): MIT (verified, inkle/ink). Queued:
 inklecate JSON + Rust runtime.
- Yarn Spinner: MIT (verified,
 YarnSpinnerTool/YarnSpinner; YarnSpinner-Rust Apache-2.0;
 YarnSpinner-Godot MIT). Godot addon path, pin before use.
- Pure Data (libpd): BSD-3-Clause (verified,
 libpd/libpd + pure-data). Queued C FFI; ship BSD notice.
- SoLoud: zlib/libpng (verified,
 jarikomppa/soloud LICENSE; bundled third-party libs vary,
 all liberal, no binary attribution required). Queued C FFI.
- Horde3D: EPL-1.0 (verified, horde3d/Horde3D);
 scene editor GPLv3 — excluded. Study list only.
- OpenAL Soft: LGPL-2.0-or-later (verified,
 kcat/openal-soft; HRTF dataset Apache-2.0). Optional
 backend, dynamic link only.

## RustCrypto ml-kem / ml-dsa — Apache-2.0 OR MIT

- ml-kem 0.3.x used only behind opt-in `pqc` features in
  tork_net/tork_vfs; ml-dsa 0.1.x not yet a dependency (sizes
  verified for planning). Both pre-1.0, never independently
  audited; notices retained via crate licence files.

## Faust (build-time DSP compiler) — LGPL-2.1-or-later, output not covered

Verified for the atmosphere/flora/audio/upscale work (`docs/atmosphere-flora-audio-upscale.md`): the Faust compiler
is LGPL-2.1-or-later, but the Faust FAQ states the compiler
licence does not apply to generated code; the generated
code's licence follows the input files. TorkEngine's inputs
are own MIT `.dsp` sources plus library functions declared
STK-4.3 (MIT-style) or LGPL-with-Faust-exception (which
expressly allows choosing the generated code's licence).
Faust architecture files (GPL-3.0-or-later with exception)
are not copied. Codegen refuses GPL-declared library
functions. Faust is a build tool only, never linked/shipped.

## NCNN (Tencent) — BSD-3-Clause; weights are separate

NCNN source/binary is BSD-3-Clause (repo LICENSE.txt;
bundled third-party components carry their own notices).
Model weights are not covered by that licence: each model's
weights need their own check. The offline upscale pipeline
bundles no third-party weights and refuses external models
without a declared permissive licence. The own small model
weights are generated in code under MIT.
