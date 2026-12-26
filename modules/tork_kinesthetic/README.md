# tork_kinesthetic — kinesthetic soldier interactions (Rust)

Close-quarters infantry interactions, own implementation, zero
external dependencies, deterministic.

**Position in the engine:** pure logic layer — state machines and
solvers that the animation, character-controller and networking
layers read from. It owns no skeleton, no physics body and no
socket, and never replaces TorkEngine's default physics (Jolt).

## What it does

- **Drag-revive** (`revive.rs`): grab → drag → revive channel,
  with bleed-out (half-rate drain while dragging, paused during
  the channel), heavy-damage interrupt (progress halved, cooldown
  back to dragging), grip-loss when the victim snags, and release.
  The channel runs at **half rate while dragging and full rate
  rooted**, so drag-to-cover-and-revive is one action with a
  speed/safety trade. Rescuer speed factors per state included.
- **IK hand attachment**: hand targets on the victim's shoulder
  straps with down-and-out elbow hints and a reach/stretch grip
  check, plus an analytic two-bone IK solver (law of cosines,
  pole-vector bend plane, reach clamping) returning the elbow
  position for the animation layer.
- **Weapon mounting solver** (`mount.rs`): over a `CoverRaycast`
  abstraction the game implements on its physics scene. Probes
  for a ledge in front of the soldier (top surface, usable drop
  below eye, clear line of fire for the weapon length), scores
  stability by height/flatness, measures the yaw arc with side
  probes, classifies low ledges as bipod mounts, and falls back
  to a wall-edge mount (diagonal chest probes + clear eye ray).
  Wall-in-face and open ground correctly return `None`. A
  slab-method `AabbCover` raycaster is included for tests and
  grey-box cover.
- **Crouch-sprint / combat roll** (`locomotion.rs`): crouch-sprint
  is faster than walking at a low capsule height but drains
  stamina fastest; the roll locks direction at launch, costs
  stamina up front, cannot fire, and has a mid-roll evasion
  window (0.25 damage factor) between vulnerable launch/recovery.
  Sprinting to empty triggers exhaustion with recovery hysteresis.
  Speed / capsule height / noise factor reported per state.
- **Vehicle hitch-ride** (`hitch.rs`): rider pose stored in
  vehicle-local space; world pose is parent ∘ local compose, so
  hull motion is inherited exactly. Attach keeps the current
  world pose or snaps to a seat offset; shuffle clamps to a seat
  radius; detach returns world pose + vehicle velocity + push-off.
  Network snapshots carry the local pose only, delta-encoded
  against a baseline (centimetre position, milliradian yaw;
  vehicle change forces a full snapshot), and interpolation
  blends in local space then composes with the *current* hull
  transform — hull motion is never interpolated twice.

## Research basis (ideas studied, code written from scratch)

- EA / Battlefield Studios, "Battlefield Labs — Destruction"
  community update and "Five Tips for BF Veterans" (Kinesthetic
  Combat System): drag-while-reviving to cover, weapon mounting
  on ledges and 90° wall surfaces for stability, crouch-run
  faster than walking at a lower profile.
  <https://www.ea.com/games/battlefield/battlefield-6/news/five-tips-for-bf-veterans>
- Glenn Fiedler, "Snapshot Compression", *Gaffer On Games*:
  baseline + delta encoding and position quantisation for
  snapshot state. <https://gafferongames.com/post/snapshot_compression/>
- Yahn Bernier (Valve), "Latency Compensating Methods in
  Client/Server In-game Protocol Design and Optimization"
  (GDC 2001): snapshot interpolation between bracketing states.
  <https://developer.valvesoftware.com/wiki/Latency_Compensating_Methods_in_Client/Server_In-game_Protocol_Design_and_Optimization>
- Unreal Engine documentation, "Attaching Actors": hard attach
  guarantees a fixed relative transform to the base; keep-world
  vs keep-relative attachment rules.
  <https://docs.unrealengine.com/udk/Three/AttachingActors.html>
- Two-bone IK is the standard closed-form law-of-cosines
  triangle solve with a pole vector selecting the bend plane
  (textbook analytic IK; implemented here directly from the
  geometry).

No code was copied from any of these; mechanics and maths were
studied and re-implemented in TorkEngine's modular style.

## Honest limits

Rules and targets, not animation: blending, foot IK, sway curves
and hit reactions belong to the animation layer, and hand targets
assume the victim aligns behind the drag direction. Mounting
probes a few fixed rays — thin, sloped or cluttered cover can be
missed, and there is no lean/peek. Locomotion reports factors;
it does not move a capsule or check headroom when standing up.
Hitch-riding is a rigid attachment (no suspension bob, no
impact ragdoll, seat collision is the caller's) and the delta is
a pose encoding, not a transport — ack/baseline tracking belongs
to the net layer. All timings/speeds are tuning seeds. CPU
reference logic only — editor/GDExtension wiring is queued, not
present.

## Tests

`cargo test --release` — grab reach/idle rules, drag→rooted
revive, half-rate drag-revive vs rooted, interrupt halving +
cooldown, bleed-out slowed by dragging, grip loss, hand targets
+ overstretch, two-bone IK lengths/pole side/unreachable clamp,
ledge mount, bipod classification, open-ground none, wall-edge
mount, wall-in-face rejection, crouch-sprint speed/profile/
drain, roll direction lock + evasion window + exit-to-crouch,
exhaustion hysteresis, hitch motion inheritance, detach velocity,
shuffle clamp, snapshot delta roundtrip + vehicle-change refusal,
local interpolation composed with current hull, transform
compose/inverse roundtrip.
