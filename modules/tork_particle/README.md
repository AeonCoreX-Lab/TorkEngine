# tork_particle — particles, ribbons, 2D skeletal (Rust)

Zero-dependency particle/ribbon/2D-skeletal module for
TorkEngine: a deterministic CPU reference particle system,
camera-facing ribbon trails, and 2D skeletal mesh deformation.

## How it works

- **Particles** (`particle`): structure-of-arrays storage
  (pos/vel/age/lifetime/size/alpha in parallel vectors,
  swap-remove on death). Emitter with rate, burst, cone spread,
  speed/lifetime jitter; forces for gravity, drag, wind,
  curl-noise flow and a point attractor/repulsor; size and alpha
  lifetime curves. Seeded xorshift RNG — same seed, same sim,
  which is the contract the GPU port must match.
- **Noise** (`noise`): deterministic trilinear value noise and a
  finite-difference curl of a noise potential, giving
  divergence-free-ish swirling flow for smoke and embers.
- **Ribbons** (`ribbon`): point history with min-segment spacing
  and age-out; builds a camera-facing triangle strip with width
  and alpha tapering toward the tail, plus strip indices.
- **2D skeletal** (`skeletal2d`): 2D affine bones in a hierarchy,
  bind pose, skinning matrices (`world * inverse(bind)`), up to
  4 weighted influences per vertex, linear-blend skinning, and a
  grid-mesh generator with triangulation for deformable sprites.
- **Compute descriptor** (`descriptor`): buffer layout (three
  vec4 SoA buffers), workgroup size, dispatch groups and the
  uniform-block layout for the queued compute-shader port.

## Honest limits

Particles run on **CPU** in this crate — the GPU compute port is
queued; the descriptor only fixes the data/dispatch contract, no
shader is compiled or dispatched. Curl flow is a
finite-difference approximation of curl noise, not the analytic
form. Ribbons are camera-facing strips without twist control.
2D skinning is linear-blend (some volume loss at sharp bends)
and parents must precede children in the bone list.

## Tests

`cargo test --release` — emission rate/burst/capacity, lifetime
death, gravity and drag, lifetime curves, determinism with curl
forces, noise bounds and curl flow, ribbon taper/age-out/spacing,
bind-pose identity and rotated skinning with blended weights,
affine inverse, grid mesh, compute descriptor math.
