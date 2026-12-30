# Unity / Unreal graphics study — what TorkEngine took

Scope: **public documentation and public pages only.** No Unity or
Unreal source code was read, copied, translated or adapted.
Unreal Engine is source-available under its EULA, not open
source; Unity is proprietary. Both are studied here the way a
developer studies a competitor's manual: what the systems do and
why, then an own implementation from first principles.

## What the public docs show

### Unreal Engine (Epic public pages)

- **Lumen** — fully dynamic global illumination and reflections
  that adapt to moving sun/geometry without baked lightmaps.
- **Nanite** — virtualised micropolygon geometry: dense meshes
  stream and select detail by what is perceivable, largely
  removing manual LOD and draw-call limits for opaque geometry.
- **Virtual Shadow Maps** — sharp, consistent shadows at any
  distance, paired with Nanite.
- **Temporal Super Resolution (TSR)** — render below display
  resolution, upscale with temporal history at similar pixel
  fidelity.
- **Scalability groups** — per-feature quality levels (shadows,
  GI, reflections, post, foliage, view distance) rather than one
  global preset, set per platform.

Source: <https://www.unrealengine.com/unreal-engine-5>

### Unity (official manual)

- **Two pipeline tiers**: URP (broad platform range, deliberate
  cost tradeoffs, Forward+ spatial light culling) and HDRP
  (physically based lighting/materials, advanced shadows and
  reflections for high-end hardware). Feature comparison:
  <https://docs.unity.com/en-us/engine/6000.5/manual/render-pipelines/choose-a-render-pipeline/feature-comparison>
- **Adaptive Probe Volumes** — baked GI probe volumes with
  per-pixel lighting, blending, sky occlusion and disk streaming
  in both pipelines.
- **Tone mapping modes** — Neutral / ACES / AgX with documented
  looks; ACES gives a cinematic high-contrast curve, AgX
  desaturates bright colours toward white instead of clipping:
  <https://docs.unity.com/en-us/engine/6000.7/manual/post-processing-and-full-screen-effects/urp/tonemapping-modes>
- **Adaptive Performance** — thermal/power-state monitoring with
  per-feature scalers (resolution, shadow cascades/distance/map
  size, LOD, MSAA, framerate), prioritised by bottleneck and
  lowest visual impact; dynamic resolution and runtime scaling
  as the foundation:
  <https://docs.unity.com/en-us/engine/7000.0/manual/analysis/runtime-performance-scaling/adaptive-performance/introduction>
  <https://docs.unity.com/en-us/engine/7000.0/manual/analysis/mobile-performance-optimization/mobile-optimize-rendering>

## Gap check against TorkEngine

Already present, so **not** duplicated: dynamic GI (tork_gi
SDF bricks + radiance cascades, SSGI in tork_postfx), meshlets
(tork_meshlet), Hi-Z occlusion (tork_hiz), temporal upscaling
(tork_upscale / FSR), contact shadows, quality tiers with an
FPS controller (tork_scalability), texture streaming and PSO
cache. TorkEngine's equivalents are smaller and phone-first;
claiming Lumen/Nanite parity would be false.

Genuinely missing and now implemented in `tork_scalability`
(CPU reference, unit-tested, own code):

1. **Exposure + filmic curve** (`exposure.rs`) — ACES filmic
   approximation, histogram auto-exposure with trimmed metering,
   highlight guard and asymmetric eye adaptation. This is the
   direct fix for blown-out pale foliage/stone and neon grass:
   highlights roll off through a shoulder instead of clipping,
   and metering ignores glare outliers.
2. **Shadow cascade placement** (`shadow_cascade.rs`) —
   log/uniform blended splits, texel-grid snapping (stops shadow
   shimmer under camera motion), fade bands, slope-scaled bias
   and normal offset.
3. **Per-pass frame budget governor** (`frame_budget.rs`) —
   pass budget shares, bottleneck detection, thermal budget
   factors, degrade actions ordered by visual impact per
   millisecond (dynamic resolution first), dynamic-resolution
   controller with dead band. Complements the existing tier
   controller, which only sees total frame time.
4. **Clustered light culling** (`light_cluster.rs`) —
   Forward+-style tile/exponential-depth clusters with
   per-cluster caps and shadow-caster preference, for
   many-light scenes (dusk park lamps, habitat floods).

## Explicitly not taken

- Any Unity/Unreal source, shader code, assets, names or tuning
  values. Feature names above are descriptive references only.
- A second renderer or pipeline split: TorkEngine keeps one
  RenderingDevice renderer with quality tiers, per its
  "Capability without Mandatory Complexity" philosophy.
- Baked-lighting dependence: probe-volume ideas inform the GI
  roadmap, but dynamic sun/time-of-day stays a requirement.

## Honest limits / next wiring steps

The new layer is CPU-verified (crate: 24 tests + doctest). Not
yet wired: GPU luminance histogram, shadow rendering consuming
snapped cascades, RenderingDevice pass timings feeding the
governor, platform thermal providers, cluster buffer upload.
No phone visual/FPS claim until that wiring is measured on
device.
