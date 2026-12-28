# tork_simd

Optional SIMD batch math for TorkEngine games. Deliberately not
inside tork_ecs: the ECS core is generic storage/scheduling with
no math types, and forcing glam into every ECS user would break
"Capability without Mandatory Complexity". Games opt in and feed
SoA columns (`Soa3`).

- `wide` f32x8 kernels (`integrate`, `distance2_batch`) with
  scalar twins as correctness reference. `wide` is
  Zlib OR Apache-2.0 OR MIT; it lowers to AVX2 only when the
  build enables it (`RUSTFLAGS="-C target-cpu=..."`), SSE2 pairs
  on baseline x86_64, and NEON on aarch64 (always enabled there).
  Runtime feature detection does not work with `wide` — the
  feature set is a build-time choice, so export presets must
  decide per target.
- `glam` (MIT OR Apache-2.0) Vec3A/Mat4 interop, re-exported so
  games pin one version.
- Tests: scalar-equivalence including tails, plus a proptest
  invariant suite (`cargo test`, 4 tests).

## Measured (dev VM, shared 1.5 CPU — noisy, ranges over repeats)

`cargo run --release --example bench`, 1M entities, x86_64
baseline build (SSE2 pairs; CPU has AVX2/AVX-512 but the build
did not enable them):

- distance2: wide 0.45–0.52 ns/entity vs scalar 0.80–1.24
  (roughly 2x, consistent across repeats).
- integrate: wide 0.94–1.85 vs scalar 0.70–1.45 ns/entity —
  inconclusive on this noisy VM; the kernel is memory-bound and
  the scalar loop auto-vectorises. No speedup is claimed for it
  until measured on a quiet machine / real device (NEON numbers
  need the phone or an arm64 runner; none are claimed here).
