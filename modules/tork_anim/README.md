# tork_anim — skeletal animation (Rust + opt-in ozz-animation)

Batched skeletal animation for TorkEngine: one call samples /
blends / IKs every character and writes model-space matrices,
never per-joint crossings. Two backends behind the same shape:

- **Pure-Rust reference implementation** (default, always
  built): skeleton (parents precede children, ozz-style),
  per-joint keyframe clips with Once/Loop/PingPong, weighted
  N-way + additive pose blending, analytic two-bone IK
  (target/pole/weight/soften), local→model matrices.
  `sample_batch` runs sample → cross-fade → IK → matrices for
  all instances in one call.
- **ozz-animation** (cargo feature `ozz`, **opt-in, never
  default**): FFI through TorkEngine's own C-ABI shim
  (`include/tork_ozz_shim.h`, `shim/tork_ozz_shim.cc`) to the
  ozz runtime jobs (SamplingJob, BlendingJob, LocalToModelJob,
  IKTwoBoneJob). ozz is C++17 with no C API; the shim is ours,
  batched (`tork_ozz_sample_batch`, `tork_ozz_ik_two_bone_batch`).

## Upstream pin and licence

- ozz-animation **0.17.0**, commit
  `744eb9d99f606eda849acb0b1204f7a3dc20bca1`
  (https://github.com/guillaumeblanc/ozz-animation), verified in
  `docs/step-b-verification.md`.
- Licence: **MIT** (Copyright (c) 2020 Guillaume Blanc) — retain
  the copyright/permission notice in copies/substantial
  portions. This crate's own code is MIT; no ozz code is copied
  (the shim calls its public runtime API).
- Runtime libraries depend only on C++17 + standard libraries.
  The offline FBX pipeline needs Autodesk's proprietary FBX SDK:
  keep **`ozz_build_fbx` OFF** and cook assets from glTF
  (`gltf2ozz`) instead.

## Building ozz from source (FBX off)

```sh
git clone https://github.com/guillaumeblanc/ozz-animation.git
cd ozz-animation
git checkout 744eb9d99f606eda849acb0b1204f7a3dc20bca1
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release \
  -Dozz_build_fbx=OFF \
  -Dozz_build_samples=OFF -Dozz_build_howtos=OFF \
  -Dozz_build_tests=OFF \
  -DCMAKE_INSTALL_PREFIX=/path/to/ozz-install
cmake --build build -j
cmake --install build
```

Keep `ozz_build_tools` on in a separate offline build if you
need `gltf2ozz` for asset cooking; the runtime install only
needs `include/` + `lib/` (`libozz_animation`, `libozz_geometry`,
`libozz_base`, or a merged archive). Note ozz 0.17.0's CMake
requires **CMake ≥ 3.30**.

Then build this crate against the install:

```sh
TORK_OZZ_DIR=/path/to/ozz-install cargo build --features ozz
```

`build.rs` compiles the shim with `$CXX` (default `c++`,
`-std=c++17`) and links the ozz runtime + C++ stdlib. It fails
loudly if `TORK_OZZ_DIR` is unset or doesn't look like an ozz
install.

Smoke test (needs ozz archive files from the offline tools):

```sh
TORK_OZZ_DIR=/path/to/ozz-install \
  cargo run --features ozz --example ozz_smoke -- skeleton.ozz animation.ozz
```

## API sketch

```rust
use tork_anim::{sample_batch, AnimScratch, Instance};

let mut scratch = AnimScratch::new(skeleton.joint_count());
let instances = [Instance::single(0, 0.5)]; // clip 0 at t=0.5s
let mut matrices = vec![[0.0f32; 16]; skeleton.joint_count()];
sample_batch(&skeleton, &clips, &instances, &mut scratch, &mut matrices);
```

Conventions: right-handed, +Y up, column-major matrices with
translation in elements 12..14 — same layout the ozz shim
returns, so skinning code doesn't care which backend ran.

## Tests and bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs)

`cargo test` (default features): **9 passed** — skeleton
validation, rest-pose local→model, clip sampling + loop modes,
blend endpoints/midpoint, additive layer, two-bone IK reach /
bone-length preservation / pole side, unreachable stretch,
weight-0 no-op, batch sample+blend+missing-clip, quaternion
sanity.

`cargo run --release --example bench` (256 instances × 64
joints):

- sample+blend: **~2.10 ms/batch**
- sample+blend+two-bone IK: **~2.47 ms/batch**

## Native build status (honest)

ozz **was** built and run here, with one deviation: this VM's
CMake is 3.28 (< ozz 0.17.0's required 3.30), so the runtime
was compiled directly with `g++ -std=c++17 -O2` from the pinned
commit's sources (26 translation units: `src/base`,
`src/animation/runtime`, `src/geometry/runtime`, SSE2 math)
into a merged `libozz_animation.a`, installed as
`include/` + `lib/` in a scratch dir outside the repo. The
shim compiled against it via `build.rs`, and
`examples/ozz_smoke.rs` ran end-to-end against archive files
generated with ozz's offline builders: 4-joint skeleton loaded,
batch of 8 instances sampled (end joint (0,3,0) → (−2,1,0)
over the clip, matching the Rust model's convention), batch of
4 IK chains solved. A CMake install on a normal dev machine
remains to be exercised, as do Android/Windows/macOS builds.

## Honest limits

- Rust implementation: no keyframe compression (ozz's strength),
  no motion extraction/root-motion tracks, no skinning (output
  is matrices), tracks are whole-TRS keys (no separate
  translation/rotation/scale channels).
- Non-uniform scale composition is approximated component-wise,
  like ozz's SoaTransform; exact shear is not represented.
- Shim blend samples the *same* animation at two ratios
  (phase-offset blending). Two different clips need two assets
  blended on the Rust side, or a shim extension.
- `Instance` loop mode `Loop` wraps `t == duration` to 0 —
  use `Once` for exact end-pose sampling.
