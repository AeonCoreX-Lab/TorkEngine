# tork_upscale — FSR compositor-pass logic (Rust)

CPU side of TorkEngine's temporal-upscaling compositor pass. One
renderer rule: the pass runs on Godot's RenderingDevice (Vulkan
Forward+/Mobile); there is no second renderer path. FSR 3.1 (MIT,
verified — `docs/licence-audit.md`) is the default backend. Intel
XeSS (Intel Simplified Software License, binary-only) is **never
a default**: a descriptor selecting it without the explicit
`xess_opt_in_acknowledged` flag fails validation, in code, not
just in docs.

Zero dependencies. Modules:

- `quality` — FSR quality modes and render-size math. Per-axis
 upscale factors are AMD's published FSR 2/3 values: Native AA
 1.0x, Quality 1.5x, Balanced 1.7x, Performance 2.0x, Ultra
 Performance 3.0x. `render_scale` is the reciprocal Godot
 wants in `Viewport.scaling_3d_scale` (Quality at 1920x1080
 renders 1280x720, 44% of display pixels).
- `drs` — dynamic resolution controller. EMA-smoothed frame time
 against a budget (default 16.67 ms), ±5% hysteresis dead band,
 `scale * sqrt(budget / frame_time)` correction (pixel count
 grows with scale squared) clamped to a 0.05 max step, 30-frame
 cooldown after each adjustment, hard `[1/3, 1]` bounds.
 Non-finite/non-positive samples are rejected and counted.
- `jitter` — Halton(2, 3) sub-pixel jitter, offsets in render
 pixels in `[-0.5, 0.5)`, phase count `8 * ratio^2` per AMD
 guidance (Native AA 8, Quality 18, Performance 32, Ultra
 Performance clamped to 64).
- `params` — dispatch parameters with total validation:
 sharpness / reactive-mask scale / transparency-composition
 scale in `[0, 1]`, auto or positive manual exposure,
 finite non-zero motion-vector scale, depth conventions
 (reverse-Z, infinite far, near/far planes), FOV in `(0, 180)`,
 history-reset flag. One error variant per field.
- `temporal` — own temporal accumulation / reprojection core
 (CPU reference) + `shaders/temporal_upscale.glsl`, the compute
 shader implementing the same math contract. Per output pixel:
 Lanczos-2 upsample of the jittered render colour,
 nearest-depth dilation of depth + motion vectors (3x3),
 motion-vector reprojection of display-resolution history
 (colour + sample weight + linear depth, ping-ponged),
 depth-ratio disocclusion rejection (asymmetric: history from
 a nearer occluder is rejected hard, camera dolly keeps
 history), YCoCg history clamp (union of Karis min/max and
 Salvi variance boxes, excess also cuts confidence),
 reactive/transparency masks dilated by 3x3 maximum and
 suppressing history, sample-weighted accumulation (a frame
 counts for its jittered Lanczos sample weight, capped at the
 jitter phase count clamped to 32), manual pre-exposure
 normalised out of history, jitter-in-motion-vector
 correction, reset/resize handling and per-frame diagnostics
 (mean current weight, disoccluded/reactive/history-used
 fractions). Inputs are validated totally on the CPU; on error
 history is untouched. A XeSS descriptor is refused outright:
 FSR is the default, XeSS is opt-in only and never silently
 served by FSR math. Technique sources are cited in
 `src/temporal/mod.rs` (AMD FSR2/FSR 3.1 manuals, Karis 2014,
 Salvi 2016, Akeley & Su 2006); ideas only, no AMD code copied.
- `descriptor` — one frame's pass: backend, quality mode,
 input/output sizes, jitter offset, params, callback stage.
 Maps onto Godot `CompositorEffect` (`effect_callback_type`
 post-transparent = 4, `needs_motion_vectors`,
 `access_resolved_color/depth`, `scaling_3d_scale`,
 `fsr_sharpness`) and onto a documented 16-float push-constant
 block shared with the example compute shader. Validation
 catches XeSS-without-opt-in, zero sizes, input larger than
 output, ratio/quality-mode mismatch beyond pixel rounding
 (`validate_with_scale` for the DRS path), out-of-range jitter,
 and missing motion vectors.

Usage:

```rust
use tork_upscale::{CompositorPassDescriptor, DynamicResolution, DrsConfig,
 JitterSequence, QualityMode};

let mut drs = DynamicResolution::new(DrsConfig::default,
 QualityMode::Quality.render_scale).unwrap;
let mut jitter = JitterSequence::new(QualityMode::Quality.upscale_factor);

// Per frame:
let decision = drs.update(frame_ms);
let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
pass.input_size = ((1920.0 * decision.scale).round as u32,
 (1080.0 * decision.scale).round as u32);
pass.jitter_offset = jitter.next_offset;
pass.params.reset_history = decision.changed;
pass.validate_with_scale(decision.scale).unwrap;
let push_constants = pass.push_constants;
```

## Tests (39 + 1 doctest, all passing)

Quality factors/scales/pixel fractions, render sizes at
1080p/4K/odd sizes, name round-trip, Halton known values, phase
counts, jitter range/repeat/reset, DRS hysteresis hold,
scale-down under load with cooldown spacing and step bound,
scale-up and bound clamping both ways, bad-sample/config
rejection, explicit set-scale cooldown, every parameter error
variant, descriptor defaults and Godot mapping, XeSS opt-in
enforcement, geometry/jitter/motion-vector errors, DRS-scale
validation path, push-constant layout, plus SDK dispatch:
pin/version, FFI layout sizes/offsets vs the pinned headers,
quality-mode enum values, context flags, dispatch field fill,
missing-resource/scalar rejection, XeSS opt-in at every layer,
quality-name correspondence, per-platform availability, plus
temporal: kernel known values (Lanczos-2, YCoCg round-trip,
jitter correction), depth linearisation conventions,
disocclusion-vs-dolly depth confidence, nearest-depth dilation
+ mask maximum, static convergence and weight cap, jittered
aliasing-edge reconstruction beating single-frame Lanczos
against ground truth, motion-vector reprojection beating
zero vectors on a panning edge, depth-rejected disocclusion
(no ghost), history clamp killing stale shading, reactive and
transparency mask suppression (alpha ordering none < half <
full), reset and out-of-bounds motion, exposure normalisation,
FSR-default / XeSS-refusal, bad-frame rejection leaving
history untouched, and the CPU<->GLSL push-constant (96 B,
offsets) and binding contract.

`cargo test --release` in this directory. (In this VM `/tmp` was
full during the first run and the doctest harness failed to write
its temp file; rerunning with `TMPDIR` inside the crate passed
everything. Not a code issue.)

## Bench (this VM: AMD EPYC, 1.5 shared CPUs)

`cargo run --release --example bench`, 2M iterations each:

- DRS update under sustained overload: ~15 ns/op
- jitter `next_offset`: ~10 ns/op
- descriptor build + validate + push constants: ~64 ns/op
- `render_size` for all five modes: ~40 ns/op
- temporal accumulate 1280x720 -> 1920x1080 (CPU reference,
 full reprojection/clamp path): ~0.5-0.7 s/frame on this
 shared VM (run-to-run variance is large; 1.5 shared CPUs)

Per-frame CPU cost of the pass *logic* is well under a
microsecond; it will never be the frame-time problem. The
temporal CPU reference is a correctness oracle and small-size
fallback, **not** a realtime 1080p path — production runs the
GLSL shader on the GPU. Its cost is dominated by per-pixel
Lanczos/clamp math that the shader does in parallel.

## Native SDK link (`fsr-sdk` feature)

With the `fsr-sdk` feature, `build.rs` links
`libffx_fsr3upscaler.a` (and `libffx_backend_vk.a` + the Vulkan
loader when present) from `$TORK_FSR_SDK_LIB_DIR` — the
FSR 3.1 upscaler component and Vulkan backend built from the
pinned FidelityFX SDK **v1.1.4** source (MIT, verified from `sdk/LICENSE.txt` at the tag).
`tests/native_sdk.rs` calls the SDK's CPU entry points for real
and checks they agree with this crate's descriptor math:
quality ratios (1.0/1.5/1.7/2.0/3.0), render resolution
(Quality 1920x1080 -> 1280x720), jitter phase count (18) and
offset range.

Why the libraries are compiled directly instead of via upstream
CMake: the SDK's `sdk/CMakeLists.txt` only supports Visual
Studio generator platforms — it `FATAL_ERROR`s on any other
`CMAKE_GENERATOR_PLATFORM` (verified in the pinned source) —
and the backend's shader blobs are normally generated by
`sdk/tools/binary_store/FidelityFX_SC.exe`, a Windows binary.
But the Vulkan shaders are GLSL and the SDK's own CMake files
document the exact glslang arguments and the 6-option
permutation matrix, so `native/gen_fsr_blobs.py` (TorkEngine's
own generator, no AMD tool code) compiles all 10 passes x
64 permutations x 32/16-bit variants with glslangValidator,
derives descriptor reflection (names/bindings/sets/counts)
from the SPIR-V, deduplicates identical blobs, and emits the
permutation headers the SDK blob accessor includes (the GLSL
wave64 variants compile identically; the backend forces
subgroup size 64 at pipeline creation). CI compiles exactly
the component + backend source sets per the pinned
`CMakeLists.txt` files with g++, with TorkEngine's portability
shim (`native/tork_fsr_compat.h`, MSVC-isms + 2-byte wide
strings), one documented backend patch
(`native/patches/ffx-vk-linux.patch`: UMA/lavapipe memory-type
fallback and 16-byte scratch alignment), and a Linux stub for
the Windows-only frame-generation swapchain entry point
(explicit error, never silent success; frame generation is
not used). No prebuilt AMD DLL is used.

CI proof: `.github/workflows/native-fsr.yml` (manual dispatch /
path-scoped push, pinned `ubuntu-24.04`) verifies the licence
file, generates the blobs, builds component + Vulkan backend,
checks their symbols, runs the descriptor suite plus the
native smoke test, and runs `native/fsr_dispatch_test.cpp` on
Mesa lavapipe: real Vulkan device (CPU implementation),
`ffxGetInterfaceVK`, FSR context creation, two temporal
dispatch frames (320x180 -> 480x270, constant colour, zero
motion vectors) and output readback verified against the
input colour (`FSR_DISPATCH_OK`). That is a dispatch proof,
**not** a real-GPU visual or performance proof.

## Honest limits

- **SDK dispatch proven on lavapipe only; in-engine wiring
 queued.** The AMD SDK route now dispatches end to end on
 Mesa lavapipe (CPU Vulkan) in CI, but no real GPU has run
 it: no visual quality, frame-time or device-compatibility
 claim is made. Dispatching inside the engine still needs
 native Vulkan handles (device/command buffer/images)
 extracted from Godot's RenderingDevice via GDExtension or
 an upstream patch. The own temporal shader
 (`shaders/temporal_upscale.glsl`) likewise still needs the
 compositor harness to bind it (history ping-pong surfaces,
 colour/depth/motion/mask inputs). One renderer rule stands:
 the pass runs on Godot's RenderingDevice; there is no second
 renderer path.
- **Own temporal core is not FSR 3.1.** No pixel locks (thin
 features like 1px lines can lose history to the clamp —
 measured worse than single-frame on a synthetic thin-line
 scene), no luminance pyramid / auto-exposure estimation
 (manual exposure is normalised; auto is a no-op), no
 shading-change detection, no RCAS (sharpening stays a
 separate pass), no velocity-based rejection. Quality is
 proven only on synthetic CPU scenes (aliasing edge, panning
 edge, disocclusion, masks), not on game content.
 `examples/fsr_compositor/` wires the real Godot pass
 (post-transparent callback, motion vectors, depth, reactive
 mask + own RCAS-style sharpening compute, blit back) around
 Godot's built-in FSR2 scaling stage in the meantime. That
 example was **not GPU-run**: no Godot binary exists in this
 environment, so shader compile and visual output are
 unverified. API signatures were checked against the pinned
 Godot 4.8-stable source in `upstream/`.
- Godot's `CompositorEffect` cannot replace the viewport scaling
 stage, so a true FSR 3.1 upscale-to-display dispatch also
 needs either the GDExtension native-handle route or an
 upstream patch; the descriptor already carries everything
 that dispatch consumes.
- Jitter is computed here but not yet applied to the camera
 projection (Godot's built-in FSR2 applies its own); applying
 ours belongs with the SDK dispatch, and double-jittering would
 be a bug.
- DRS reacts to frame time only: no GPU-timestamp split, no
 per-scene scale presets, no vsync-quantised budgets.
- XeSS support is a validated descriptor + symbol boundary
 only; no XeSS binary is fetched, linked or run, by design,
 until a project explicitly opts in (and then only on
 Windows, with Intel's notices shipped). XeSS is never a
 default.

## NCNN offline upscale

`ncnn_offline` — cook-time texture upscale pipeline (never
runtime): tiling with feathered stitching, premultiplied
alpha, linear-light filtering; training-free edge-directed
backend, own small SRCNN-style model with NCNN
`.param`/`.bin` export, and an external NCNN-tool backend
that refuses unclear-licence weights. No third-party
weights bundled. Design note and honest limits:
`docs/atmosphere-flora-audio-upscale.md`. Tests: `tests/ncnn_offline.rs` (6).
