# tork_flow — grid fluid (Rust)

Grid-based smoke/fire-style fluid, own implementation from the
published grid-fluid method (Stam, "Stable Fluids", SIGGRAPH
1999; Fedkiw, Stam & Jensen, "Visual Simulation of Smoke",
SIGGRAPH 2001, for buoyancy/vorticity confinement) — the same
family of solver NVIDIA Flow belongs to.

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
- Deterministic step: fixed loop order, no randomness, no wall
  clock — same initial state and step sequence reproduce
  bit-for-bit. `step(dt)`, `step_batch(frames, dt)`, trilinear
  field sampling, and `stats()` (total/max density, max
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
grid.step(1.0 / 60.0);
let density = grid.sample_density(Vec3::new(1.2, 1.0, 1.2)); // render however
```

Tests: 9 (mass roughly conserved without dissipation + downwind
drift against projection return flow, mass decays with
dissipation, hot blob rises vs cold control, emitter adds
density/heat and plume rises, one-cell wall blocks wind-driven
smoke vs open control, projection reduces divergence, vorticity
confinement keeps swirl speed above plain advection, trilinear
sampling + obstacle mask, bitwise determinism).
Run: `cargo test --release`.

Bench (2026-12-26, this VM: AMD EPYC, 1.5 shared CPUs under
parallel load, dt = 1/60, default settings incl. 30 pressure
iterations, emitter plume): `cargo run --release --example bench`

- 24x32x24 (18,432 cells): 15.1 ms/frame
- 32x48x32 (49,152 cells): 38.2 ms/frame
- 48x64x48 (147,456 cells): 115.3 ms/frame

Scaling is ~linear in cell count. Absolute numbers are inflated
by the shared/throttled VM — re-measure on target hardware
before quoting them elsewhere. The pressure projection is the
dominant cost; fewer Jacobi iterations trade incompressibility
for speed.

Honest limits: **CPU reference implementation**, single-threaded
`f32` — no GPU compute port yet (same math, queued); that port
is where game-scale grids become per-frame. Closed-box domain
only (no open/outflow boundaries), collocated grid (not
MAC/staggered), no fuel/combustion chemistry or temperature
colour ramp, no two-way rigid-body coupling, no rendering
(sample the fields however you like). Semi-Lagrangian advection
is diffusive: fine detail decays unless vorticity confinement
and resolution compensate.
