# GPU wiring — production depth (2026-12-27)

One renderer: Godot's RenderingDevice. Every standard-frame pass
now has a real compute shader + CompositorEffect dispatch in
`gpu/tork_gpu_harness.gd`, mirroring the Rust frame graph in
`modules/tork_gpu` (pass order, barriers, ceiling-division groups).

## Wired passes

| Pass | Module | Shader | Default |
|---|---|---|---|
| ocean_evolve/ifft/assemble | tork_ocean | Tessendorf FFT, 8 dispatches | off (runtime toggle) |
| deform_stamp | tork_deform | RG32F stamp queue API | off |
| foliage_bend | tork_foliage | bend field | on |
| particle_integrate | tork_particle | GPU particles | on |
| gi_update | tork_gi | screen-space interval gather, half-res | off |
| hiz_downsample | tork_hiz | depth pyramid to 1x1 | on |
| postfx + blit | tork_postfx | GI composite + CAS + contact darkening | off |
| upscale_fsr + blit | tork_upscale | reactive mask + RCAS-style sharpen | off |

FSR is the default upscale backend; XeSS is opt-in only and never
configured here. Physics defaults to Jolt; no FleX pass exists.

## Sources (ideas, own implementation, no code copied)

- Godot docs, "Using compute shaders" and CompositorEffect /
  RenderingDevice class reference — dispatch, uniform sets,
  resolved color/depth, motion vectors:
  https://docs.godotengine.org/en/stable/tutorials/shaders/compute_shaders.html
  https://docs.godotengine.org/en/4.4/classes/class_renderingdevice.html
- J. Tessendorf, "Simulating Ocean Water", SIGGRAPH 2001 course
  notes — Phillips spectrum + IFFT ocean.
- A. Sannikov, "Radiance Cascades: A Novel Approach to
  Calculating Global Illumination", 2023 — near/far interval
  decomposition behind gi_update's ring gather:
  https://github.com/Raikiri/RadianceCascadesPaper/raw/refs/heads/main/out_latexmk2/RadianceCascades.pdf
- AMD FidelityFX CAS/FSR documentation — contrast-adaptive
  sharpening idea; shader here is an own RCAS-style implementation,
  not AMD code. The FSR 3.1 SDK temporal dispatch itself is
  proven on Mesa lavapipe (CPU Vulkan) in the `native-fsr`
  workflow — component + Vulkan backend source-built, shader
  blobs from TorkEngine's own generator
  (`modules/tork_upscale/native/gen_fsr_blobs.py`), two-frame
  dispatch + readback. Wiring it into this harness still needs
  native Vulkan handles from RenderingDevice
  (GDExtension/upstream patch), and lavapipe is not a real-GPU
  visual or performance proof.

## Verification

- `.github/workflows/gpu-shaders.yml`: every `gpu/shaders/*.glsl`
  compiles to SPIR-V with glslangValidator; harness wiring
  assertions; Godot 4.8 headless import parse-check.
- `cargo test` in `modules/tork_gpu` covers frame-graph logic.

## Honest limits

- **No real-GPU dispatch verified yet** (dev VM and CI runners
  have no GPU). Compile + wiring proven; visual/device proof
  needs phone/Kaggle run. Do not claim GPU-run until then.
- gi_update is the screen-space stage, not the full 3D cascade /
  brick solver of tork_gi's CPU reference.
- Ocean displacement/normal textures are exposed for material
  sampling; the demo does not draw an ocean surface yet.
- Particles/bend/deform buffers exposed; render-side instancing
  in the demo is queued.
