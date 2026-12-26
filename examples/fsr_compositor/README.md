# FSR compositor example

Godot 4.8 project wiring TorkEngine's temporal-upscaling
compositor pass on the one renderer (RenderingDevice, Vulkan
Forward+). The canonical pass logic — quality modes, dynamic
resolution, jitter, parameter validation, pass descriptor — is
the Rust crate `modules/tork_upscale`. GDScript here is throwaway
harness code per TorkEngine rules; the engine implementation will
be Rust.

## Run

Open this folder in the TorkEngine/Godot 4.8 editor (Forward+
renderer required; Compatibility has no RenderingDevice compute)
and run the main scene, or:

```sh
godot --path examples/fsr_compositor
```

Keys `1`-`5` select Native AA / Quality / Balanced / Performance
/ Ultra Performance render scale. `D` toggles dynamic resolution
(frame-time budget 16.67 ms, hysteresis, bounded steps, cooldown
— mirroring `tork_upscale::DynamicResolution`). The HUD shows
mode, render scale, internal → display size and frame time. A
rotating cube over a floor gives the velocity buffer something
real to report.

## What actually runs

- `fsr_compositor_effect.gd` — a `CompositorEffect` subclass:
  post-transparent callback stage, `needs_motion_vectors = true`,
  resolved colour/depth access. On the render thread it lazily
  compiles the compute shaders, creates pass-owned sharpened +
  reactive-mask textures through `RenderSceneBuffersRD`, rebuilds
  uniform sets whenever Godot reallocates buffers (resize,
  quality switch, DRS step), and records two dispatches with an
  explicit barrier between them.
- `shaders/fsr_sharpen.glsl` — stage 1: reactive-mask generation
  (velocity magnitude + depth discontinuity) and contrast-adaptive
  sharpening (own RCAS-style implementation, not AMD code),
  attenuated where the reactive mask is high. Bindings and push
  constants already carry what an FSR 3.1 dispatch consumes:
  colour, depth, motion vectors, reactive mask, sharpness,
  camera planes, reverse-Z flag.
- `shaders/fsr_blit.glsl` — stage 2: copy the sharpened buffer
  back into Godot's colour buffer (separate stage so neighbour
  reads never race writes).
- The temporal upscale to display resolution is Godot's built-in
  FSR2 viewport scaling (`scaling_3d/mode = 2`,
  `scaling_3d/scale` driven by quality mode / DRS,
  `fsr_sharpness = 0.2`).

## Honest limits

- **Not GPU-verified.** No Godot binary exists in the environment
  this was written in, so the project was not run: shader
  compilation, dispatch and visual output are unverified. Every
  API signature used was checked against the pinned Godot
  4.8-stable source in `upstream/` (`CompositorEffect`,
  `RenderSceneBuffersRD`, `RenderingDevice`, `Viewport` scaling
  enums), but that is not a substitute for a run on a Vulkan
  device. First run on real hardware is the verification gate.
- **This does not dispatch AMD FSR 3.1.** FSR 3.1 is MIT
  (verified, `docs/licence-audit.md`) and is the target backend,
  but integrating the FidelityFX SDK Vulkan backend needs a
  native RenderingDevice handle via GDExtension, and Godot's
  `CompositorEffect` cannot replace the viewport scaling stage —
  so the SDK dispatch is queued behind that GDExtension (or an
  upstream patch). Until then built-in FSR2 (2.2) fills the
  upscale stage and this pass does the reactive-mask +
  sharpening work around it. Do not describe this example as
  "FSR 3.1 running".
- Intel XeSS is never a default (binary-only, Intel Simplified
  Software License) and is not offered in this example at all;
  `tork_upscale` validation enforces the opt-in rule in code.
- Camera jitter from `tork_upscale::JitterSequence` is not
  applied here: built-in FSR2 applies its own, and
  double-jittering would corrupt its accumulation. Ours lands
  with the SDK dispatch.
- The sharpening pass assumes the Forward+ HDR colour buffer
  (`rgba16f`) and reverse-Z depth. The Mobile renderer may use
  different buffer formats; that path is untested.
- DRS in `main.gd` uses whole-frame CPU delta as its frame-time
  sample; a production version should use GPU timestamps.
