# FSR verification — real-GPU checklist and Android fallback rule

How the FSR 3.1 SDK temporal dispatch gets promoted from
"proven on lavapipe" to "proven on a real GPU", and which
upscale path each platform runs until then. The policy itself
lives in code (`modules/tork_upscale/src/policy.rs`); this
document is the verification gate behind it.

## Current proof level (honest limits)

- **SDK dispatch: lavapipe only so far.** The AMD FidelityFX SDK
  v1.1.4 (FSR 3.1.4, MIT) component + Vulkan backend are
  source-built in CI (`.github/workflows/native-fsr.yml`, shader
  blobs from TorkEngine's own generator), and temporal dispatch
  is proven end to end on Mesa lavapipe — CPU Vulkan: context
  creation, pipelines, two dispatch frames (320x180 -> 480x270,
  constant colour, zero motion vectors), output readback verified
  against the input colour. In-engine dispatch is wired through
  the patch-layer driver callback that exposes the frame graph's
  native command buffer (`patches/0002-fsr-command-buffer.patch`)
  and is likewise proven on lavapipe. **No real GPU has run the
  SDK path yet**: no visual-quality, frame-time or
  device-compatibility claim is made for it.
- **Shader upscale pass: phone-verified.** The compositor shader
  upscale pass is the path exercised on a real device:
  `examples/gpu_phone_test` runs the pass set on a Redmi 15C
  through Godot's Mobile renderer: **60 FPS on the mobile and
  balanced scalability tiers** (shader pass off, post-effect
  sharpening instead — not an FSR result) and **31 FPS on the
  all-on stress tier**, where the shader pass is on, in device
  playtesting (see `docs/gpu-wiring.md`). Those figures are that
  test scene on
  one budget phone, not a guarantee for arbitrary games or
  devices, and it says nothing about the SDK path.
- The own temporal core (`modules/tork_upscale/src/temporal/`)
  is a CPU reference + GLSL contract, not FSR 3.1 quality; see
  the crate README's limit list.

## Upstream activity (checked 2026-12-28)

AMD's FSR upstream is active: FSR SDK 2.4 (Oct/Nov 2026)
ships FSR 3.1.6 with Vulkan support at DX12 feature parity,
and AMD recommends the FSR SDK (FSR Upscaling 4.x with 3.1.6
fallback) for new integrations
(https://gpuopen.com/fidelityfx-super-resolution-3/ and
https://gpuopen.com/learn/amd-fsr-sdk-2-4-rx-6000-ryzen-apus/).
TorkEngine's pin (FidelityFX SDK v1.1.4 / FSR 3.1.4, MIT) is
therefore *older, not dead* — but per the standing rule
(no inactive/dead additions; best active alternative), a pin
upgrade evaluation is queued before any real-GPU promotion:
it must preserve the source-build model (the 2.4 SDK ships
binaries + limited source and its samples target Vulkan 1.2,
so licence, source availability and the blob-generator route
all need re-verification at the new pin). Until that
evaluation lands, the gate below treats Vulkan < 1.1 as
refused and records subgroup/float16 facts so a 1.2 floor
change is a one-line policy update with device data behind it.

## Android build proof (not a device run)

`.github/workflows/native-fsr.yml` `android-arm64` job
cross-compiles the pinned component + Vulkan backend and the
`TorkFsrUpscaler` GDExtension for `aarch64-linux-android`
(NDK clang++, static libc++) and uploads both artifacts.
That proves the Android dispatch path builds and links; it
does not prove it runs on a phone GPU. The harness gate
(`tork_upscale::dispatch_gate`, enforced in
`gpu/tork_gpu_harness.gd`) keeps the shader pass as the
mobile default: SDK dispatch on Android requires
`fsr_sdk_mobile_opt_in`, a Vulkan device, and records
fallback reasons + dispatch counts in `get_fsr_stats()` for
the device run. Jitter offsets are passed as zero unless
`fsr_sdk_jitter_applied` says the projection really used
them.

## Android / mobile fallback rule

Enforced in `tork_upscale::policy`, not just documented:

| Platform class | Default path | SDK temporal dispatch |
| --- | --- | --- |
| Desktop | FSR 3.1 SDK temporal | preferred, no opt-in needed |
| Console | FSR 3.1 SDK temporal | preferred, no opt-in needed |
| Android | shader upscale pass | explicit per-project opt-in only |
| Other mobile | shader upscale pass | explicit per-project opt-in only |

- Selecting the SDK path on a mobile platform without the
  opt-in acknowledgement is a validation error
  (`PolicyError::SdkOnMobileWithoutOptIn`) — never a silent
  downgrade in either direction, mirroring the XeSS opt-in rule.
- The shader pass is always a legitimate selection on every
  platform.
- Rationale: mobile is where driver variance, tile-based
  rendering costs and thermal limits bite hardest, and the
  shader pass is the path with real-device proof there. The SDK
  path becomes the mobile default only after it passes the
  checklist below on real mobile hardware; until then a project
  that opts in owns that risk explicitly.
- XeSS is unaffected: opt-in-only on every platform, never a
  default, never selected by this policy.

## Real-GPU verification checklist

Run per target platform class (desktop GPU first, then console,
then — before any mobile default change — real Android
hardware). Record GPU, driver version, OS, render/display sizes
and quality mode with every result; a pass on one driver is not
a pass on another.

### Setup

- [ ] Debug build with Vulkan validation layers enabled
      (`VK_LAYER_KHRONOS_validation`), including GPU-assisted
      validation and synchronisation validation; validation
      output captured to a log file, not just the console.
- [ ] SDK built from the pinned FidelityFX v1.1.4 source with
      TorkEngine's blob generator, exactly as CI builds it — no
      prebuilt AMD binary substituted for the test.
- [ ] Test scene with real motion: panning camera, moving
      objects, thin geometry (fences, wires), foliage/alpha-test
      cutouts, transparent particles, and a hard scene cut for
      history reset. A static or constant-colour scene proves
      dispatch, not temporal quality.

### Inputs: formats and conventions

Confirm each against the pinned SDK headers and the
`repr(C)` mirrors in `modules/tork_upscale/src/fsr_sdk.rs`
before the run; do not assume Godot's buffer formats match the
SDK's expectations.

- [ ] Colour input: HDR linear, jittered render resolution;
      format and colour space match what the dispatch
      description declares.
- [ ] Depth input: format, reverse-Z / infinite-far convention
      and near/far planes agree between the descriptor
      (`DepthConfig`), the Godot depth buffer and the dispatch
      fields (`camera_near`, `camera_far`,
      `camera_fov_angle_vertical`).
- [ ] Motion vectors: two-channel float format at render
      resolution, sign convention and units verified with a
      known camera pan (vectors must point from current pixel
      to previous-frame position, scaled by
      `motion_vector_scale`); jitter excluded from the vectors
      or corrected, never double-counted.
- [ ] Jitter offset: Halton sequence from `JitterSequence`
      applied to the camera projection exactly once, and the
      same offset passed in the dispatch — Godot's built-in
      scaling jitter must not also be active.
- [ ] Reactive and transparency/composition masks: bound when
      the scene has transparents; absent masks are an explicit
      null resource, not a stale binding.
- [ ] Exposure / pre-exposure: values consistent with the
      colour input's scaling; `frame_time_delta_ms` is the real
      frame delta, `reset` is set on scene cuts, resizes and
      quality-mode changes.

### Synchronisation: barriers and layouts

- [ ] Every input image is transitioned to the layout the SDK
      backend expects before dispatch, and the output image is
      transitioned back to the layout the next pass (blit /
      post-processing / present) expects afterwards.
- [ ] Pipeline barriers cover colour, depth, motion-vector and
      mask writes from the render passes before the dispatch
      reads them, and the dispatch's output write before any
      subsequent read — no reliance on implicit same-queue
      ordering.
- [ ] History/internal SDK resources are not aliased with
      engine render targets across frames; resize and
      quality-mode change recreate the context or reset history
      rather than reusing stale-sized resources.
- [ ] Synchronisation validation reports zero hazards for a
      full run including resize, quality-mode switch and scene
      cut.

### Pass criteria

All must hold on the target hardware before the proof level in
the docs is raised:

- [ ] Zero validation-layer errors (warnings triaged and
      explained in the run record, not ignored).
- [ ] Visual: no ghosting trails behind moving objects, no
      disocclusion smearing after camera pans, thin geometry
      stable without flicker beyond the native-resolution
      reference, transparents/particles not smeared into
      history, scene cut shows no previous-scene residue.
- [ ] Output matches the expected display size at every quality
      mode (Native AA through Ultra Performance) and after DRS
      scale changes.
- [ ] Frame time: dispatch cost measured with GPU timestamps
      (not wall clock) and recorded per quality mode; the
      upscale pass must cost less than the render time it saves
      at the chosen mode on that hardware.
- [ ] Sustained run (at least several minutes of gameplay, not
      a single frame): no device loss, no memory growth from
      per-frame allocations, no thermal collapse on mobile.
- [ ] Fallback behaviour: with the SDK path disabled or failing
      to initialise, the game runs on the shader upscale pass
      and logs the reason — a failed SDK init is never a crash
      or a black screen.

### Recording the result

- [ ] Update this file's proof-level section and
      `docs/production-readiness.md` with the exact hardware,
      driver and date of the pass — claim only what ran.
- [ ] A mobile default change additionally requires the full
      checklist on real Android hardware across at least one
      tile-based GPU family beyond the current test phone, plus
      the sustained-run thermal check; desktop proof alone does
      not promote the mobile default.
