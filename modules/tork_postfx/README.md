# tork_postfx — post-processing (Rust)

CPU references, planning contracts and GPU dispatch layouts for
three TorkEngine compositor effects. One renderer rule: GPU
passes run on Godot's RenderingDevice (Vulkan); there is no
second renderer path.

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
  validation, workgroup counts (8x8), trace-size and total-ray
  cost math, and one-frame history reset semantics.
- `ssgi_solver` — the real CPU SSGI solver: cosine-weighted
  hemisphere rays, world-space marching projected into the depth
  buffer, thickness-window hits, temporal accumulation with
  depth-disocclusion rejection, and bilateral denoise.
- `mlab` + `mlab_gpu` — moment-based order-independent
  transparency (optional tier, off by default; sorted alpha
  is the baseline): absorbance power moments + quadrature
  reconstruction on CPU, and the dispatch contract for
  `gpu/shaders/mlab_oit.glsl` (clear/accumulate/resolve/
  composite over registered screen-space fragments,
  fixed-point int32 atomics, tier fragment caps).
- `ssgi_gpu` — the GPU plan/layout contract for
  `gpu/shaders/ssgi_raymarch.glsl` and `ssgi_denoise.glsl`:
  camera UBO, exact push-constant blocks, trace size, dispatch
  groups and history sizing. The ray-march shader mirrors the
  CPU hemisphere/thickness/temporal model; denoise is bilateral
  and can add cascade GI for the combined mode.

## Honest limits

- Contact shadows and CAS remain CPU references for their
  RenderingDevice composite/sharpen stages. SSGI has both the CPU
  solver above and wired ray-march/temporal/denoise compute
  shaders. Their current proof level is SPIR-V compilation plus
  Mesa lavapipe dispatch/readback in CI, not real-GPU visual
  quality or performance; see `docs/gpu-wiring.md`.
- Screen-space effects only see on-screen geometry. Contact
  shadows leak when the occluder is off-screen or behind the
  camera, and the thickness window trades light leaks against
  false shadows from geometry behind the ray. SSGI inherits the
  same class of limits. Combined cascade+SSGI mode fills some
  off-screen bounce from the world-space cascade field, but SSGI
  detail itself remains screen-space.
- The contact-shadow reference samples depth with nearest texel and
  fixed steps. SSGI traces at half resolution by default and
  rotates its ray set per frame, but low ray/step counts can still
  band or leak; velocity reprojection is opt-in and needs a
  device-validated velocity scale. CPU cost is
  O(pixels x steps) — a reference and editor-preview tool, not a
  per-frame full-res path.
- CAS operates on display-referred [0, 1] values as AMD specifies;
  it is not a substitute for proper temporal upscaling (see
  `tork_upscale`) and will sharpen noise if applied after a noisy
  pass without denoising.

## Atmosphere

`atmosphere` — Hillaire 2020 LUT sky: transmittance,
multiple-scattering and sky-view LUTs, aerial perspective,
sun-disc compositing, day-night by sun elevation, budget/
full tiers. CPU reference for `gpu/shaders/atmosphere_sky.glsl`,
dispatched by the `gpu/` harness (`enable_atmosphere`:
transmittance -> multi-scatter -> sky-view builds on
sun/parameter change, barriers between LUTs; per-frame
compositing `linear_depth` (reverse-Z -> ray km, sky
sentinel) -> apply -> blit back into colour, tier march
steps 8/12/16). Texel-centre mapping + bilinear sampling
are identical on both sides; readback texels and the full
composite chain are asserted against the CPU fixture in
the lavapipe self-test. Earth parameters are compiled
into the shader; non-Earth sets are CPU-only. Design note
and limits: `docs/atmosphere-flora-audio-upscale.md`.
Tests: `tests/atmosphere.rs` (7) +
`tests/atmosphere_gpu_parity.rs` (4) +
`tests/frame_composite_mlab_gpu.rs` (6, incl. MLAB GPU
contract + fixture scene).

## MLAB OIT GPU tier

`mlab_oit.glsl` runs clear -> accumulate -> resolve ->
composite over fragments registered with the harness
(`register_mlab_fragments`, 32-byte records), post-opaque
after atmosphere compositing. Fixed-point int32 atomics
(scale 2^20) keep sums exact and order-independent on
every Vulkan tier without float-atomic extensions.
Lavapipe readback asserts parity with the CPU reference,
the sorted-alpha A/B (exact at <= 3 depths, bounded at 8),
and shuffled-order identity. Honest limits: moments+accum
cost 36 bytes/pixel (~71 MB at 1080p), no real-GPU frame
cost measured yet, and registered fragments must not also
draw through sorted alpha. Off by default everywhere.
