# tork_flow — grid fluid (Rust)

Grid-based smoke/fire-style fluid, own implementation from the
published grid-fluid method — the same family of solver NVIDIA
Flow belongs to. Primary sources studied for this module
(ideas reimplemented in TorkEngine's own modular style, no code
copied):

- Jos Stam, "Stable Fluids", SIGGRAPH 1999 — semi-Lagrangian
  advection + projection splitting, unconditional stability.
  <http://graphics.cs.cmu.edu/courses/15-869-F08/lec/10/ns.pdf>
- Ronald Fedkiw, Jos Stam & Henrik Wann Jensen, "Visual
  Simulation of Smoke", SIGGRAPH 2001 — thermal buoyancy force
  and vorticity confinement on coarse grids.
  <http://web.stanford.edu/class/cs237d/smoke.pdf>
- Robert Bridson & Matthias Müller-Fischer, "Fluid Simulation",
  SIGGRAPH 2007 course notes — operator splitting, discrete
  divergence/pressure-gradient pairing, boundary conditions,
  Jacobi vs Gauss-Seidel trade-offs.

> **Licence caution:** NVIDIA Flow is proprietary NVIDIA software
> under its own licence. It is **not** a dependency of this
> module, is **never the default**, and none of its code is used
> or copied here. This crate is TorkEngine's own solver. Any
> future Flow integration would need its own licence review and
> an explicit opt-in toggle before it could ship.

What is in it:

- Collocated 3D grid carrying density, excess temperature (over
  ambient) and velocity, plus an obstacle mask (box/sphere/cell
  setters; solids clear density, zero velocity, and block
  advection sampling so smoke cannot be pulled through them).
- Semi-Lagrangian advection (backtrace + trilinear sample) for
  velocity, density and temperature — unconditionally stable,
  with explicit exponential dissipation/damping settings.
- Thermal buoyancy: hot fluid rises, dense smoke sinks
  (`a_y = k_T (T - ambient) - k_rho density`).
- Optional vorticity confinement (`eps * h * (N x omega)`)
  putting back small-scale swirl; strength 0 disables it.
- Box/sphere emitters adding density and heat per second, with
  optional injection velocity.
- Jacobi pressure projection for approximate incompressibility,
  with backward-difference divergence / forward-difference
  gradient so `div(grad(p))` is exactly the compact Laplacian
  being solved (no checkerboard null space); obstacles and the
  closed domain walls are Neumann boundaries.
- **Multithreaded step** (`FlowSettings::threads`, 0 = auto,
  1 = serial): every kernel — emitters, buoyancy, vorticity
  confinement, advection, each Jacobi sweep, dissipation,
  boundaries — is split into contiguous z-slabs over scoped
  threads. Jacobi is kept over Gauss-Seidel precisely because
  each new iterate reads only the old one, so output cells are
  independent. Arithmetic per cell is unchanged, so results are
  **bitwise identical at any thread count** (full-field test at
  1/2/3/4/auto threads). Grids under 32,768 cells stay serial
  (thread spawn would dominate); `effective_threads()` reports
  the capped count actually used. Reductions (`stats`,
  `mean_abs_divergence`) stay serial so summation order never
  depends on thread count. Scratch buffers (advection targets,
  curl, divergence, pressure pair, ~44 bytes/cell) are reused:
  stepping allocates nothing after the first step.
- Deterministic step: no randomness, no wall clock — same
  initial state and step sequence reproduce bit-for-bit.
  `step(dt)`, `step_batch(frames, dt)`, trilinear field
  sampling, and `stats()` (total/max density, max
  temperature/speed, kinetic energy, centre of mass).

API sketch:

```rust
use tork_flow::{Emitter, FlowGrid, FlowSettings, Vec3};

let mut grid = FlowGrid::new([24, 32, 24], 0.1, FlowSettings::default());
grid.set_obstacle_sphere(Vec3::new(1.2, 1.6, 1.2), 0.35, true);
grid.add_emitter(
    Emitter::sphere(Vec3::new(1.2, 0.3, 1.2), 0.25, 5.0, 4.0)
        .with_velocity(Vec3::new(0.0, 0.6, 0.0)),
);
grid.step(1.0 / 60.0); // threads: auto by default
let density = grid.sample_density(Vec3::new(1.2, 1.0, 1.2)); // render however
```

Tests: 11 (mass roughly conserved without dissipation + downwind
drift against projection return flow, mass decays with
dissipation, hot blob rises vs cold control, emitter adds
density/heat and plume rises, one-cell wall blocks wind-driven
smoke vs open control, projection reduces divergence, vorticity
confinement keeps swirl speed above plain advection, trilinear
sampling + obstacle mask, bitwise determinism, full-field
bitwise parallel-vs-serial at 1/2/3/4/auto threads,
effective-thread caps + small-grid serial).
Run: `cargo test --release`.

Bench (2026-12-27, this VM: AMD EPYC, 1.5 shared CPUs under
parallel load from other agents, dt = 1/60, default settings
incl. 30 pressure iterations, emitter plume, 60 frames after
warm-up): `cargo run --release --example bench`

| grid | cells | serial | auto (4 threads) |
|---|---|---|---|
| 24x32x24 | 18,432 | 11.9 ms/frame | serial (below threshold) |
| 32x48x32 | 49,152 | 51.2 ms/frame | 32.9 ms/frame |
| 48x64x48 | 147,456 | 112.4 ms/frame | 83.6 ms/frame |

Serial and parallel totals are identical (bitwise). Reruns on
this VM vary widely with neighbour load (serial alone swung
11.6–17.2 ms at 18k cells between runs) and the 1.5-CPU quota
caps parallel gain well below the thread count — re-measure on
target hardware before quoting. Scaling is ~linear in cell
count; the pressure projection dominates, and fewer Jacobi
iterations trade incompressibility for speed.

Honest limits: **CPU implementation**, multithreaded `f32` —
no GPU compute port yet (same math, queued); that port is
where game-scale grids become per-frame. Threads are spawned
per kernel via `std::thread::scope` (no persistent pool yet),
which is why small grids stay serial. Closed-box domain only
(no open/outflow boundaries), collocated grid (not
MAC/staggered), no fuel/combustion chemistry or temperature
colour ramp, no two-way rigid-body coupling, no rendering
(sample the fields however you like). Semi-Lagrangian advection
is diffusive: fine detail decays unless vorticity confinement
and resolution compensate.
