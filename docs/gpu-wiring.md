# GPU wiring — production depth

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
 dispatch + readback. It is wired into this harness through a patch-layer driver
 callback that exposes the frame graph's native command buffer
 (`patches/0002-fsr-command-buffer.patch`); dispatch is proven
 on lavapipe, which is not a real-GPU visual or performance
 proof for the SDK path.

## Verification

- `.github/workflows/gpu-shaders.yml`: every `gpu/shaders/*.glsl`
 compiles to SPIR-V with glslangValidator; harness wiring
 assertions; Godot 4.8 headless import parse-check.
- `cargo test` in `modules/tork_gpu` covers frame-graph logic.
- **Real-device proof:** `examples/gpu_phone_test` runs this pass
 set on a Redmi 15C through Godot's Mobile renderer (Forward
 Mobile, Vulkan RenderingDevice; desktop keeps Forward+ for
 comparison). After scalability-tier tuning — render scale,
 shadow cascade/atlas sizing, reduced simulation fields,
 half-rate simulation passes, motion-vector buffer only when FSR
 needs it — the scene holds **60 FPS on the mobile and balanced
 tiers** and **31 FPS on the all-on stress tier** in device
 playtesting, with box collision and orb collection working.
 The FSR shader pass runs only on the all-on tier; the
 mobile/balanced tiers use post-effect sharpening instead, so
 their 60 FPS is not an FSR result. Earlier all-on
 desktop-sized settings ran at 8–9 FPS on the same phone; the
 tiers, not a capability change, closed the gap.

## Honest limits

- The 60/31 FPS figures are this test scene on one budget phone,
 not a guarantee for arbitrary games or devices. The all-on tier
 remains a stress setting.
- The FSR 3.1 SDK temporal dispatch is proven in-engine on Mesa
 lavapipe (CPU Vulkan), not yet on a real GPU; the phone result
 exercises the shader upscale pass only on the all-on tier.
- gi_update is the screen-space stage, not the full 3D cascade /
 brick solver of tork_gi's CPU reference.
- Ocean displacement/normal textures are exposed for material
 sampling; the demo does not draw an ocean surface yet.
- Particles/bend/deform buffers exposed; render-side instancing
 in the demo is queued.
