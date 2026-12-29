# tork_hiz — Hi-Z occlusion culling (Rust)

CPU reference and planning layer for TorkEngine's Hi-Z occlusion
pass. One renderer rule: the GPU pass will run on Godot's
RenderingDevice (Vulkan); there is no second renderer path. This
crate holds the exact algorithms the compute shaders will mirror,
written and tested on the CPU first so the GPU wiring has a ground
truth to diff against.

Zero dependencies. Modules:

- `pyramid` — hierarchical depth buffer by max reduction. Depth
  convention: 0.0 = near, 1.0 = far, larger = farther (standard,
  non-reverse-Z). Each mip texel stores the farthest depth of its
  2x2 footprint; odd dimensions clamp edge texels. Non-finite input
  depths sanitise to 1.0 (far) so a corrupt texel can never act as
  an occluder; finite values clamp to [0, 1]. `mip_for_footprint`
  picks the coarsest level whose texels are no larger than the
  footprint; `footprint_max` scans every texel a UV rectangle
  touches at that level, which stays conservative for any alignment.
- `projection` — world AABB → conservative screen rectangle +
  nearest depth through a column-major view-projection matrix
  (Vulkan/Godot clip space, NDC z in [0, 1], pixel origin top-left).
  Boxes with any corner behind the camera, non-finite input, or a
  zero viewport return `BehindCamera` (never culled); fully
  off-screen boxes return `OffScreen` (frustum territory, not a
  Hi-Z decision). `is_occluded` is conservative: it reports
  occluded only when the rectangle's nearest depth is strictly
  farther than the farthest occluder depth under its whole
  footprint, plus a caller bias against self-occlusion acne.
- `visbuffer` — visibility-buffer ID packing. 64-bit form is
  32-bit instance over 32-bit triangle; 32-bit form is 20-bit
  instance (~1M instances) over 12-bit triangle (4096/instance)
  and returns `None` on overflow instead of truncating. All-ones
  is the reserved background sentinel in both forms.
- `indirect` — stream compaction of indexed indirect draw commands
  from per-instance visibility flags, order-preserving, in the
  `VkDrawIndexedIndirectCommand` layout (20 bytes, `repr(C)`).
  `compact_into` is the fixed-buffer + count shape the GPU version
  takes; `visible_indices` rebuilds matching per-instance data.

## Honest limits

- **GPU pyramid build wired, culling not yet.** The depth
  downsample chain runs in `gpu/tork_gpu_harness.gd`
  (`hiz_downsample.glsl`: reverse-Z conversion at level 0,
  ceiling-division levels, NaN/inf depth sanitised to far —
  same rules as `DepthPyramid`), with lavapipe dispatch +
  readback assertions in CI (`SIM_SELFTEST`). The occlusion
  test and indirect compaction are still CPU references; no
  cull shader or indirect-draw upload consumes the pyramid
  yet, and lavapipe is not a real-GPU performance proof.
- Standard depth only. A reverse-Z pipeline would need min
  reduction and flipped comparisons; not implemented.
- The occlusion test uses the previous frame's depth pyramid in a
  real renderer (one frame of latency, disocclusion handled by
  conservative bias + re-test). That frame management lives in the
  renderer wiring, not here; this crate tests one pyramid against
  one rectangle set.
- AABB projection is corner-based: a box straddling the near plane
  is reported `BehindCamera` and drawn, even if most of it is
  occluded. Correct, occasionally wasteful.
- The 32-bit visibility packing caps instances at ~1M and triangles
  per instance at 4096; larger scenes need the 64-bit form.
- CPU pyramid build is O(texels) with a full scan per footprint
  query at the chosen mip (≤ ~3x3 texels). Fine as a reference and
  for editor/headless use; per-frame culling of large scenes
  belongs on the GPU.
