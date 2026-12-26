# tork_fluid — particle fluid (Rust)

SPH-style particle fluid solved with Position Based Fluids
(Macklin & Mueller, "Position Based Fluids", SIGGRAPH 2013),
own implementation from the published equations — no external
fluid SDK is a dependency or a default, and no other project's
code was copied.

What is in it:

- Spatial-hash neighbour search (cell = kernel radius, stable
  sort by packed cell key, fixed 27-cell scan order), so results
  are deterministic for a fixed step sequence.
- Poly6 density kernel + spiky gradient; rest density derived
  from the discrete lattice sum, so a settled lattice has ~zero
  density constraint by construction.
- Density-constraint iterations with Lagrange multipliers,
  artificial pressure (`s_corr`) against tensile clumping,
  XSPH viscosity, optional vorticity confinement.
- Exact axis-aligned boundary box (clamped every iteration,
  not a penalty force) and rate-based disc emitters with
  seeded deterministic jitter and a particle cap.
- Batched stepping: `step(dt)` splits a frame into substeps
  (default 4 substeps x 2 iterations), `step_batch(frames, dt)`
  advances many frames in one call.
- Diagnostics via `stats()`: particle count, average
  neighbours, mean/max density error, kinetic energy, max speed.

API sketch:

```rust
use tork_fluid::{BoundaryBox, Fluid, FluidSettings, Vec3};

let mut fluid = Fluid::new(FluidSettings::default());
fluid.set_boundary(Some(BoundaryBox::new(
    Vec3::ZERO,
    Vec3::new(1.0, 0.6, 0.4),
)));
fluid.add_block(Vec3::new(0.025, 0.025, 0.025),
                Vec3::new(0.375, 0.375, 0.375));
fluid.step(1.0 / 60.0);
let positions = fluid.positions(); // render however you like
```

Tests: 8 (kernel support/rest density, spatial hash vs brute
force, settled-block stability + containment, dam-break spread
+ volume-ish density + energy decay, bitwise determinism with
an emitter, emitter rate/cap, viscosity damping, free fall).
Run: `cargo test --release`.

Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs under
parallel load, dt = 1/60, default settings, dam-break block):
`cargo run --release --example bench`

- 1,000 particles: 13.6 ms/frame, 27.3 avg neighbours
- 4,096 particles: 62.8 ms/frame, 29.2 avg neighbours
- 8,000 particles: 123.4 ms/frame, 30.1 avg neighbours
- 15,625 particles: 253.6 ms/frame, 30.5 avg neighbours

Scaling is ~linear in particle count; mean density error
0.023-0.032 in these runs. Absolute numbers are inflated by
the shared/throttled VM — re-measure on target hardware before
quoting them elsewhere.

Honest limits: single-threaded CPU `f32`; one AABB boundary
only (no mesh collision or rigid-body coupling yet); no
surface reconstruction (positions/velocities out); no GPU
compute port yet (same math, queued); free-surface particles
have the usual PBF under-density, so surface tension is
approximate. Parallel/GPU port is the obvious next step for
game-scale particle counts.
