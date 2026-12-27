# Module on/off — two tiers

Every module in the registry
(`modules/tork_modules`) carries a `tier` and a
`default_enabled` flag. There are exactly two ways a module
is switched, and the editor shows which one applies.

## Tier 1 — compile-time (heavy backends)

Native C/C++ libraries, GPU render passes, and GDExtension
addons: Steam Audio, ozz-animation, NVIDIA Blast/Flow,
GameNetworkingSockets, Basis Universal, enkiTS, Brixelizer,
Radiance Cascades, FSR 3.1, XeSS, SPlisHSPlasH, FleX/PBF,
FFT Ocean Compute, libpd, SoLoud, Terrain3D, LimboAI,
Yarn Spinner, Learned Motion Matching, Tracy Profiler.

- Controlled by a build feature flag (`steam-audio`,
 `terrain3d`, …; see `ModuleSet::compile_flags`).
- Off means **not built**: no binary weight, no licence
 surface, no runtime cost.
- Changing one needs a rebuild of the module, but not of the
  backend SDK: releases ship a prebuilt heavy-backend pack
  (see [prebuilt.md](prebuilt.md)) — download, unpack, tick on.
  The editor tick for these
 is a project build setting, not a live switch
 (`set_runtime` returns `NeedsRebuild` for them).
- Compile-time modules default **off**, with one exception:
 **daslang Scripting defaults on**. GDScript, built into the Godot foundation,
 stays on alongside it; neither replaces the other.
 NVIDIA FleX
 and Intel XeSS are never defaults (standing rule);
 default physics stays Jolt (`tork_physics`).

## Tier 2 — runtime (ordinary modules)

Pure Rust / logic modules already in the binary:
meshoptimizer, RVO2 crowd, WaveFunctionCollapse,
FastNoiseLite, LZ4, zstd, FFT Ocean (CPU), XPBD Solver,
RVT/Deformation, Ink, FFI Batch Bridge.

- Controlled by an editor tick, **no rebuild**.
- Tick state is saved in the project as `tork_modules.cfg`
 (`Name = on|off` lines; `ModuleSet::to_config` /
 `from_config`).
- Integrated runtime modules default **on**.

## Export rule

Export ships **only enabled modules**.
`ModuleSet::export_manifest` lists exactly what enters the
exported game (`name<TAB>tier` per line); the export build
uses `compile_flags` so disabled backends are not even
compiled, and the runtime config carries the ticks so
disabled runtime modules stay off in the shipped game.
