# tork_flight — flight-sim profile (Rust)

Own implementation, zero external dependencies. The flight-sim
profile pieces that do not need an external flight model:

- **Blade-element aerodynamics** (`src/aero.rs`): each lifting
  surface computes its own angle of attack from the local airflow,
  a lift curve with stall falloff, parasite + induced + separated
  drag, and force/torque about the body origin. Control surfaces
  are surfaces with deflected chord/normal axes; summing surfaces
  (`evaluate_all`) gives the total aero load.
- **Floating origin** (`src/origin.rs`): authoritative world
  positions in f64, local frame in f32, origin rebased (snapped to
  a 1024 m grid) when the focus strays past a threshold, so local
  precision does not degrade at planetary distances.
- **Atmosphere parameters** (`src/atmosphere.rs`): Earth-like
  Rayleigh/Mie sea-level coefficients, exponential scale heights,
  vertical optical depth, Rayleigh and Henyey-Greenstein phase
  functions, and spherical-planet horizon geometry (distance, dip,
  curvature drop).
- **Build-profile descriptor** (`src/profile.rs`): JSBSim (LGPL,
  exact terms unverified) and Cesium Native (Apache-2.0 expected,
  unverified) recorded as optional, verify-before-link, and never
  default-enabled. Default physics stays Jolt; exactly one
  renderer. `validate()` enforces that policy mechanically. This
  module links neither library.

## Tests (8, all passing)

Level-flight lift/drag directions, lift growth with AoA pre-stall,
stall CL drop + CD rise, zero-airspeed and symmetric-surface
torque cancellation, floating-origin rebase/roundtrip, atmosphere
density decay and channel ordering, horizon geometry, and the
build-profile policy (externals optional/off, Jolt default, one
renderer).

## Honest limits

- Coefficient-curve blade element, not CFD and not a certified
  flight model: no compressibility/transonic effects, no ground
  effect, no propwash or slipstream, no unsteady/hysteresis
  effects, post-stall is a linear CL falloff.
- Surfaces are independent: no downwash interaction between wing
  and tail, no spanwise flow. Caller supplies local airflow per
  surface if it wants rotational velocity included.
- Atmosphere is a fixed Earth-like preset for rendering: no
  weather, humidity, aerosol variation, or refraction; optical
  depth is the vertical integral only, not a view-ray march.
- Floating origin moves coordinates only; physics/rendering
  integration (shifting bodies, particles, audio) is the caller's
  job, using the returned shift.
- JSBSim/Cesium licences are **not verified from source** here;
  verify before ever linking either. Nothing in this module
  depends on them.

Queued: Godot node wrapper, control-surface deflection helper,
density-vs-altitude table shared with the renderer sky.
