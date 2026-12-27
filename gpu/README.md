# gpu/ — Godot-side GPU wiring harness

The executor half of TorkEngine's GPU wiring layer. The Rust crate
`modules/tork_gpu` plans the frame (pass graph, barriers,
lifetimes, dispatch sizing, PSO prewarm plan); this folder runs a
pass list on Godot's RenderingDevice — TorkEngine's one renderer —
through a `CompositorEffect`.

## Contents

- `tork_gpu_harness.gd` — `TorkGpuHarness`, a `CompositorEffect`
  (post-opaque callback, resolved depth access) that builds a
  pass list each frame and executes it in one compute list,
  placing `compute_list_add_barrier` exactly where the frame
  graph puts barrier steps. Workgroup counts use the same
  ceiling division as `tork_gpu::dispatch_groups`.
- `shaders/hiz_downsample.glsl` — Hi-Z depth-pyramid level build
  (mirrors `tork_hiz`): 2x2 max reduction in the tork_hiz depth
  convention (0 = near, 1 = far); level 0 converts Godot's
  reverse-Z depth. The harness chains levels down to 1x1 with a
  barrier between levels. Levels are readable via
  `get_hiz_texture(level)`.
- `shaders/foliage_bend.glsl` — foliage bend-field update
  (mirrors `tork_foliage`): persistent per-cell displacement +
  spring velocity, up to 8 interactors with radial falloff,
  damped-spring recovery. Buffer exposed via `get_bend_buffer()`.
- `shaders/particle_integrate.glsl` — GPU particle integration
  (mirrors `tork_particle`): gravity/drag, sway sampled from the
  foliage bend field (hence the barrier before it), deterministic
  hash respawn. Buffer exposed via `get_particle_buffer()`.
- `project.godot`, `main.tscn`, `main.gd` — minimal demo project
  (Forward+): ground, boxes for depth structure, an interactor
  circling through the bend field. Particles/bend live in GPU
  buffers and are not drawn by the demo yet.

Shaders use Godot's `#[compute]` import marker convention, as in
`examples/fsr_compositor`; the harness strips the marker and
compiles through `shader_compile_spirv_from_source` at runtime,
so the same files work copied into a game project (adjust the
exported `shader_dir`).

All standard-frame passes are now wired (2026-12-27): ocean FFT
(evolve/IFFT/assemble), deform stamps, GI interval gather, postfx
(GI composite + CAS + contact darkening) and the FSR reactive-mask
+ sharpen pass join Hi-Z/foliage/particles in one pass list.
New passes are runtime toggles, off by default. See
`docs/gpu-wiring.md` for sources and honest limits. FSR is the default upscale backend; XeSS is opt-in
only and is never configured here. Physics defaults to Jolt;
there is no FleX pass.

## Verification

- The three shaders compile to SPIR-V with `glslang -V -S comp`
  (foliage 5328 B, particle 8600 B, Hi-Z 3792 B). The Hi-Z shader
  uses `texelFetch` on a samplerless `texture2D`, the same
  pattern as `examples/fsr_compositor`: Godot's shader compiler
  supplies `GL_EXT_samplerless_texture_functions`, so the
  standalone glslang check injected that extension line into the
  check copy only; the shipped shader is unchanged.
- The frame-graph logic the harness mirrors is CPU-verified by
  `cargo test` in `modules/tork_gpu` (20 tests + 1 doctest).

## Honest limits

- **No GPU dispatch has run yet.** The development VM has no GPU,
  so the harness and shaders are compile-verified only. Actual
  dispatch on a real device (phone/Kaggle) — including visual
  confirmation that the pyramid, bend field and particles behave
  as the CPU references say — is queued. Do not claim a GPU run
  until then.
- The GDScript harness is wiring code per TorkEngine rules; the
  canonical pass logic lives in the Rust modules and `tork_gpu`.
- One compute list, full barriers, no async compute — matching
  the graph's single-queue model.
- Buffer/texture recreation is handled for render-size and depth
  RID changes; changing particle count or foliage grid at runtime
  after the first frame is not (set them before the effect runs).
