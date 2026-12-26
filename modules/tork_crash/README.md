# tork_crash — vehicle crash deformation (Rust)

Own implementation, zero external dependencies. Gameplay crash
damage in three parts:

- **Vertex deformation** (`src/deform.rs`): an impact (point,
  direction, radius, depth — supplied by the caller's physics
  step) pushes nearby vertices along the impact direction with a
  smooth quadratic falloff, scaled by panel stiffness. Dents
  accumulate permanently across impacts and are hard-clamped to a
  maximum depth per vertex. `repair(fraction)` lerps dents back
  out. The impact report (affected count, max dent, absorbed
  displacement) is a hook for audio/particles.
- **Breakable joints** (`src/joint.rs`): force/torque limits with
  a combined stress ratio. Past the limit the joint breaks
  instantly; sustained load above the yield fraction accumulates
  fatigue damage until failure. Remaining-strength fraction is
  exposed for creak/wobble feedback.
- **Damage zones** (`src/zones.rs`): named spherical zones
  (engine, fuel, cabin, wheels...) with health, linear-falloff
  damage from impact points, Intact/Damaged/Critical/Destroyed
  states, and a health-weighted overall integrity figure.

## Tests (8, all passing)

Falloff shape (near dents more than far, outside untouched),
permanent accumulation + max clamp, stiffness scaling + repair,
instant joint failure, fatigue accumulation to failure and
combined force+torque overload, zone falloff/state transitions,
destruction + repair, degenerate-input no-ops.

## Honest limits

- Cosmetic/gameplay deformation, not crash physics: no material
  model, no crumple-zone energy management, no self-collision, no
  structural load paths. Dent depth is whatever the caller passes;
  converting impact energy to depth is game tuning.
- Vertices move independently — no mesh smoothing, normal
  recomputation, tearing, or detached-part spawning. A dented mesh
  keeps its topology; normals are the renderer's problem.
- Deformation is body-local and one-way: dents do not feed back
  into the collision shape unless the caller rebuilds it.
- Joint fatigue is a linear damage accumulator, not an S-N curve;
  zone falloff is linear in distance, not shaped by armour or
  impact angle.
- No Godot node wrapper yet; the caller maps physics contacts
  (default physics Jolt) to impact calls.

Queued: normal recomputation helper, detached-part spawn events,
per-vertex stiffness from a paint mask.
