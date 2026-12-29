# tork_particle — particles, ribbons, 2D skeletal (Rust)

Zero-dependency particle/ribbon/2D-skeletal module for
TorkEngine: a deterministic CPU reference particle system,
camera-facing ribbon trails, and 2D skeletal mesh deformation.
Primary source for the particle model (ideas reimplemented in
TorkEngine's own modular style, no code copied): William T.
Reeves, "Particle Systems — A Technique for Modeling a Class
of Fuzzy Objects", ACM Transactions on Graphics 2(2), 1983
(SIGGRAPH 83) — stochastic birth/attributes/death/dynamics.
<https://education.siggraph.org/static/HyperGraph/animation/particle.htm>

## How it works

- **Particles** (`particle`): structure-of-arrays storage
 (pos/vel/age/lifetime/size/alpha/seed in parallel vectors,
 swap-remove on death). Emitter with rate, burst, cone spread,
 speed/lifetime jitter; forces for gravity, drag, wind,
 curl-noise flow and a point attractor/repulsor; size and alpha
 lifetime curves. Seeded xorshift RNG — same seed, same sim,
 which is the contract the GPU port must match. Each particle
 carries a per-particle `seed` in [0, 1) assigned at spawn
 (packed for shader-side variation).
- **Collision** (`collision`): analytic colliders resolved
 after integration, in list order — half-space planes
 (`Collider::ground`, `Collider::plane`) and spheres, either
 solid (`Collider::sphere`) or containing
 (`Collider::sphere_container`). Responses: bounce with
 restitution + Coulomb friction (`mu(1+e)|vn|` tangential
 reduction) + rest-speed threshold so resting particles do
 not jitter, stick, or kill. Resolution is continuous over
 the step segment: plane crossing and segment-sphere tests
 stop fast particles at the contact point, so they cannot
 tunnel through in one large `dt`. Collision radius is
 `size * collision_radius_scale` (default 0.5, size as
 diameter). The post-contact remainder of the step is not
 re-integrated.
- **Depth sorting** (`sort`): back-to-front index order for
 alpha-blended drawing (`sorted_indices`, squared distance
 descending, index tie-break, decorate-sort-undecorate with
 reused scratch — no per-frame allocation once grown), plus
 `sort_back_to_front` to permute all SoA arrays consistently.
 Index sorting leaves simulation order (and determinism)
 untouched; additive blending needs no sorting.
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
- **Compute descriptor + packing** (`descriptor`): the exact
 GPU data contract, packable and tested today even though no
 shader is dispatched yet — three vec4 SoA storage buffers
 (bindings 0/1/2, 16-byte stride: position+size, velocity+age,
 lifetime/alpha/seed/pad), workgroup size and dispatch groups,
 and a 128-byte uniform block (eight vec4s mirroring
 emitter+forces, incl. curl scale and attractor flag).
 `pack_buffer` / `pack_all` write little-endian f32 bytes,
 optionally in sorted index order so the uploaded buffer is
 already back-to-front; `pack_uniforms` writes the uniform
 block. Byte offsets are asserted in tests.

## Bench, this VM (AMD EPYC, 1.5 shared CPUs, neighbour load
varies): `cargo run --release --example bench`, 100,000
particles, 60 frames after warm-up.

- update (gravity+drag+ground plane+sphere collider):
 ~10.5–11.4 ms/frame
- depth sort: ~3.6 ms/sort
- `pack_all` into 4,800,000 staging bytes, sorted order:
 ~2.3–2.7 ms/pack

Re-measure on target hardware before quoting; the CPU update
is single-threaded, so game-scale counts are what the GPU
integrator in `gpu/` is for.

## Honest limits

Particles run on **CPU**, single-threaded, in this crate. The
GPU integrator (`gpu/shaders/particle_integrate.glsl`, harness
dispatched, lavapipe readback-asserted in CI) covers
gravity/drag/bend-sway/hash-respawn over an interleaved
32-byte record; it does not consume `descriptor`'s SoA staging
layout, and GPU collision/forces beyond that subset are
queued. Collision is analytic planes/spheres only: no
mesh or depth-buffer collision, no particle-particle
interaction, no sub-emitters (death/collision spawning into
another system). Curl flow is a finite-difference approximation,
not the analytic form. Ribbons are camera-facing strips without
twist control. 2D skinning is linear-blend (some volume loss at
sharp bends) and parents must precede children in the bone list.

## Tests

19 tests: `cargo test --release` — emission rate/burst/capacity,
lifetime death, gravity and drag, lifetime curves, determinism
with curl forces, noise bounds and curl flow, ribbon
taper/age-out/spacing, bind-pose identity and rotated skinning
with blended weights, affine inverse, grid mesh, compute
descriptor math, plane bounce restitution + Coulomb friction
(exact values), resting contact without jitter/sink, sphere
bounce + containment, continuous collision (no tunnelling
through plane/sphere, offset miss), kill/stick responses,
back-to-front sorting with tie-break and SoA-consistent
permutation, GPU buffer + uniform packing byte contracts,
collision determinism with grounded invariant.
