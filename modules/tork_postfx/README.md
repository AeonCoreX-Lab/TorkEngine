# tork_postfx — post-processing (Rust)

CPU reference and planning layer for three TorkEngine compositor
effects. One renderer rule: the GPU passes will run on Godot's
RenderingDevice (Vulkan); there is no second renderer path.

Zero dependencies. Modules:

- `contact_shadow` — screen-space contact shadows. Parameters
  (march distance, steps, thickness window, intensity, bias) with
  total validation, plus a CPU reference over a linear-depth
  buffer: reconstruct each pixel's view-space point, march toward
  the light, and report occlusion in [0, 1] with distance falloff.
  Background depth (infinity/non-positive) never occludes; rays
  that leave the screen or pass behind the camera stop lit.
- `cas` — Contrast Adaptive Sharpening, AMD's FidelityFX CAS
  algorithm (published, MIT) reimplemented in own Rust as a CPU
  reference over RGB float images. The 3x3 neighbourhood sets a
  per-channel adaptive weight (`peak = -1 / lerp(8, 5, sharpness)`);
  flat areas and linear ramps pass through unchanged, step edges
  gain contrast without leaving [0, 1]. Non-finite input pixels are
  treated as 0 instead of poisoning neighbours.
- `ssgi` — screen-space global illumination contract: parameters
  (radius, rays/pixel, steps/ray, thickness, intensity, temporal
  weight, denoise radius, half-resolution toggle) with total
  validation, a `repr(C)` push-constant block, workgroup counts
  (8x8), trace-size and total-ray cost math, and one-frame history
  reset semantics.

## Honest limits

- **No GPU pass in this crate, and no GPU run is claimed.** Contact
  shadows and CAS are CPU references the queued RenderingDevice
  compute passes will be diffed against. SSGI has no solver at all
  yet — only the validated parameter/descriptor contract; the ray
  march, temporal accumulation and denoising are queued renderer
  work.
- Screen-space effects only see on-screen geometry. Contact
  shadows leak when the occluder is off-screen or behind the
  camera, and the thickness window trades light leaks against
  false shadows from geometry behind the ray. SSGI inherits the
  same class of limits once implemented.
- The contact-shadow reference samples depth with nearest texel and
  fixed steps; the GPU version will want jittered steps and
  half-resolution tracing to hide banding. CPU cost is
  O(pixels x steps) — a reference and editor-preview tool, not a
  per-frame full-res path.
- CAS operates on display-referred [0, 1] values as AMD specifies;
  it is not a substitute for proper temporal upscaling (see
  `tork_upscale`) and will sharpen noise if applied after a noisy
  pass without denoising.
