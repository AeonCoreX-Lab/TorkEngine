# tork_combat — martial combat timing layer (Rust)

Own implementation of wuxia combat feel/timing logic, zero
external dependencies.

**Position in the engine:** pure timing/logic layer. Forces and
velocities computed here are applied by the caller to bodies on
TorkEngine's default physics (Jolt); it never replaces the
physics backend and owns no clock — real dt is fed in.

## What it does

- **Hit-stop + micro time-dilation:** one eased time scale.
  Hit-stop (near-freeze on impact) overrides dilation
  (near-miss / perfect-parry slow-mo at e.g. 0.35x); scale snaps
  down instantly and eases back to 1.0. A weaker hit never
  shortens a longer freeze; dilation keeps running underneath.
- **Parry/deflect window:** perfect slice, normal active window,
  recovery; strikes judged Perfect / Normal / TooEarly /
  TooLate; mashing does not extend the window.
  `deflect_velocity` reflects incoming velocity about the
  defender's facing, scaled by parry quality.
- **Chi telekinesis constraint:** grab (mass-limited), hold via
  PD spring toward a hold point with gravity compensation so
  the body hovers, break on overstretch or force ceiling
  (snagged/too heavy), throw with mass-scaled velocity.
- **Acupressure status effects:** named points (leg meridian,
  qi gate, arm meridian, temple, breath) apply timed
  multipliers to move speed, chi regen, damage dealt, turn
  rate, stamina regen. Re-strike refreshes duration, never
  stacks magnitude; expiry events returned per tick.

## Honest limits

Timing/logic only: no hit detection, no animation, no damage
model, no AI reaction — the caller detects strikes and applies
outcomes. The chi hold is a spring force, not a hard constraint;
a body can lag, orbit or snag, and the break thresholds are
what keep that honest. All windows/durations/forces are tuning
seeds. CPU reference only — editor/GDExtension wiring is
queued, not present.

## Tests

`cargo test --release` — hit-stop freeze/ease-back, hit-stop
priority over dilation, parry judgement in all four outcomes,
mash protection, deflect reflection, chi hold force + gravity
compensation, too-heavy refusal, overstretch break,
mass-scaled throw, acupressure apply/combine/expire/refresh.
