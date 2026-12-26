# tork_ocean — FFT ocean (Rust + GLSL compute)

Tessendorf waves, own implementation: Phillips spectrum, dispersion
`omega(k)=sqrt(g|k|)`, radix-2 inverse FFT, choppy displacement,
normals. Algorithm from Tessendorf, "Simulating Ocean Water"
(SIGGRAPH course notes, 2001). No third-party ocean code.

## Two paths, one contract

- **CPU reference** (`src/lib.rs`): `Ocean::evaluate(t)` — any
  power-of-two grid. Ground truth for the GPU path.
- **GPU compute** (`shaders/`, `src/gpu.rs`): three Godot
  RenderingDevice compute shaders, grid 16..=256:
  1. `ocean_evolve.glsl` — `h0(k)` → height/disp-X/disp-Z spectra
     (time evolution + choppy displacement spectra), 8×8 tiles.
  2. `ocean_ifft.glsl` — one IFFT axis per dispatch (rows, then
     columns, × 3 fields = 6 dispatches); one row/column per
     256-thread workgroup in shared memory, 1/N scale per axis.
  3. `ocean_assemble.glsl` — spatial fields → displacement texture
     `(dx, height, dz, foam)` + normal texture `(n.xyz, jacobian)`.
     Foam = `clamp(-jacobian, 0, 1)` is a deliberate GPU-side extra;
     the CPU reference does not compute it.
- **Contract** (`src/contract.rs`): `OceanParams` is the single
  source of truth (size, patch, amplitude, wind, choppiness, seed),
  with validation, the 8-float push-constant block, wave-vector /
  Phillips / dispersion formulas, `evolve_spectrum` (the CPU mirror
  of the evolve shader) and `DispatchPlan` (workgroups, dispatch
  count = 8/frame, texture budget = 9 × N² × RGBA32F).
  `h0` is generated once on the CPU (`Ocean::initial_spectrum`) and
  uploaded, so CPU and GPU render the same sea for the same seed.

Recording the dispatches on Godot's RenderingDevice (texture
creation, uniform sets, barriers between stages) is the caller's
job; `src/gpu.rs` documents the exact binding sequence.

## Tests (10, all passing)

`cargo test --release` in this directory: 2 CPU-reference tests
(bounded/moving/deterministic, wind amplitude) + 8 contract tests
(per-field validation incl. GPU size bounds, push-constant layout,
wave-vector wrapping, Phillips shape, evolve Hermitian symmetry and
displacement relation, seed determinism, dispatch plan, shader
sources carrying the contract bindings/fields/constants).

Bench (2026-12-26, CPU): 64×64 0.77 ms/frame, 128×128 3.8 ms,
256×256 17.7 ms.

## Verification status and honest limits

- All three shaders compile to SPIR-V with glslangValidator 16.7.0
  (`-V --target-env vulkan1.2`), with the
  `GL_EXT_samplerless_texture_functions` extension line Godot's
  shader compiler supplies itself (the existing
  `examples/fsr_compositor` shaders need the same injection
  standalone). SPIR-V sizes: evolve 6520 B, ifft 6736 B,
  assemble 7432 B.
- **Not GPU-dispatched**: this environment has no GPU/Vulkan device
  (`RenderingServer.create_local_rendering_device()` returns null
  headless on official Godot 4.8), so no GPU output, image
  comparison against the CPU reference, or GPU timing is claimed.
  First hardware run must compare displacement/normal textures
  against `Ocean::evaluate` for the same params/seed/time.
- GPU grid capped at 256 (shared-memory row). Larger grids need a
  multi-pass Stockham FFT or cascades — queued, not faked.
- One tile, no cascades: tiling repetition at distance is the
  caller's problem for now (patch size vs view distance).
- No shore interaction, no spectrum regeneration on GPU (wind
  changes re-upload `h0` from the CPU; push constants already carry
  the wind fields for a future stage).
