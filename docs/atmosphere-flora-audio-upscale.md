# Atmosphere LUT, flora growth, Faust DSP, NCNN offline upscale

Design note and honest proof levels for the four queued
items implemented together. All four are compile-time
optional / cook-time: the budget phone build carries none
of the heavy paths (LUT rebuilds are parameter-change work,
flora growth is editor/cook-time, Faust is build-time
codegen with checked-in output, NCNN upscale is an asset
cook step that never runs in the shipped game).

## 1. Hillaire atmosphere LUT (`tork_postfx::atmosphere`)

Primary source: S. Hillaire, "A Scalable and Production
Ready Sky and Atmosphere Rendering Technique", Eurographics
Symposium on Rendering 2020, Computer Graphics Forum 39(4),
doi:10.1111/cgf.14050. Bruneton & Neyret (EGSR 2008) is the
predecessor technique; its reference repository is inactive
(roadmap audit), so the Hillaire decomposition is the active
alternative: small LUTs (transmittance, multiple scattering,
sky-view, aerial perspective) instead of a 4D table.

Implemented: Earth-parameterised atmosphere (Rayleigh, Mie
with Henyey-Greenstein phase, ozone tent), ray-marched
transmittance LUT, multiple-scattering LUT via the paper's
geometric-series idea with a directional-integral estimate,
camera-relative sky-view LUT with the paper's non-linear
latitude mapping, sun disc composited separately with a
transmittance fetch, aerial-perspective evaluation for
froxel/fragment use, day-night by sun elevation (no special
cases), budget/full quality tiers. CPU reference in
`modules/tork_postfx/src/atmosphere.rs`, dispatch contract
in `atmosphere_gpu.rs`; compute shader
`gpu/shaders/atmosphere_sky.glsl` (modes: transmittance
LUT, multi-scatter LUT, sky-view LUT, apply aerial
perspective + sky + sun disc) mirrors the same math with
texel-centre mapping and identical bilinear weights. The
`gpu/` harness dispatches the three LUT builds in dependency
order (barrier per LUT) when `enable_atmosphere` is on and
the sun/altitude/size signature changes; LUTs are exposed
via `get_atmosphere_luts()`. Frame compositing runs per
frame post-opaque (`atmosphere_composite`, default on):
`linear_depth.glsl` converts Godot reverse-Z depth to ray
distance in km (0 = sky sentinel, stable denominator form
without the `1-raw` cancellation at far depths), the apply
mode composites aerial perspective on geometry and
sky-view + sun disc on sky pixels into a work texture, and
the blit pass copies it back into the colour buffer before
MLAB/postfx/FSR. Tier budgets set the apply march steps
(mobile 8, balanced 12, desktop 16) and LUT sizes.

Proof: 7 CPU tests (noon blue / sunset red / night dark,
transmittance ordering, phase normalisation, aerial fade,
sun-disc reddening) + 4 parity-fixture tests locking the
texel/apply values. The gpu-shaders CI lavapipe job asserts
shader readback against those values (LUT texels and 1x1
apply sky/aerial), the harness-built LUT texels
(`ATMO_SELFTEST`), and the full frame-composite chain
(raw reverse-Z -> linear depth -> apply, sky/aerial fixture
colours, off-axis ray factor, sky vertical orientation;
`CHUNK_D_SELFTEST`). Lavapipe is CPU Vulkan: data
correctness, not real-GPU visual/performance proof; no
phone frame-cost measurement for the composite yet. Earth
parameters are compiled into the shader; non-Earth sets
stay CPU-only. `camera_near`/`camera_far` harness exports
must match the scene camera for the depth conversion.

Limits: no clouds, no volumetric shadows, multiple
scattering is an estimate not path tracing, ground is a
flat-albedo sphere, night has no moon/stars (scene content).

## 2. L-System / space-colonization flora (`tork_foliage::growth`)

Primary sources: P. Prusinkiewicz & A. Lindenmayer, *The
Algorithmic Beauty of Plants* (1990) for bracketed
L-systems with a 3D turtle; A. Runions, B. Lane &
P. Prusinkiewicz, "Modeling Trees with a Space Colonization
Algorithm", Eurographics Workshop on Natural Phenomena
2007 for attraction-point growth and the pipe model
(`r^n = sum(r_child^n)`, n in [2, 3]).

Implemented: stochastic weighted productions with seeded
deterministic rewriting, 3D turtle (yaw/pitch/roll,
push/pop, tropism, jitter, leaf emission), space
colonization over an ellipsoid crown envelope (influence
radius, kill distance, tropism, trunk phase, pipe-model
radii), and one shared output contract for both: skeleton
nodes, leaf instances (position/direction/scale/seed for
instanced rendering), and a generalised-cylinder branch
mesh with parallel-transport frames.

Proof: 5 tests (determinism by seed for both generators,
crown reach, pipe-model taper, mesh validity, parameter
rejection). Cook/editor-time only; runtime cost is the
emitted mesh + instances.

Limits: brute-force nearest-node search (cook-time fine),
no species phyllotaxis, no light competition beyond
attraction points, cylindrical bark UVs, leaves are
instances for the renderer to card/mesh.

## 3. Faust build-time DSP (`tork_synth::faust_ambient`)

Upstream: Faust (GRAME-CNCM), actively maintained
(latest release 2.95.5). No alternative
needed.

Licence, verified: the Faust compiler is
LGPL-2.1-or-later, but per the Faust FAQ
(faustdoc.grame.fr/manual/faq) the compiler licence does
not apply to generated code; generated-code licence follows
the input files. Our inputs are own MIT `.dsp` sources
(`modules/tork_synth/dsp/`) plus library functions whose
declared licence in the generated metadata is STK-4.3
(MIT-style: `fi.lowpass`, `fi.highpass`, `fi.resonlp`,
`os.osc`) or LGPL-with-Faust-exception (maths/platform
headers, which expressly allow choosing the generated
code's licence). Faust architecture files are
GPL-3.0-or-later with exception — we do not copy one; the
trait shim is own MIT code. The codegen script and the
`faust-codegen` build feature both refuse generated
metadata declaring a GPL library function, so a future
`.dsp` edit cannot silently make the output copyleft.
Faust is a build tool only: never linked, never shipped,
feature never default.

Implemented: leaves (wind-gust filtered stereo noise) and
water (stream body + wandering bubble resonance) ambience
as `.dsp` sources, compiled by Faust 2.70.3 (locally
installed) to checked-in Rust in
`modules/tork_synth/src/faust_generated/`, wrapped by
`AmbientSynth` (parameter wiring by slider name, soft-clip
mix bus, no allocation after construction). Regenerate
with `modules/tork_synth/tools/faust_codegen.sh` or the
off-by-default `faust-codegen` cargo feature.

Proof: 3 tests (audible/bounded/stereo, wind/flow control,
silence at zero level, parameter clamping), run against
both the checked-in generated code and a fresh
`--features faust-codegen` build.

Limits: filtered-noise synthesis, not recorded nature; no
spatialisation (that is `tork_audio_spatial`); each DSP
carries a 64K-entry oscillator wavetable static (256 KiB
BSS), filled once.

## 4. NCNN offline upscale (`tork_upscale::ncnn_offline`)

Upstream: Tencent NCNN, BSD-3-Clause (LICENSE.txt in the
repo; third-party components inside NCNN carry their own
notices), actively maintained (latest release 20261020). Real-ESRGAN's repo is
inactive; NCNN inference of ESRGAN-class weights is the
active path, per the roadmap.

Weights licence: popular ESRGAN weights frequently ship
without a clear licence. This pipeline therefore bundles
no third-party weights and refuses external models whose
manifest does not declare a permissive licence
(MIT/BSD/Apache/CC0/own). Two licence-clean backends ship:

- Training-free edge-directed anisotropic Lanczos
  (structure-tensor steered), no weights at all.
- An own small SRCNN-style residual conv net (C. Dong et
  al., ECCV 2014) with hand-designed MIT weights generated
  in code, Rust reference inference, and NCNN
  `.param`/`.bin` export of the same weights.

Plus an external-tool backend that runs a user-supplied
NCNN-based CLI per tile (PPM interchange, `-i/-o/-s/-m`
contract) under a licence-checked manifest. All backends
share tiling with halo feather-stitching, premultiplied
alpha, and linear-light filtering. Cook-time only; nothing
here is in the runtime or the budget phone build.

Proof: 6 tests (size/range, flat-image stability through
tiles, alpha colour-bleed prevention, own-model inference
+ export shape, unclear-licence refusal, external-tool
plumbing against a stand-in CLI honouring the contract).

Limits, plainly: the own model is hand-designed, not
trained — it is not ESRGAN quality, and neither is the
training-free path. The exported `.param`/`.bin` follows
NCNN's documented format but has not been run through a
real NCNN binary in CI (no NCNN install there yet); the
Rust reference inference is the tested path. PPM
interchange drops alpha, so the external-tool backend is
for opaque textures. Integer scales 2/3/4 only.
