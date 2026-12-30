# tork_scalability — quality scalability (Rust)

Starting-tier selection and runtime quality control. Zero
dependencies, no OS/device queries, no clocks: the platform layer
fills the probe and feeds frame times in.

Modules:

- `probe` — `HardwareProbe` (VRAM, RAM, cores, threads, GPU class)
  reduced to a documented heuristic score: GPU class base
  (Integrated 10 … Enthusiast 105) + VRAM (2/GiB, cap 16) + cores
  (cap 8) + RAM (0.25/GiB, cap 4). Unknown fields score 0, so an
  unidentified machine starts low and earns its way up.
  `effective_vram_mb` treats integrated GPUs as a quarter of
  system RAM.
- `tier` — Low/Medium/High/Ultra with score thresholds
  (35/65/95) **and** VRAM gates (2/4/8 GiB): a fast GPU with
  little VRAM is capped by memory, not compute. `TierSelector`
  adds hysteresis for re-evaluation (driver update, eGPU): score
  moves need to clear the threshold by a margin, VRAM-gate
  failures drop immediately.
- `settings` — per-tier matrix: shadow resolution/cascades, LOD
  bias, FSR mode (names mirror `tork_upscale`, no dependency),
  texture budget, anisotropy, view-distance and particle scales,
  screen-space effects toggle. Monotone across tiers and texture
  budgets fit inside the VRAM gates — both asserted by tests.
  `relative_cost` gives a rough Low=1.0 cost ratio for budget UIs.
- `controller` — runtime FPS-driven adjustment over EMA-smoothed
  frame times. Asymmetric by design: downgrade after 45
  consecutive over-budget frames, upgrade only after 600 frames
  with real headroom (<70% of budget), 180-frame cooldown after
  every change, hard min/max tier bounds so a pinned tier is
  respected. Non-finite samples are rejected and counted.

## Honest limits

- **The score is a heuristic, not a benchmark.** GPU class is a
  coarse bucket the platform layer assigns; two cards in one class
  can differ 2x. The runtime controller exists precisely to
  correct the starting guess from measured frame times.
- **No probing in this crate.** Reading adapter info, VRAM and CPU
  counts from Godot/OS is platform wiring; a wrong probe gives a
  wrong starting tier (bounded by the controller and user bounds).
- The controller reacts to frame time only: no GPU/CPU split, no
  per-scene presets, no thermal/battery awareness. A CPU-bound
  scene will step graphics tiers down without fixing the real
  bottleneck — mitigated, not solved, by the tier floor.
- Settings values are starting points for a game to override; the
  monotone shape and VRAM fit are the contract, not the numbers.
- Tier changes are reported, not applied: applying them (shadow
  map realloc, FSR mode switch, texture budget) is renderer
  wiring and can hitch; the cooldown assumes the caller applies
  changes at a safe point.

## Rendering-quality layer

Added from a public Unity/Unreal documentation study (ideas only,
own implementation; see `docs/unity-unreal-graphics-study.md`):

- `exposure` — ACES filmic tone mapping plus histogram-based
  auto-exposure (eye adaptation): trimmed log-average metering so
  glare outliers do not drive exposure, a 99th-percentile
  highlight guard, asymmetric adaptation speeds (fast down to
  bright scenes, slow up into shade), first-frame snap.
- `shadow_cascade` — practical-split (log/uniform blend) cascade
  placement, texel-grid snapping of cascade centres so shadow
  edges stop swimming under camera motion, cross-fade bands, and
  slope/texel-scaled depth bias + normal offset.
- `frame_budget` — per-pass frame budget governor: pass budget
  shares, bottleneck detection, thermal-state budget factors
  (Nominal/Warm/Hot/Critical), degrade actions ordered by visual
  impact per millisecond saved (dynamic resolution first, frame
  rate cap last), and a dynamic-resolution controller with a
  dead band.
- `light_cluster` — clustered (Forward+-style) light culling:
  tile grid with exponential depth slices, sphere/AABB assignment,
  per-cluster caps with shadow-caster preference on overflow.

Honest limits: these are CPU reference implementations with unit
tests (24 tests + doctest in this crate). GPU histogram build,
shadow-map rendering with the snapped cascades, pass-timing
collection from RenderingDevice, thermal-state providers and the
cluster buffer upload are renderer/platform wiring — not yet
wired, and no phone FPS or visual claim is made for this layer
until that wiring is measured on device.
