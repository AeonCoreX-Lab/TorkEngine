# tork_traversal — parkour & grapple traversal logic (Rust)

Zero dependencies. Pure decision logic: the engine layer (Jolt
physics by default in TorkEngine, or any raycaster) supplies
raycast results and integrates movement; this crate decides what
the character may do. No physics queries, animation, or input
handling live here, which keeps the logic deterministic and
testable without a physics world. Editor/character-controller
wiring is queued separately.

Modules:

- `parkour` — vault, ledge-grab, and wall-run eligibility from
  raycast inputs (height windows, reach, face/top normal checks,
  minimum wall-run speed, closer-wall preference in corridors),
  plus a state machine (`Grounded / Airborne / Vaulting /
  LedgeHang / WallRun / Grappling`) with vault-arc geometry,
  mantle-on-jump from a hang, drop, wall-jump exit, and a
  wall-run duration cap. Vault has priority over wall-run/ledge
  when running into a low obstacle.
- `anchor` — dynamic grapple anchor finder: hard rejection for
  occluded, out-of-range, below-player, or outside-the-aim-cone
  candidates; weighted scoring for facing, ideal height above
  the player, mid-range distance, and alignment with current
  velocity (momentum preservation); moving anchors scored down;
  stable tie-breaking by id.
- `grapple` — pendulum swing solver as a rope constraint, not a
  spring: slack rope means free fall, taut rope projects position
  onto the anchor sphere and removes only the outward radial
  velocity, so tangential momentum is preserved and speed builds
  through the bottom of the arc. Reel in/out with clamps, pump
  input, release boost, internal sub-stepping for stability, and
  a specific-energy helper used by the tests.
- `socket` — prop-to-physics socket states: `Static` (wakes only
  past an impulse threshold), `Dynamic` (live body; settles back
  to static after slow + grounded for a settle time so it can
  leave the solver), `Held` (mass limit, catch-speed limit,
  impulses ignored, throw on release).

## Honest limits

- **Logic only.** No raycasting, collision, character controller,
  animation, IK hand/foot placement, or camera work. Eligibility
  answers are only as good as the raycasts the caller supplies
  (e.g. a vault needs both the face hit and the top hit).
- The swing is a point mass on a rigid rope: no rope wrapping
  around geometry, no rope-vs-world collision, no two-rope or
  elastic behaviour, and the anchor is assumed fixed unless the
  caller moves it between steps.
- Wall-run does not model wall curvature, gravity scaling during
  the run, or exit-velocity shaping; those are controller tuning.
- Prop socket tracks state, not bodies: sleeping/waking the real
  physics body, hand attachment transforms, and networking
  ownership are engine-layer work, queued.
- Thresholds are tuned defaults, not validated against a real
  character capsule or level geometry yet.
