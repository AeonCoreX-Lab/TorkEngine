# Changelog

All notable changes to TorkEngine are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and TorkEngine adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

TorkEngine 0.x releases are pre-releases. See
[docs/releasing.md](docs/releasing.md) for the release process.

## [Unreleased]

### Added

- MuJoCo optional physics backend: `mujoco-upstream` feature in
  `tork_physics` (tag 4.2.0, Apache-2.0 verified from the
  official repo LICENSE), `MuJoCoUpstreamWorld` behind the
  `PhysicsWorld` trait via a C FFI bridge (MJCF recompiled in
  memory on body add/remove, state carried across),
  `Backend::MuJoCo` recommended for robotics/articulated
  contact dynamics, registry entry 93. Needs a source-built
  MuJoCo install tree (`TORK_MUJOCO_DIR`); build + contract
  tests in the `native-mujoco` workflow. Optional only —
  default physics stays Jolt. Also fixes the
  `reactphysics3d-upstream` build-script call, which was a
  bare function reference and compiled nothing.

### Fixed

- Phone editor dock discoverability + Tork Store source: all
  seven Tork docks now default to the upper-left slot as one
  tab strip (Modules, Terrain, Render, Hub, PCG, ECS,
  Sequencer, short tab names), so Terrain/Render are findable
  in the Android editor instead of hiding in bottom-left/right
  slots; the Hub dock opens with the Tork Store catalogue
  (auto-loaded, schema 2 with signed badges — the parser only
  accepted schema 1 while the live index is schema 2) beside
  the Godot Asset Library link, and the Asset Store tab
  carries Tork Store beside the Godot official source by
  default (patch-layer default plus a one-time EditorSettings
  merge for existing installs; Godot stays the selected
  source). Harness covers the source merge, schema 2 parsing
  and dock tab order. Phone-width screenshot and on-device
  confirmation still pending.

### Added

- Terrain GPU upload + 3D brush editor wiring:
  `tork_terrain::gpu_upload` (48-byte interleaved vertex
  packing, border/normal-aware dirty-chunk tracking,
  budgeted upload plans; the editor session tracks dirty
  chunks across dabs and undo/redo), `gpu/tork_terrain_rd.gd`
  RenderingDevice consumer (per-chunk vertex/index buffers,
  dirty-only `buffer_update`, LOD packing, offscreen
  splat/lambert draw asserted by pixel counts in the lavapipe
  self-test as `TERRAIN_SELFTEST`), and the editor plugin's
  chunked `ArrayMesh` terrain node (apron skirts, camera LOD,
  two splat textures for 8 paint layers, grass MultiMesh,
  HeightMap collision) with a 3D viewport brush (analytic
  ray-heightfield pick, terrain-draped preview ring, mouse +
  touch, one drag = one undo step registered with the editor
  undo manager, camera buttons pass through). Harness covers
  ray picking, dirty/LOD/grass/collision and synthetic-camera
  viewport strokes. Lavapipe/headless proof only — no
  real-GPU frame cost or phone-editor touch claim yet.

- Measured GI cost + far-impostor submission:
  `tork_gpu::gi_cost` (timestamp-sample summaries with warmup
  discard and sample floor, provenance-labelled tables —
  lavapipe/CPU numbers never calibrate a shipping budget —
  calibration into tier selection, switcher GI-budget demotion
  and predicted-cost promotion gate, `tork_gi_cost` JSON
  interchange + `gi_cost_report` example), harness
  `measure_gi_cost` segment timestamps with all six modes
  measured in the lavapipe self-test (`GI_COST`/`GI_COST_JSON`
  asserted in CI), `tork_crowdvat::impostor_submit` (LOD cut
  to per-atlas instanced billboard batches, frustum culling,
  instance cap, exact accounting) with the Godot MultiMesh
  consumer + billboard shader and a drawn demo ring, and
  Render-dock wiring for GI cost source/budget/measured table
  plus far-impostor settings. Methodology in
  `docs/gi-measured-cost.md`; no real-GPU cost table or
  device submission measurement claimed yet.
- Atmosphere frame compositing + MLAB GPU pass
  (`tork_postfx::atmosphere_gpu` frame contract,
  `tork_postfx::mlab_gpu`, `linear_depth`/`mlab_oit` compute
  shaders): per-frame post-opaque linear-depth conversion
  (Godot reverse-Z -> ray km, sky sentinel, stable far-depth
  form) -> Hillaire apply (aerial perspective + sky-view +
  sun disc) -> blit back into colour, tier march steps
  8/12/16; moment-based OIT clear/accumulate/resolve/
  composite over registered transparent fragments with
  fixed-point int32 atomics (exact, order-independent, no
  float-atomic extension), tier fragment caps, editor
  Render dock MLAB section + atmosphere composite settings
  with derived buffer-cost readout. Lavapipe readback
  asserted against CPU fixtures and the sorted-alpha A/B
  in CI (`CHUNK_D_SELFTEST`, `MLAB_HARNESS`); CPU Vulkan
  wiring/data proof, not real-GPU visual/performance
  proof — MLAB stays an optional off-by-default tier until
  device frame cost is measured.

- GPU instancing + Hi-Z cull + indirect compaction
  (`tork_hiz::instance`, `gpu/tork_instancing_rd.gd`,
  `instance_cull`/`instance_scan`/`instance_compact`/
  `instance_clear_tail` compute shaders): 64-byte instance
  records, frustum AABB + Hi-Z occlusion culling on
  RenderingDevice, prefix-sum scan with deterministic
  input-order compaction into `VkDrawIndexedIndirectCommand`s
  + visible IDs, zeroed tail for explicit-count indirect
  draws without CPU count readback, tier budgets
  (mobile/balanced/desktop instance + Hi-Z level caps, loud
  overflow), dirty-range partial uploads
  (`tork_bridge::upload` contract), harness
  `enable_instancing` + `register_instances`, and frame-graph
  passes in `tork_gpu` (opt-in). Lavapipe readback-asserted
  against the CPU reference in CI (`INSTANCING_SELFTEST`);
  CPU Vulkan wiring/data proof, not real-GPU performance
  proof, and no demo scene consumes the indirect buffer yet.
- BufferedVRAM ECS-to-GPU mirror (`modules/tork_vram`, 13 tests):
  CPU staging with per-slot coalesced dirty ranges, double/triple
  buffering with fence gating, budgeted upload plans, ECS column
  sync, and upload batches through `tork_bridge`
  (`BufferUploadBatch` command + C ABI `tork_bridge_push_uploads`).
  Bench: 100k instances, 1% moving = 126,933 upload bytes/frame
  vs 6.4 MB full. RenderingDevice consumer wiring and real-GPU
  measurement remain queued; no GPU performance claim yet.
- Explicit frame task DAG (`tork_tasks::FrameGraph`, 23 tests
  total): named ECS/render/audio priority-pool nodes, resource
  read/write conflict edges, deterministic plan (parallel waves,
  critical path), cycle detection reported by node name, and a
  deterministic inline execution mode.
- Unified SoA GPU particles + Hillaire atmosphere dispatch:
  `particle_integrate` rewritten as a structure-of-arrays step
  (position/life, velocity/size, colour/seed buffers) with
  analytic colliders, the full force set, respawn and a
  deterministic seed stream, mirrored by `tork_particle`'s GPU
  step contract; `atmosphere_sky` LUT builds (transmittance,
  multiple scattering, sky-view) and apply now dispatch from
  the harness on sun/parameter change (`tork_postfx`
  atmosphere GPU contract). Lavapipe readback asserted against
  the Rust CPU fixtures in CI; CPU Vulkan proof, not real-GPU
  visual/performance proof (frame compositing landed
  separately, above).
- GI tier runtime choice + far impostor/cluster LOD contracts:
  `tork_gpu::gi_tier` (Low/Medium/High/Ultra ladder over the
  screen-space/SSGI/Radiance Cascades/Brixelizer modes, device
  and project caps, VRAM gates, recorded downgrade reasons,
  frame-time switcher with hysteresis), `tork_crowdvat`
  far-impostor selection (octahedral descriptor, shared
  screen-space-error formula, crossfade, budget) and
  `tork_meshlet` cluster-LOD hierarchy (validated tree,
  error-budget cut, planner with conservative error bound).
  CPU contracts with tests; cook-time impostor generation,
  instanced submission and measured device proof remain
  queued.
- Editor wiring for the newer modules: **Tork Terrain** dock
  (sculpt/paint brush panel over the `tork_terrain` model —
  raise/lower/smooth/flatten/paint, falloff, up to 8 splat
  layers summing to 1, stroke-coalesced undo/redo, grass
  preview, mouse + touch, JSON interchange) and **Tork Render**
  dock (GI tier choice across screen-space/SSGI/Radiance
  Cascades/Brixelizer, Hillaire atmosphere, foliage, FSR/XeSS
  upscaling with the mobile-SDK and XeSS opt-in rules enforced,
  FluidSynth SoundFont opt-in with its LGPL warning, and
  accessibility/locale settings; quality presets, live derived
  render sizes, ProjectSettings + JSON persistence). The module
  panel mirror is re-synced to the 92-module registry
  (88 integrated, 3 Godot addons, 1 queued; FluidSynth SoundFont
  and Terrain Sculpt / Paint were missing), the Hub dock carries
  the Tork theme/header and registry summary, and the editor
  harness now covers all seven docks with click/touch simulation
  plus desktop/phone-width screenshot checks. Terrain/settings
  JSON is editor interchange until the Rust crates serialise;
  no GPU terrain upload or 3D-viewport brush yet.

- Foliage/Hi-Z/particle/deform GPU pass proof: per-pass
  readback statistics (`debug_read_sim_stats`) asserted on
  Mesa lavapipe in CI (`SIM_SELFTEST` — pyramid levels/coarsest
  depth, bend displacement within clamp, particle alive
  fraction, deform stamp centre depth/darken), deform
  bounding-box dispatch with a capped/validated stamp queue,
  and CPU-parity fixes (Hi-Z ceiling-division levels +
  non-finite-depth sanitisation, foliage cell-centre sampling
  + smoothstep falloff). Lavapipe is CPU Vulkan: wiring/data
  proof, not real-GPU visual or performance proof.

- Brixelizer-style two-level radiance-cache GI tier
  (`tork_gi::BrixelGi`, `tork_gpu::GiMode::Brixel` /
  `BrixelSsgi`, harness `enable_gi_brixel`): previous-frame
  radiance injected into a sparse per-brick 4x4x4 radiance
  cache, screen probes (8x8 octahedral) sphere-traced through
  the SDF bricks and shaded from that cache, L2 SH irradiance
  cache with neighbour propagation and hysteresis, diffuse +
  mirror-ray specular resolve. Seven RenderingDevice compute
  shaders with fixed-point atomic accumulation; SPIR-V
  compile-verified and lavapipe dispatch/readback-asserted in
  CI, not yet a real-GPU visual or performance proof.
- Mesh voxelisation into sparse SDF bricks, a packed GPU layout /
  cascade dispatch plan, and RenderingDevice compute shaders for
  voxelisation, probe classification, top-down radiance-cascade
  trace/merge/bounce/temporal update, and cascade screen sampling.
- SSGI GPU ray-march shader with temporal accumulation plus a
  bilateral denoise shader that can add cascade GI in combined
  mode; harness mesh-registration API and GI statistics/readback
  self-test. CI now compiles the shaders to SPIR-V and dispatches
  the demo on Mesa lavapipe with a GI readback assertion. This is
  not yet a real-GPU visual or performance proof.

### Fixed

- FSR shader push-constant block size now matches the harness
  upload exactly, and the harness injects the samplerless-texture
  extension required by strict Vulkan drivers.

## [0.1.0] - 2026-12-28

### Added

- Opt-in post-quantum hybrid key exchange (X25519+ML-KEM-768)
  and ML-KEM-768 pack-key wrapping behind `pqc` features, off by
  default; see docs/pqc.md.

- Tork Store: decentralised plugin/asset store in its own index
  repository (AeonCoreX-Lab/tork-store) with PR publishing,
  automated entry validation, maintainer manual approval, an
  Astro + React website, and editor Tork Hub dock browsing next
  to the Godot Asset Library. See `docs/asset-store.md`.

- Official Android editor support: branded TorkEngine editor APK
  (app name, application id `org.aeoncorex.torkengine.editor`, launcher
  icon/splash from `branding/`) built by the `build-android-editor` CI
  workflow for arm64 + x86_64. See `docs/android-editor.md`.

- Googlebook OS support: documented native development paths
  (Android editor app; Linux x64/arm64 editor in the pKVM Linux
  environment), Linux arm64 editor CI workflow, and
  `googlebook-x86_64` / `googlebook-arm64` Module Hub platforms.
  See `docs/googlebook.md`. Not yet verified on Googlebook hardware.

- Tork Module Hub (`tork_hub`): module manifest format, dependency
  resolver, project lockfile (`tork.lock`), content-addressed offline
  cache with SHA-256 pin verification, editor download-on-demand dock.

- Patch-layer engine foundation on a pinned Godot 4.8 upstream
  (`upstream.json`), with TorkEngine branding (name, logo, splash, binary
  name) applied from `patches/` and `branding/`.
- Own Rust ECS (`tork_ecs`) with archetype storage, cached queries,
  parallel scheduling, change detection, and editor snapshot export.
- Modular Gem registry (89 modules) with two-tier toggles: heavy native
  backends behind compile-time flags, ordinary modules toggled at runtime;
  exports include only enabled modules.
- Physics backends: Jolt by default; Rapier, Avian, Bullet,
  ReactPhysics3D, Newton, and PhysX (optional, source-built only) behind
  feature flags. Own XPBD soft-body solver.
- Scripting: daslang enabled by default alongside GDScript; Quirrel and
  Lua optional. C# available through the upstream .NET build.
- Rendering passes on the single Godot `RenderingDevice` renderer:
  Hi-Z occlusion, FFT ocean, deformation field, radiance-cascade GI,
  SSGI, post effects, FSR upscaling (XeSS optional, never default).
- Editor plugin: module panel, ECS inspector, PCG graph dock, sequencer
  timeline, Tork theme.
- Netcode: reliable UDP transport, Noise-encrypted sessions with relay,
  rollback, 128-tick competitive layer, replay tooling.
- Export pipeline verified in CI for Linux, Windows, and Android,
  including a playable slice.
- Release system: `VERSION`, this changelog, `scripts/cut-release.sh`,
  `scripts/pre-tag-audit.sh`, and the tag-driven release workflow.

### Notes

- GPU phone-test scene verified on a real Redmi 15C through the
  Mobile renderer: 60 FPS on the mobile and balanced scalability
  tiers (FSR shader pass off there), 31 FPS on the all-on stress
  tier with the FSR shader pass on, collision and orb collection
  working. FSR 3.1 SDK temporal
  dispatch is proven in-engine on lavapipe; SDK dispatch on a real
  GPU is still queued. Module maturity varies and is tracked
  honestly in `docs/production-readiness.md`.
