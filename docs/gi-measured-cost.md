# Measured GI cost

How TorkEngine measures what each GI tier actually costs, how
those numbers calibrate tier selection, and what they do not
prove. The planning model (`tork_gpu::estimate_gi_cost`) still
exists for devices and scenes that have never been measured;
measured data supersedes it only with its provenance attached.

## What is measured

The RenderingDevice harness (`gpu/tork_gpu_harness.gd`) brackets
exactly the GI pass segment — screen-space gather, SSGI ray
march/denoise, cascade voxelise/classify/trace/sample, or the
brixel inject/cache/probe/resolve chain — with
`capture_timestamp("tork_gi_begin")` /
`capture_timestamp("tork_gi_end")` markers when
`measure_gi_cost` is enabled. The compute list splits at the
segment boundary so markers never sit inside a list; step order
and barrier placement are unchanged.

- GPU delta is the segment's GPU time (RenderingDevice GPU
  timestamps are nanoseconds; CPU timestamps are microseconds).
- CPU delta is the submission time for the same segment.
- Whole-frame time is never used as a GI cost: the rest of the
  frame is not GI's to spend, and the runtime switcher checks
  the GI budget separately from the frame budget.

## Methodology

1. **Warmup discard.** The first samples after a mode switch
   (default 3) are discarded and counted: pipeline compilation
   and cache fill are not steady-state cost.
2. **Sample floor.** A mode needs at least 15 usable samples
   (configurable) before it may calibrate anything. Modes
   under the floor are listed as insufficient; the planning
   estimate stands for them, labelled `planning_estimate`.
3. **Robust summaries.** Median and nearest-rank p95, plus
   min/max/mean/stddev. Frame-time distributions are skewed;
   the median is what budgets compare against, p95 is the
   hitch risk. Non-finite and negative samples are rejected
   and counted, never averaged in.
4. **Scene identity.** Every table records internal resolution,
   allocated bricks and triangle count. A cost is `measured`
   only at that exact scene; at another scene it is
   `calibrated` — the planning estimate scaled by the device's
   measured factor (median / planning estimate at the measured
   scene) — with a confidence that decays with sample count,
   spread and scene transfer.
5. **Provenance.** Every table carries `provenance` and the
   adapter name. `lavapipe_ci` and `cpu_reference` numbers prove
   the measurement path and relative ordering; they must never
   calibrate a shipping budget. Only `real_gpu` tables may.
   Provenance is derived from the adapter name in the harness
   (`llvmpipe`/`lavapipe`/`swiftshader` → `lavapipe_ci`), so a
   CI table cannot be relabelled by accident.

## The document

One JSON document, three consumers — the harness prints it
(`GI_COST_JSON {...}`), the editor Render dock records it
(`gi.measured_table`), and `tork_gpu::gi_cost` parses it:

```json
{"kind":"tork_gi_cost","version":1,"provenance":"lavapipe_ci",
 "adapter":"llvmpipe (LLVM 20.1.2, 256 bits)",
 "width":640,"height":360,"allocated_bricks":1520,
 "triangle_count":48,"warmup_discarded":18,
 "modes":{"screen_space":{"samples":21,"median_ms":6.736,
   "p95_ms":60.668,"min_ms":3.838,"max_ms":72.453,
   "mean_ms":17.342,"stddev_ms":21.553,"cpu_median_ms":0.003},
  "...":"..."}}
```

The example values above are a real lavapipe run at 640x360:
CPU Vulkan, so the absolute numbers (cascade near a second per
frame) say nothing about a GPU — they prove every mode is
sampled, ordered and summarised, which is what CI asserts
(samples ≥ 10 per mode, median > 0, p95 ≥ median, combined
modes costlier than screen-space, provenance `lavapipe_ci`).

Report a document with:

```sh
grep GI_COST_JSON lavapipe.log | \
  cargo run --manifest-path modules/tork_gpu/Cargo.toml \
    --example gi_cost_report
```

## How selection uses it

- `select_gi_tier_measured` runs the identical cap order as
  planning selection (hard caps, VRAM gate, budget, honoured
  override) with measured/calibrated milliseconds in the
  budget comparison, and returns the chosen mode's cost with
  source and confidence for debug overlays. The debug line
  appends `measured_ms=` and `cost_source=`.
- `GiTierSwitcher` accepts a GI-segment budget plus predicted
  per-mode costs (`apply_measured_table`). A GI segment over
  its own budget demotes even when the whole frame fits;
  promotion into a rung whose predicted measured cost exceeds
  the GI budget is blocked until the prediction or budget
  changes, however much frame headroom exists.
- The editor Render dock exposes cost source, GI budget,
  sample floor and the recorded table, validates the document,
  and warns when provenance cannot calibrate a shipping
  budget or a mode is under the sample floor.

## Far-impostor submission

The same honesty rules apply to the impostor path
(`tork_crowdvat::impostor_submit` + `gpu/tork_impostor_submit.gd`):
the LOD cut, tile selection, batching, instance cap and
accounting are CPU-verified and asserted in the lavapipe
self-test (bake → cut → MultiMesh node, plus a 24-tree demo
ring drawn through the billboard shader). Draw-call and
frame-time cost on a real GPU remains unmeasured until it runs
on one; instance/atlas byte figures are contract arithmetic,
not allocation readbacks.

## Limits

- No real-GPU GI cost table exists yet. Until one is recorded
  on a device, tier budgets are planning estimates corrected
  by frame-time switching, and no tier is claimed
  device-proven.
- Timestamp capture is a profiling mode: it splits the compute
  list and is off by default.
- Calibration transfers a per-mode device factor, not a
  physical model; a scene whose brick/triangle mix differs
  sharply from the measured scene carries lower confidence
  for a reason.
