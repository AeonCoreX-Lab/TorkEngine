# tork_gpu — GPU wiring layer

Own Rust implementation, zero dependencies. TorkEngine has exactly
one renderer: Godot's RenderingDevice (Vulkan). The engine modules
(`tork_hiz`, `tork_postfx`, `tork_upscale`, `tork_ocean`,
`tork_particle`, `tork_foliage`, `tork_deform`, `tork_gi`) define
CPU reference logic and pass contracts; this crate wires those
passes into one frame graph that the Godot-side harness in `gpu/`
(at the repository root) executes.

## What it does

- **Render pass graph** (`graph.rs`): declare named resources
  (transient or imported/persistent) and passes with explicit
  read/write/read-write uses; compile to a schedule. Explicit
  `depends_on` edges reorder passes; cycles are a typed error.
- **Automatic barrier insertion**: read-after-write,
  write-after-write and write-after-read hazards between dependent
  dispatches become barrier steps in the schedule (the harness's
  `compute_list_add_barrier` points). Read-after-read needs none.
  With `CompileOptions { auto_barriers: false }` any hazard is a
  `GraphError::HazardWithoutBarrier` instead, for auditing
  hand-synchronised schedules.
- **Resource lifetimes**: first/last scheduled use per resource,
  plus greedy transient aliasing — transients with disjoint
  lifetimes share a backing-allocation slot, and
  `aliased_transient_bytes()` reports the peak the harness must
  reserve. Imported resources are never aliased.
- **Dispatch sizing** (`pass.rs`): workgroup counts by ceiling
  division per axis, exactly the triple handed to
  `compute_list_dispatch`.
- **PSO prewarm plan**: every pass's pipeline, priority-ordered
  (critical first, schedule order breaks ties), with compile-cost
  estimates and a hard-limit budget filter. Integration point:
  feed entries to `tork_pso`'s `PrewarmQueue` during loading;
  `PrewarmPriority` mirrors `tork_pso::Priority` by discriminant
  so this crate needs no dependency on it.
- **Standard Tork frame preset** (`preset.rs`): pass descriptors
  mirroring the existing modules in frame order — ocean FFT
  (`tork_ocean`), deform (`tork_deform`), foliage bend
  (`tork_foliage`), particle integrate (`tork_particle`), GI
  (`tork_gi`/`tork_postfx`; legacy screen-space gather,
  world-space cascade GI, two-level radiance-cache (brixel)
  GI, SSGI, or combined world+SSGI via `GiMode` tiers), Hi-Z build (`tork_hiz`), postfx
  (`tork_postfx`), FSR upscale (`tork_upscale`). Every stage can
  be disabled and the graph re-wires around it. FSR is the
  default upscale backend; XeSS is opt-in only
  (`UpscaleBackend::XeSsOptIn`) and never appears by default, and
  there is no FleX pass (physics defaults to Jolt; FleX is never
  a default).

- **Runtime GI tier choice** (`gi_tier.rs`): the scalability
  ladder over `GiMode` — Low (screen-space gather, the
  standardised default), Medium (SSGI), High (world GI: cascade
  or brixel by project preference), Ultra (world + SSGI).
  `select_gi_tier` is a pure function of requested tier, user
  override, device caps (world-GI support, VRAM gate, mobile),
  scene size and frame budget; hard caps beat even a user
  override, the budget caps everything except an override
  (honoured and flagged `over_budget`), and every cap that
  changed the answer is recorded as a downgrade reason.
  `estimate_gi_cost` gives deterministic planning cost (relative
  units, estimated ms against a stated reference, memory, pass
  count — pass counts test-asserted against the preset graph).
  `GiTierSwitcher` promotes/demotes from measured frame times
  with asymmetric hysteresis and a minimum dwell, applying
  switches only when polled at a frame boundary.
  `GiDebugSnapshot::to_debug_line` is the stable debug contract
  (`gi frame=N mode=... tier=... downgrades=...
  measured_ms=... cost_source=...`).
- **Measured GI cost** (`gi_cost.rs`, methodology in
  `docs/gi-measured-cost.md`): timestamp samples around the GI
  segment (harness `measure_gi_cost`) summarised as median/p95
  with warmup discard and a sample floor, provenance-labelled
  (`lavapipe_ci` never calibrates a shipping budget; only
  `real_gpu` may), serialised as the `tork_gi_cost` JSON
  document the harness prints and the editor records.
  `select_gi_tier_measured` budgets on measured/calibrated ms;
  the switcher demotes on GI-budget breach and gates promotion
  on the next rung's predicted measured cost.

Validation errors are typed (`error.rs`): duplicate names,
undeclared resources, unknown dependencies, conflicting uses,
invalid workgroups, empty dispatches, dependency cycles,
uninitialized transient reads, and hazards without barriers.

## Verification

`cargo test` — 43 integration tests plus 1 doctest cover dispatch
sizing, scheduling/reordering, all three hazard kinds, barrier
placement in the step list, lifetimes, aliasing (disjoint share,
overlapping don't), every validation error, the preset wiring
order and module mapping, cascade voxelise/classify/top-down
merge/sample wiring, brixel two-level cache pipeline wiring
and barriers, SSGI and combined-mode barriers,
default-backend rules (no XeSS/FleX),
stage-disable rewiring, the prewarm plan ordering/budget, and
the GI tier contract (ladder mapping, hard-cap/budget/override
selection, VRAM gates, cost monotonicity and pass-count
agreement with the preset, switcher hysteresis/dwell/bounds,
debug-line stability, and the measured-cost contract (robust
summaries, sample floor, calibration transfer, JSON
round-trip, measured budget selection, switcher GI-budget
gates). The lavapipe self-test measures all six modes in CI
(samples, ordering and provenance asserted; absolute values
are CPU-Vulkan numbers, not device performance).

## Honest limits

- The graph logic is CPU-verified. Harness shaders compile to
  SPIR-V and the full pass list dispatches on Mesa lavapipe
  (CPU Vulkan) in CI with lit GI readback assertions for both
  world tiers; that is not a real-GPU visual or performance
  proof. Cascade/brixel/SSGI still need device
  visual/performance verification.
- Single-queue model: one compute list, full barriers. No
  async-compute overlap, no per-resource layout/state tracking
  beyond hazard kind, no split barriers.
- Aliasing is interval-based slot assignment, not a real
  allocator: no size-class reuse policy, fragmentation handling,
  or format-compatibility checks between slot members.
- The preset's standard passes have matching shaders in `gpu/`;
  the graph remains a planning layer, while resource creation and
  dispatch live in the Godot harness.
- Compile-cost estimates in the prewarm plan are placeholders
  until measured on device.
- GI tier costs are planning estimates until a measured table
  is recorded; the measurement path is proven on lavapipe in
  CI, but no real-GPU cost table exists yet, so no tier's cost
  is claimed device-proven. Applying a switch (graph
  rebuild, buffer realloc) is the caller's frame-boundary work
  and can hitch; the dwell assumes it happens at a safe point.
