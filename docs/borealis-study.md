# Borealis renderer study (2026-12-26)

Deep study of Facepunch's **Borealis** renderer in the study clone at
`~/workspace/study/sbox-public` (commit
`3f413e98672152167727836128c53760fb609d3e`, 2026-12-26), focused on
GPU-driven visibility, the visibility buffer, the Slang shader
pipeline, render-thread architecture, the pass planner's
Reads/Writes model, clustered lighting, and meshlet/GPU culling —
mapped against our current work: `modules/tork_hiz` (Hi-Z pyramid,
visibility-buffer packing, indirect-draw compaction, CPU reference),
`modules/tork_gpu` (frame graph), and the `gpu/` CompositorEffect
harness.

Companion to `docs/sbox-study.md` (whole-engine survey); this file is
the renderer-only deep dive and does not repeat its licence section
beyond the one paragraph below.

## Licence and method

- The C# source studied here is MIT (`LICENSE.md`, © 2025 Facepunch
  Studios Ltd). The native Source 2 binaries are EULA, are not in the
  clone, and were not touched. Third-party components are separately
  licensed (`game/thirdpartylegalnotices/`).
- **No code was copied.** Everything below is architecture and
  algorithm ideas, to be re-implemented in our own modular Rust /
  GLSL style if adopted. File paths are given so any claim can be
  re-checked in the clone.
- Caveat on sources: Borealis code constantly references design docs
  under `docs/reference/borealis*.md` (e.g. `borealis-gpu-driven.md`,
  `borealis-standalone-modules.md`). Those files are **not in this
  clone** (the `docs/` tree is absent), so this study is from source
  and shader comments only. Where behaviour is only implied by a
  comment, it is reported as such.
- Scale, for calibration: `engine/Borealis` ≈ 33k lines of C#,
  `engine/Borealis.Backend` ≈ 41k, `engine/Borealis.Vulkan` ≈ 26k,
  `engine/Borealis.Slang` ≈ 20k, plus ~4k lines of GPU-driven pass
  shaders in `game/core/shaders/passes/gpu_driven/`. This is a
  production renderer that replaced a native one; most of its mass is
  compatibility with Source 2 content and materials. We want its
  visibility ideas, not its surface area.

## The one structural fact that decides everything for us

Borealis **owns the whole renderer**: its own Vulkan device
(`engine/Borealis.Vulkan/`), its own scene mirror
(`engine/Borealis/World/`), its own material/shader system
(`engine/Borealis.Slang/`, `engine/Borealis.Backend/`). It can
therefore replace the depth prepass, write per-sample triangle IDs
into a second render target, compact index buffers on the GPU, and
issue one indirect multi-draw per pipeline — because nothing else
draws.

TorkEngine has exactly one renderer and it is **Godot's
RenderingDevice**. Our harness (`gpu/tork_gpu_harness.gd`) is a
`CompositorEffect` at `EFFECT_CALLBACK_TYPE_POST_OPAQUE` with
resolved-depth access: by the time we run, Godot has already culled,
prepassed (if at all) and drawn opaque geometry its own way. We
cannot insert a custom prepass, cannot add an ID target to Godot's
opaque pass, and cannot substitute GPU-compacted indirect draws for
Godot's draw submission from a compositor callback.

So the mapping is not "port Borealis". It is three buckets:

1. **Directly usable now** inside a compute harness that reads depth
   and writes buffers/textures (Hi-Z build quality, cull-test
   conservatism, adaptive on/off, stats, debug views, planner
   discipline).
2. **Usable if/when Godot exposes the hook** (indirect draw with
   GPU count, custom prepass/ID target, mesh shaders) — design our
   CPU references so they are ready, verify the hook on a real
   device before building on it.
3. **Not for us** (own Vulkan device, Source 2 material conversion,
   resident scene mirror, Slang toolchain) — noted so we do not
   drift into them.

Every priority item below is tagged with its bucket.

## Architecture at a glance

Four layers, each its own project, dependencies pointing down
(`engine/Borealis/README.md` is the authoritative summary):

| Layer | Path | Role |
| --- | --- | --- |
| Renderer core | `engine/Borealis/` | Render objects, visibility, lighting, frame recording. Device-agnostic: draws through a host-supplied `GpuDevice`/`GpuContext` (`Gpu/`). Knows nothing about GameObjects or native views. |
| Backend | `engine/Borealis.Backend/` | The concrete device: GPU-driven tables/pages, material objects, meshlets, LODs, texture streaming, pass-module loading. |
| Vulkan | `engine/Borealis.Vulkan/` | Raw Vulkan: queues, timeline semaphores, bindless table, memory allocator, pipeline cache, breadcrumbs/crash reporting. |
| Shader compiler | `engine/Borealis.Slang/` + `engine/Borealis.Shaders/` + `engine/Borealis.ShaderRuntime/` | Slang-based compilation, combo/variant system, offline archives, disk cache, legacy Source 2 shader conversion. |

The bridge to the game (`engine/Sandbox.Rendering/`) mirrors scenes
into Borealis; the renderer itself never sees engine objects. That
separation — renderer core testable headless, host integration in one
bridge — is the same shape as our `tork_*` CPU-reference crates plus
the Godot harness, and Borealis proves it at scale: Collect/Prepare
are CPU-only and unit-tested without a GPU
(`engine/Tests/Borealis.Test`, a headless recording device), real
Vulkan tests run serially with validation
(`engine/Tests/Borealis.Vulkan.Test`), and golden-image render tests
capture lab presets on Lavapipe (`engine/Launcher/BorealisLab/`).

**For us:** our CPU-reference-first rule is validated by a shipping
renderer. The gap is not method; it is that Borealis's references
have a GPU executor and ours (`tork_hiz`, `tork_gpu`) are still
compile-verified only. Closing that verification gap outranks every
new algorithm in this document.

## A frame, and where visibility happens

`RenderSystem.Render(world, view, target)` runs four phases
(`engine/Borealis/README.md`, `Pipeline/RenderSystem.cs`):

1. **Collect** — query the spatial tree, test bounds and screen size,
   group visible objects by feature.
2. **Prepare** — pick LODs, sort runs, pack lights, write transforms.
   Shadow views are collected/prepared the same way as the main view.
3. **Setup** — resolve GPU resources, upload constants and buffers.
   (Rule: never resolve GPU resources in Collect/Prepare.)
4. **Draw** — record the planned layers and submit in order.

Visibility is therefore **layered**, cheapest first, and each layer
only sees survivors of the previous one:

1. CPU spatial tree + frustum + screen-size cull (Collect).
2. GPU resident/frustum/size cull writing instance records and
   indirect commands (Setup, one dispatch for all views).
3. GPU occlusion cull, two-phase: early against last frame's depth
   chain, late/final against this frame's prepass chain.
4. Meshlet cull inside the depth prepass (frustum/size, optionally
   Hi-Z in phase two).
5. Per-triangle visibility: the prepass writes triangle IDs; a mark
   pass records which triangles own a sample; the forward pass draws
   only those triangles from a compacted index buffer.

Layers 2–5 are all on by default (each with a `-no-…` kill switch in
`engine/Borealis.Backend/BackendDevice.cs`), and **anything the
GPU-driven path cannot draw falls back to the CPU-driven path** —
eligibility is per material/shader/mode, with the reasons counted and
reported (`GpuDrivenLeftCpuDriven`). That fallback discipline is as
important as the fast path: correctness never depends on the GPU
path accepting a draw.

## CPU culling (Collect)

- `Culling/SpatialTree.cs` — dynamic AABB tree (Box2D-style, 3D
  surface-area heuristic), padded leaf bounds, reinsert only when
  bounds escape padding, shrink hysteresis. Queries may run
  concurrently; mutations are exclusive. A version counter invalidates
  cached query marks when the tree moves.
- `Culling/SizeCull.cs` — screen-size culling compared squared (no
  per-object sqrt); shadow cascades cull by texel size instead of
  camera screen size, so caster selection is camera-independent.
- `Culling/ViewFrustum.cs`, `Culling/CullingBox.cs` — frustum tests
  and the shared bounds representation.

**For us:** Godot does its own scene culling; we have no Collect
phase to optimise. The transferable ideas are the *contracts*:
padded bounds + hysteresis to avoid reinsert churn, squared
comparisons, and a version counter to invalidate cached visibility.
If `tork_hiz` ever grows a CPU instance list (editor/headless), copy
the contracts, not the tree. Priority: low (bucket 1, later).

## GPU-driven core: resident geometry, records, multi-draw

This is the centre of Borealis and the part with no equivalent in
TorkEngine yet.

- **Geometry pages.** Static model geometry is kept in GPU-driven
  pages as it loads (`BackendDevice.GpuDrivenGeometry`,
  `Backend/GpuDrivenTables.cs`, ~2.2k lines). The CPU-driven path
  draws from the same pages, so there is one copy of geometry.
- **Records, not bindings.** Per-draw data (geometry, draw, material)
  lives in GPU tables; vertex shaders *pull* their inputs
  (`PulledLayout`: a vertex layout with no attributes). One
  multi-draw per pipeline + pass state replaces per-object draws.
  Shaders get a generated `.gpudriven` variant; eligibility requires
  the variant to exist and not read draw IDs in ways the path cannot
  supply.
- **Resident lists.** Aggregate batches (many static fragments sharing
  one material, `World/Objects/AggregateObject.cs` — a map's world
  geometry), static meshes, and overlays are kept as resident plans
  across frames and compatible views
  (`Backend/GpuDrivenPlan.cs`, `Pipeline/Features/*.Resident.cs`):
  cached buckets, batch records and multi-draws, validated by list
  version, record epoch, material versions and attribute hashes
  before reuse. Workers validate without locking; the first
  fingerprint is immutable.
- **One cull dispatch for all views.**
  `borealis_resident_cull_cs.shader` culls every view's resident
  batches in a single dispatch (a thread per entry looping over
  views), writing instance records and indirect commands
  (`Backend/BackendContext.ResidentCull.cs`). Sun-shadow views defer
  their cull until receiver masks exist, so masks cull casters too.
- **Compaction with a count buffer.** With `drawIndirectCount`, the
  cull writes only kept fragments' commands packed at the start of
  each multi-draw (`GpuDrivenCompaction`, on by default where the
  device supports it). Without it, culled fragments remain as
  commands with instance count 0. Both layouts exist permanently —
  the fallback is a supported configuration, not an error.
- **Record memo.** Each view's GPU-culled batch records are memoised
  between frames (`Backend/GpuDrivenRecordMemo.cs`) so a batch drawn
  again with identical material/geometry/attributes/lighting skips
  table lookups. Tests can disable it to compare against fresh
  lookups — memoisation is verified, not trusted.

**For us:** bucket 2/3. We cannot submit multi-draws for Godot's
scene. But two ideas are bucket 1 and directly shape `tork_hiz`:

- **Dual compaction layouts.** Our `indirect::compact_into` is the
  fixed-buffer + count shape. Borealis shows the production answer
  when the count-from-buffer feature is missing: keep one command
  per instance and zero the instance count of culled ones. Add that
  as a second CPU-reference mode (`zero_culled`) so the harness has a
  defined behaviour on devices/Godot paths without indirect-count,
  instead of an untested gap. Priority: **P1**.
- **Eligibility + counted fallback.** Every GPU path in Borealis has
  an explicit eligibility test and a counter naming why items fell
  back. Our harness should do the same per pass (e.g. Hi-Z skipped:
  no depth / size changed / below threshold), surfaced in stats,
  never silent. Priority: **P1**.

## Occlusion culling: the two-phase depth chain

There are two distinct occlusion systems; do not conflate them.

### A. Instance occlusion against a min/max depth chain

`Culling/OcclusionCuller.cs`, `Pipeline/Layers/OcclusionCullLayer.cs`,
shader `game/core/shaders/passes/frame/occlusion_cull_cs.shader`.

- The depth chain stores **min and max depth per mip texel**
  (`float2`, r = min, g = max; `Pipeline/Layers/DepthChainLayer.cs`),
  built on the graphics queue after the prepass; the first dispatch
  can also resolve MSAA depth, and each dispatch emits up to six mips
  (FidelityFX SPD style, `downsample_spd.shader`: a 64×64 tile per
  group, then a separate dispatch for the tail so all writes are
  visible).
- **Early cull** tests against **last frame's** full-resolution chain
  and the view it was drawn from (`Culling/OcclusionHistory.cs`
  retains chain + view; a freeze mode keeps a fixed chain for
  debugging). Survivors draw in the depth prepass.
- **Late cull** re-tests only what the early cull rejected, against
  **this frame's** chain; survivors draw in a late prepass. The
  **final** phase tests everything the forward pass will draw
  against this frame's chain. The early result is recomputed
  identically in the second dispatch (precise arithmetic) so "missed
  early" is exact without storing per-instance state.
- The late chain is **quarter-resolution and conservative**: mip 0 is
  one texel per 4×4 pixels, built to be safe where the effects chain
  is not (the effects chain keeps only MSAA sample 0 and misses
  alpha-to-coverage gaps — `Culling/OcclusionDepth.cs`). The viewport
  uniform carries width, height, mip count, and log2 of a mip-0
  texel's pixel width, so one shader serves both chain shapes.
- The box test (`TestBox` in the shader): project 8 corners; any
  corner at/behind the near plane → **untested, drawn**; fully
  off-screen → untested; pad the pixel rect by 1 px for TAA jitter;
  pick the finest mip covering the rect in at most a **2×2 texel grid
  for instances, 8×8 for aggregate fragments** (fragments are big on
  screen, so they test more texels); if the rect needs more texels
  than the grid, untested. Hidden only if **every** tested texel is
  nearer than the box's nearest depth, with a 0.1% multiplicative
  margin so coplanar surfaces stay visible. Reverse-Z throughout
  (nearest = max NDC z; compare against chain min).
- Output is indirect args + culled instance IDs per phase, emitted
  with atomics; fragment runs either compact survivors to the front
  with a GPU count (needs `drawIndirectCount`) or draw hidden
  fragments with zero instances (`Culling/OcclusionOptions.cs` — the
  same dual layout as above).
- **Stats are part of the design**: visible/tested/final instances,
  fragments, hidden fragments, triangles, hidden/missed/untested
  triangles (missed = estimated hidden triangles inside fragments
  still drawn). Readback is throttled (every N frames; each readback
  allocates staging). A debug view draws hidden/tested boxes over the
  tested depth, with per-cell reason codes (never / visible /
  untested / partly hidden / hidden / late) rasterised into a grid
  buffer by the cull shader itself.

### B. Two-phase Hi-Z inside the GPU-driven prepass

`game/core/shaders/passes/gpu_driven/borealis_hiz_cs.shader`,
`BackendDevice.HiZOcclusion` (on by default, `-no-hiz-occlusion`).

- Phase one draws **last frame's visible fragments** first; a Hi-Z is
  built from that depth (levels packed consecutively in one buffer,
  one float per texel, plus a group-completion counter — each group
  reduces through level 3, the last group builds the remaining
  levels once all level-3 writes are visible: single-dispatch
  pyramid, no barrier chain); phase two culls the remaining
  candidates against it (finest mip covering the rect in ≤2×2
  texels; near-plane crossers pass).
- **It is adaptive, per view, and measured.** A view only keeps
  two-phase if a frame occludes at least `HiZPayIndices` indices
  (default 3,000,000); otherwise it turns off and re-tests with one
  test frame every 30 frames (`HiZTestFrames`). Calls with fewer
  than 2,048 fragments never go two-phase (build + second pass costs
  more than it can save). Counts are read back a few frames later,
  ring-buffered per frame.
- It composes with meshlet culling (phase-two meshlets also test the
  Hi-Z) and is disabled when mesh-shader IDs are active — features
  declare mutual exclusion explicitly rather than stacking blindly.

**For us — this is the most directly applicable section.** Our
`tork_hiz` pyramid is max-reduction in standard depth (0 near, 1
far), built level-by-level with a barrier per level in the harness,
from post-opaque depth. Borealis differences worth adopting, in
order:

1. **P0 — Adaptive enable with a pay threshold and periodic
   re-test.** Hi-Z is not free (build + cull + extra pass). Borealis
   measures occluded work and turns itself off per view, re-probing
   every 30 frames. Our harness currently always builds the pyramid
   when enabled. Add the same shape to the CPU reference first:
   a small state machine (on / off / test-frame) driven by occluded
   instance/index counts, with thresholds as named constants. This
   is pure logic, testable today, and prevents the classic
   "optimisation that costs more than it saves" on phone GPUs.
2. **P0 — Bounded texel grid + untested-is-drawn.** Our
   `footprint_max` scans every texel the rect touches at the chosen
   mip (≤~3×3 by construction). Borealis caps the grid (2×2 / 8×8)
   and treats over-cap, near-plane, and off-screen as *untested →
   drawn*, and counts untested separately. Adopt the explicit
   three-way outcome (hidden / visible / untested) in
   `tork_hiz::projection` instead of a boolean, so stats can show
   how much work the test is *not* deciding. Keep our conservative
   guarantee; this only makes the undecided set visible.
3. **P1 — TAA-jitter padding and relative margin.** Pad the screen
   rect by 1 px; use a relative depth margin (theirs: 0.1%
   multiplicative in reverse-Z) in addition to our absolute caller
   bias. Cheap, prevents edge flicker and coplanar acne. Mirror in
   CPU reference + shader together.
4. **P1 — Quarter-resolution conservative chain for the late test.**
   If we ever test against same-frame depth, mip 0 at 4×4 px is
   enough and 16× cheaper to build; and never reuse an effects
   depth chain that drops MSAA samples / alpha-to-coverage — build
   a conservative one. Record this in `tork_hiz` docs now so the
   harness does not later alias Godot's effect depth.
5. **P2 — Single-dispatch pyramid (SPD-style).** Our harness chains
   ~11 dispatches with barriers. Borealis builds six mips per
   dispatch, and the Hi-Z variant does the whole pyramid in one
   dispatch with a last-group-finishes tail. On mobile, dispatch +
   barrier count matters. This is a shader optimisation to do
   *after* a device run proves the current chain correct — and it
   must keep diffing against the CPU reference. Note their Hi-Z is a
   flat buffer of packed levels, not a mipmapped texture; either
   layout works, but packed levels avoid per-level texture objects
   in the harness.
6. **P2 — Min+max chain.** Borealis stores both because other
   consumers (contact shadows, AO, fog) need max. For occlusion
   alone one channel suffices (ours: max in standard depth). Only
   add the second channel when a named consumer needs it; do not
   pre-build it.
7. **Not now — early/late/final three-phase emission.** It exists
   because Borealis owns prepass + forward. From a post-opaque
   compositor we have one depth snapshot per frame; the honest
   equivalent is previous-frame pyramid + conservative bias, which
   `tork_hiz` already documents. Revisit only if Godot gives a
   pre-opaque hook with depth (bucket 2).

Depth convention note: Borealis is reverse-Z end to end and never
converts. We convert Godot reverse-Z to standard depth at pyramid
level 0 (`gpu/shaders/hiz_downsample.glsl`). The conversion is one
`1.0 - raw` per texel, but it loses the precision distribution
reverse-Z exists for, and every comparison then differs from the
renderer's. Long-term, mirroring Borealis (keep reverse-Z, min
reduction, flipped comparisons) is cleaner; `tork_hiz` already flags
this as unimplemented. Treat as a deliberate, separately-tested
change (P2), not a drive-by.

## Visibility buffer: IDs, marking, triangle compaction

Borealis's "visibility buffer" is **not** a deferred shading buffer.
It is a visibility-*driven forward* pass: the prepass records which
triangle owns each sample, and the forward pass then draws only
triangles that own at least one sample. Shading stays forward, with
full materials; what is saved is vertex/fragment work on triangles
that would lose the depth test everywhere.

- **ID format.** The IDs prepass (`borealis_gpu_driven_ids.shader`)
  writes, per sample, a `uint2`: (provoking vertex's bit + 1,
  instance record). Zero is background. It is a variant of the depth
  prepass with `earlydepthstencil`, no discards, taking culling /
  depth / stencil state from the variant it stands in for, so depth
  is bit-identical to the plain prepass. Triangle identity is by
  **first (provoking) vertex**, which is why meshlet building
  preserves triangle corner order and why index ranges are grouped
  by provoking vertex (`Backend/Meshlets/MeshletSet.cs`).
- **Marking.** `borealis_gpu_driven_mark_cs.shader` scans the ID
  target and sets bits in a per-owner vertex mask ("vertex bits":
  reported in MiB in `GpuDrivenReport`, with growths and
  no-room requests counted). A dirty list (indirect dispatch args +
  indices of mask words set from zero) lets the next frame clear
  only what was touched; overflow requests a full clear. Consecutive
  prepass calls can share one mark ("merged marks") instead of
  marking the whole target per call.
- **Compaction.** `borealis_gpu_driven_compact_cs.shader`: a group
  per listed fragment decides to draw it whole, compact only its
  sample-owning triangles into a shared index buffer, or drop it;
  large fragments are processed in parts (queue → count by part →
  decide → copy by part) so one huge fragment cannot serialise the
  dispatch. Per-fragment frame stamps tell forward which fragments
  the prepass drew IDs for this frame; stale stamps mean "not
  listed", never "visible".
- **Reuse of IDs.** The same ID target feeds normals-from-IDs for AO
  and object-motion reconstruction
  (`borealis_ids_normals_cs.shader`, `Pipeline/Layers/IdsNormalsLayer.cs`),
  and a debug IDs view (`borealis_ids_view_cs.shader`). Two-word IDs
  are retained only when a consumer asked (decided before the frame,
  held 30 frames after demand stops so intermittent readers do not
  thrash allocations).
- **Failure shape.** Every stage degrades to drawing whole fragments:
  no room in the compacted buffer, too many kept meshlets, missing
  shader module → whole draw. Visibility is an optimisation layered
  on a correct renderer, never a correctness dependency.

**For us:** our `visbuffer` packing (64-bit instance|triangle;
32-bit 20|12 with overflow → `None`; all-ones background) is a
different, more conventional design than Borealis's
(vertex-bit, instance-record) pair. Neither is wrong; they optimise
different things:

- Ours identifies a triangle directly — right if a future compute
  shading pass resolves pixels from IDs.
- Theirs identifies a triangle *by its first vertex* so marking is a
  bit-set in a mask indexed by vertex, and compaction is a scan of
  the fragment's own indices testing bits — no per-triangle table,
  and the mask doubles as the "which vertices matter" set.

Bucket: 2 (needs an ID-writing prepass we do not control). Actions:

- **P1 (docs/design):** record in `tork_hiz` that if Godot ever
  exposes a prepass ID target, the provoking-vertex + bitmask scheme
  is the lower-memory option and requires corner-order preservation
  in our mesh pipeline from day one. Corner order is free to keep
  now and expensive to retrofit.
- **P2:** add a CPU-reference mark/compact over our packed IDs
  (visible-triangle set → compacted index list, whole-fragment
  fallback when compaction would not shrink) so the algorithm is
  tested before any GPU hook exists. Include their rule: below a
  culled-share threshold, copying costs more than drawing whole —
  draw whole.
- **Not take:** normals/motion-from-IDs. It only pays when you own
  the prepass and the AO/motion consumers; Godot owns both for us.

## Meshlets and mesh shaders

- Meshlets are built by cutting index ranges after load
  (`Backend/Meshlets/MeshletBuilder.cs`, meshoptimizer; default
  64 vertices × 124 triangles, `-meshlets 32x32` to change), or taken
  from cooked model data when the resource compiler already made
  them (`Borealis.Source2/Models/MeshletCooker.cs`). Building is
  async on a quarter of the cores, cached on disk, with pooled
  scratch; every triangle lands in exactly one meshlet or the range
  draws whole. Bounds are boxes; **normal cones are deliberately not
  used** ("offer little culling for world geometry").
- Culling (`borealis_meshlet_cull_cs.shader`) runs in the depth
  prepass: a group per listed fragment tests its meshlets against
  the view (frustum/size, plus Hi-Z in two-phase phase two) and
  copies kept meshlets' indices into compacted buffers (16- or
  32-bit), binning commands front-to-back for depth rendering.
  Below a culled-share threshold the fragment draws whole; if a
  chunk cannot reserve buffer space, it emits the whole fragment.
- Mesh shaders are an **opt-in alternative** (`-mesh-shaders`,
  device capability + pass module + meshlets all required):
  `borealis_meshlet_ids.shader` does task-group culling and launches
  a mesh group per kept meshlet writing depth + IDs. Notably,
  enabling mesh-shader IDs **disables** two-phase Hi-Z — the two
  prepass strategies are alternatives, not layers.

**For us:** bucket 2, and low priority even then. Mesh shaders are
not a safe assumption on the Android GPUs we target, and Godot's
RenderingDevice does not expose them to us. The transferable parts
are offline: meshlet cutting at import/cook time with a disk cache,
box bounds only, whole-range fallback, and a culled-share threshold
before copying indices. If `tork_import`/`tork_assets` ever cook
geometry, add meshlet ranges to the cooked format then (P3); do not
build a runtime meshlet system now. **Not take:** task/mesh shader
path, normal-cone culling (Borealis itself rejects it).

## Pass planner: Reads/Writes over a fixed layer list

Borealis does **not** have a general frame graph. It has a **fixed,
hand-ordered layer list** (`Pipeline/RenderSystem.Layers.cs`, ~135
lines: early occlusion cull → prepass → late cull → late prepass →
depth chain → shadow receiver masks → IDs normals → async-compute
stages → shadows → fog → … → opaque → sky → decals → translucent →
post → output → occlusion history) and a planner that prunes and
overlaps it:

- Each layer declares `Writes` and `Reads(frame)` as a
  `FrameResources` flag set (`Pipeline/Layers/RenderLayer.cs`,
  `Pipeline/FrameResources.cs` — a closed enum of named resources:
  depth chain, quarter depth, bloom input, main depth, AO, contact
  shadows, reflections, shadow maps, occlusion args, IDs normals,
  receiver masks, …). `Reads` defaults to `Untracked`, which is a
  **scheduling barrier**: declaring real inputs (or `None`) is what
  earns overlap. `HasSideEffects` defaults to true for layers that
  write nothing tracked, so an undeclared layer is kept, not culled.
- Planning drops producers nobody reads (dead-layer elimination),
  unless they have side effects. Layers are told *not* to duplicate
  reader checks in `IsNeeded` — declare resources and let planning
  cull.
- With async compute enabled, consecutive `SupportsAsyncCompute`
  passes (contact shadows, AO) run on the compute queue beside
  independent graphics work (shadow maps); waits are inserted from
  the declared resources. `HandOff`/`TakeBack` hooks bracket the
  compute batch with graphics-side transitions.
- Recording is segmented (`Pipeline/FrameRecorder.cs` +
  `FrameRecorder.Schedule.cs`): mesh layers split into segments by
  estimated draw count (with timing history), recorded in parallel,
  one context per recording thread, submitted in order; small frames
  stay serial on one context. Workers read prepared state and write
  only their own context/lists; main-thread-only work is declared
  per layer (`RecordsOffMainThread`, and a per-frame variant for
  layers that only sometimes draw custom objects). A prefix of
  segments can submit early while workers finish the rest.
- The plan is inspectable: frame-plan debug tab (layers,
  dependencies, segments, timings), per-layer recording costs kept
  frame to frame.

**For us:** `tork_gpu` is the opposite shape — a general graph with
named resources, hazard-derived barriers, lifetimes and transient
aliasing, compiled from declarations. Borealis suggests three
refinements, all bucket 1:

1. **P1 — `Untracked` as the safe default.** In `tork_gpu`, a pass
   that under-declares reads/writes currently risks a missing
   barrier. Adopt Borealis's rule: undeclared access is a full
   barrier and keeps the pass alive; precise declarations are an
   optimisation the author opts into. Fail-safe beats fail-fast for
   a graph whose executor is a harness we are still verifying.
2. **P1 — Dead-pass elimination.** If no later pass reads a
   transient and the pass has no side effects, drop it at compile
   time (with the drop reported). Our preset already re-wires around
   disabled stages; this generalises it to any graph.
3. **P2 — Closed resource vocabulary for the standard frame.** A
   flag-set enum for the known frame resources (depth, Hi-Z, bend
   field, particles, …) alongside free-form names, so the standard
   preset's dependencies are checkable at a glance and typos are
   compile errors. Keep free-form names for experiments.
4. **Not take — async compute and parallel recording.** Godot's
   RenderingDevice gives us one compute list in a compositor
   callback; there is no second queue to overlap and no draw
   recording to parallelise. Our single-queue model is correct for
   the host. Revisit only if the host changes. (Borealis's segment
   machinery also exists because CPU draw submission was their
   bottleneck; GPU-driven multi-draw is what shrank it — the lesson
   is "remove submission work", not "parallelise submission".)

## Render-thread architecture

- There is no single dedicated render thread owning the frame in the
  classic sense. The host thread calls `RenderSystem.Render`;
  recording fans out to a worker pool sized by **physical** cores
  (SMT-aware), reserving capacity for render + game threads
  (`FrameRecorder`); `BOREALIS_RECORD_THREADS` overrides. Host
  identity is thread-local (`RenderHost.Current`, captured per
  recorder) so workers see the right settings/convars.
- Submission is timeline-semaphore based, one value per submission
  per queue (`Borealis.Vulkan/Device.Submit.cs`); frames in flight
  are clamped to 1–4 (`Device.cs`), each slot retaining its command
  lists and queue progress so resources retire only when the GPU
  passes them. Queue calls serialise under per-queue locks; device
  loss retires submissions instead of hanging waits.
- Background work (shader compiles, meshlet/LOD builds, texture
  streaming, pipeline prewarm) runs on workers holding **leases**
  that keep the device alive (`Device.Workers.cs`); disposal waits a
  bounded time, then the last lease-holder tears down. Uploads go
  through a ring with a per-frame budget (`Gpu/UploadRing.cs`,
  `Backend/UploadBudget.cs`); steady-state allocation is banned in
  hot paths and enforced by a test
  (`PipelineTests.CollectAndPrepareDoNotAllocate`).

**For us:** Godot owns threads, queues, and frames in flight; none of
this is directly actionable (bucket 3). Two disciplines transfer
(bucket 1, P2): (a) no steady-state allocation in the harness pass
list — build it once, mutate counts, which our harness should assert
in its demo; (b) budgeted uploads with a named per-frame cap if/when
we upload instance data per frame. The lease/teardown pattern is
worth remembering for any future native helper process, not now.

## Slang shader pipeline

- Shaders are **modules** (`Borealis.Slang/Passes/PassModule.cs`):
  one file declares entry points (`MainVs`/`MainPs`/`MainCs`), modes,
  dynamic/static combos, features and render state in a header
  dialect that `sbox/pass.slangh` compiles to nothing and the
  compiler reads as metadata. Each combo value set is a define; a
  module compiles once per stage × combo values. Entry points for
  other stages are blanked per compile so one file holds all stages.
- Two tiers: **pass modules** (fullscreen/UI/tools/compute, raw) and
  **surface shaders** (materials, with generated material inputs from
  a reflected layout). GPU-driven variants are either hand-declared
  by engine modules (`GpuDrivenVariant(condition)`) or **generated**
  from an author's vertex/pixel stages by wrapping them — authors do
  not write the GPU-driven form.
- Compilation is offline-first: build-time archives
  (`Borealis.ShaderRuntime/PrecompiledShaderArchive.cs`), then a disk
  cache keyed by compiler identity + tier + source text, valid only
  while every file the compile read is unchanged, with
  install-relative dependency paths so offline entries serve any
  install (`Borealis.Slang/Cache/CompileCache.cs`). Runtime compiles
  are counted with a reason (no archive entry / stale / missing
  combo) and wall time; source compilation at runtime is opt-in for
  authoring. Pipelines are prewarmed from a manifest and deferred
  where possible (`Backend/PassModules.Prewarm.cs`,
  `Borealis.Vulkan/Device.DeferredPipelines.cs`), with a pipeline
  cache file on disk.
- Reflection is a contract: backend constant structs are **checked
  against shader reflection** (noted in the Hi-Z and meshlet shader
  headers), and standalone modules describe themselves so the Vulkan
  layer needs no legacy `.shader_c`. Legacy Source 2 shaders are
  converted (`Borealis.Slang/Legacy/`) — a large, Borealis-specific
  surface.

**For us:** bucket 3 for Slang itself — Godot compiles our GLSL to
SPIR-V; adding a second shader language/toolchain buys nothing.
Transferable discipline (bucket 1):

- **P1 — Reflection-checked constants.** Our harness hand-mirrors
  push-constant layouts between GDScript and GLSL, and `tork_hiz` /
  `tork_gpu` mirror them in Rust. Borealis checks the CPU struct
  against shader reflection automatically. Our equivalent: a single
  source of truth for each pass's constants (name, type, offset)
  generated or asserted in tests, so a layout drift fails a test
  instead of corrupting a dispatch. This is the cheapest
  correctness win in this document.
- **P2 — Combo discipline.** Where a shader has modes (e.g. Hi-Z
  level 0 reverse-Z conversion vs later levels), prefer a compile-
  time variant or a clearly named mode constant over a float flag
  branched per texel. Our `reverse_z` push constant is the small
  version of this; keep modes enumerated and counted.
- **P2 — Prewarm with reasons.** `tork_gpu` already emits a PSO
  prewarm plan; add Borealis's habit of recording *why* a pipeline
  compiled at runtime (not in plan / stale / new combo) so hitches
  are attributable.
- **Not take:** material/surface system, legacy conversion, shader
  archives. Godot owns materials; we have no legacy corpus.

## Clustered lighting

- CPU packs lights/probes/decals; GPU bins them into a cluster grid
  (`Pipeline/Features/LightBinnerFeature.cs`,
  `game/core/shaders/passes/lighting/clustered_light_culling_cs.shader`):
  **24×16×48 clusters**, logarithmic Z slices between near/far, up to
  2,048 lights / 256 envmaps per view, ≤64 lights and ≤32 envmaps
  per cluster (capacities rounded up to powers of two from actual
  counts so index lists rarely resize). One compute dispatch over
  the grid; each group stages candidates for 4×4×4 clusters and
  walks a candidate mask from the lowest bit so per-cluster light
  indices stay sorted for the pixel shader's scalarised loop.
  Cluster space is an orthonormal camera basis, making cluster boxes
  axis-aligned and sphere-box tests exact at corners.
- Priority order is explicit: priority-sorted dynamic lights first,
  then indexed baked lights; overflow lights past the cap light
  nothing this frame and are kept for inspector reports. Shadow
  indices are assigned before upload; barriers bracket the binning
  dispatch with exact stage/access masks.

**For us:** bucket 3. Godot Forward+ already does clustered
lighting; a second binner in a compositor effect cannot feed Godot's
shading. The only transferable notes: logarithmic Z slicing and
power-of-two capacity sizing are the right defaults if a future
custom lighting pass (e.g. in `tork_gi`) ever bins lights itself
(P3, design note only). Do not build clustered lighting.

## Diagnostics as a feature, not an afterthought

Every subsystem above ships with counters, a debug view, and a kill
switch, and the counts drive behaviour (Hi-Z adaptivity, fallback
reasons, visibility-memory growths, runtime-compile reasons).
Readbacks are throttled and ring-buffered to avoid stalls. The lab
(`BorealisLab`) has a preset per feature and golden-image tests; the
README warns that a passing comparison can mean both sides drew
nothing — turn the feature off once to check the test notices.

**For us: P0.** Our harness has no stats surface. Before adding
algorithms, add: per-pass dispatch counts and timings (as far as
Godot exposes them), Hi-Z occluded/visible/untested counts from a
stats buffer read back every N frames, fallback/skip reasons, and a
debug view mode (pyramid level / cull decision colours) in the demo
project. And adopt the golden-test warning literally: our first
device run must include a feature-off capture proving the test can
fail.

## Priority list for TorkEngine

### P0 — do next (bucket 1, no new Godot hooks needed)

1. **Device verification of what exists** (precondition for
   everything): run `gpu/` harness + `tork_hiz`/`tork_gpu` mirrors
   on a real device (phone/Kaggle), feature-on vs feature-off
   captures, diff pyramid texels against the CPU reference.
   Borealis's whole structure exists to make this loop cheap; ours
   is currently open.
2. **Stats + debug view + skip reasons** in the harness (occluded /
   visible / untested, readback throttled), per Diagnostics above.
3. **Adaptive Hi-Z state machine** in `tork_hiz` (pay threshold,
   test-frame interval, minimum instance count), CPU-tested, then
   wired to the stats from (2).
4. **Three-way cull outcome** (hidden / visible / untested) in
   `tork_hiz::projection`, replacing the boolean, with untested
   counted — conservatism unchanged.

### P1 — soon after (bucket 1)

5. **Reflection-checked pass constants**: single source of truth for
   push-constant layouts across Rust/GDScript/GLSL, asserted in
   tests.
6. **Dual indirect layouts** in `tork_hiz::indirect`: compacted +
   count, and zero-instance-count fallback; plus eligibility +
   counted fallback per harness pass.
7. **Rect padding (1 px) + relative depth margin** in CPU reference
   and Hi-Z/cull shaders together.
8. **`tork_gpu`: `Untracked` safe default + dead-pass elimination**
   (reported), keeping precise declarations as opt-in optimisation.
9. **Design notes recorded** (no code): quarter-res conservative
   chain rule; provoking-vertex ID scheme + corner-order
   preservation; clustered-lighting defaults for any future custom
   pass.

### P2 — later / gated

10. Single-dispatch SPD-style pyramid build (after P0-1 proves the
    chained build correct; keep CPU diff).
11. Reverse-Z end-to-end in `tork_hiz` (min reduction, flipped
    comparisons) as a separately tested change.
12. CPU-reference mark/compact over packed vis IDs with
    whole-fragment fallback and culled-share threshold (bucket 2
    readiness).
13. `tork_gpu` closed resource vocabulary for the standard frame;
    prewarm runtime-compile reasons; harness no-steady-state-
    allocation assertion; budgeted uploads if per-frame instance
    upload arrives.

### P3 — only if the host/geometry pipeline changes

14. Meshlet ranges in cooked geometry (import-time, box bounds,
    cache, whole-range fallback). No runtime meshlet system, no
    mesh shaders.
15. Early/late/final occlusion phases and visibility-driven forward
    **iff** Godot exposes a pre-opaque/prepass hook with an ID
    target and indirect-count draws — verify the hook on device
    first; do not design against assumed APIs.

### Explicitly not taking

- Own Vulkan device / renderer replacement; resident scene mirror;
  GPU-driven material buckets and generated shader variants.
- Slang toolchain, surface/material system, legacy shader
  conversion, shader archives.
- Clustered lighting binner (Godot Forward+ owns it).
- Async-compute overlap and parallel draw recording (no second
  queue / no draw submission to parallelise in a compositor).
- Mesh-shader (task/mesh) path; normal-cone meshlet culling
  (Borealis rejects it too).
- Normals/motion-from-IDs; shadow cache/receiver-mask machinery;
  texture streaming; upscalers — all depend on owning passes Godot
  owns for us. (Our FSR-default upscale stance is unchanged.)

## Where things were read (index)

Renderer core: `engine/Borealis/README.md`, `RenderHost.cs`,
`Culling/{SpatialTree,SizeCull,OcclusionCuller,OcclusionDepth,
OcclusionHistory,OcclusionOptions}.cs`,
`Pipeline/{RenderSystem.cs,RenderSystem.Layers.cs,RenderSystem.Culling.cs,
FrameRecorder.cs,FrameRecorder.Schedule.cs,FrameResources.cs}`,
`Pipeline/Layers/{RenderLayer,OcclusionCullLayer,DepthChainLayer,
DepthPrepassLayer,IdsNormalsLayer,IdsViewLayer}.cs`,
`Pipeline/Features/{LightBinnerFeature,MeshRenderFeature.GpuDrivenLists,
AggregateRenderFeature.Resident}.cs`,
`World/Objects/AggregateObject.cs`.

Backend: `engine/Borealis.Backend/{BackendDevice.cs (feature
switches/defaults),BackendContext.GpuDriven.cs,
BackendContext.ResidentCull.cs,GpuDrivenPlan.cs,GpuDrivenTables.cs,
GpuDrivenRecordMemo.cs,VisibilityFigure.cs}`,
`Meshlets/{MeshletBuilder,MeshletSet,MeshletStore}.cs`,
`PassModules.cs`, `OfflineShaders.cs`.

Vulkan/threading: `engine/Borealis.Vulkan/{Device.cs,
Device.Submit.cs,Device.Workers.cs}`.

Shaders: `game/core/shaders/passes/frame/{occlusion_cull_cs,
downsample_spd}.shader`,
`game/core/shaders/passes/gpu_driven/{borealis_hiz_cs,
borealis_gpu_driven_ids,borealis_gpu_driven_mark_cs,
borealis_gpu_driven_compact_cs,borealis_gpu_driven_cull_cs,
borealis_resident_cull_cs,borealis_meshlet_cull_cs,
borealis_meshlet_ids,borealis_ids_normals_cs,
borealis_ids_view_cs,borealis_instance_cull_cs}.shader`,
`game/core/shaders/passes/lighting/clustered_light_culling_cs.shader`.

Slang: `engine/Borealis.Slang/{Passes/PassModule.cs,
Cache/CompileCache.cs,Compiler/RuntimeCompile.cs}`,
`engine/Borealis.ShaderRuntime/PrecompiledShaderArchive.cs`.

Ours, for the mapping: `modules/tork_hiz/{README.md,src/*.rs}`,
`modules/tork_gpu/{README.md,src/*.rs}`,
`gpu/{README.md,tork_gpu_harness.gd,shaders/hiz_downsample.glsl}`,
`docs/sbox-study.md`.
