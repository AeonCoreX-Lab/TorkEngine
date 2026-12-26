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
