# tork_rollback — deterministic rollback netcode core (Rust)

Own implementation of the published rollback-netcode concepts
(input delay, prediction by repeating the last confirmed input,
snapshot restore + resimulation on misprediction — the approach
popularised by GGPO-style fighting-game netcode). No GGPO code was
copied. Zero external dependencies.

**Position in the engine:** sits above/alongside TorkEngine's
default physics (Jolt). A session drives whatever deterministic
sim the game defines through the `DeterministicSim` trait (opaque
state blobs + per-player inputs + checksum); it never replaces
the default physics backend.

## What it does

- **Snapshot ring buffer:** frame-indexed opaque state blobs with
  FNV-1a checksums, bounded capacity, explicit `Evicted` /
  `Missing` / `Corrupt` errors instead of silent wrong restores.
- **Session driver:** local input delay (delay-window frames use
  the default input, confirmed from the start), remote prediction
  (repeat last confirmed), rollback + resimulation when a
  confirmed input contradicts the prediction, stats (rollbacks,
  resimulated frames, max depth, prediction hit/miss).
- **Replay:** record initial state + per-frame inputs + per-frame
  checksums; playback verifies and reports the *first* divergent
  frame with expected vs actual checksum.

## Honest limits

- The caller's sim must actually be deterministic and its
  save/load must round-trip exactly; checksums detect divergence,
  they cannot prevent it. Floating-point sims must be careful
  (same build/platform, no hash-map iteration order, no wall
  clock) — that discipline is the game's responsibility.
- No networking transport, matchmaking, or input compression:
  inputs arrive via `add_remote_input`, however the caller moves
  them. No spectator/delayed-confirmation mode yet.
- FNV-1a is a divergence detector, not a security checksum.
- Not yet wired into the editor/GDExtension layer.

## Tests

`cargo test --release` — ring eviction/corruption paths, correct
prediction without rollback, late remote inputs converging
bit-exactly to the authoritative run after rollbacks, input-delay
behaviour, beyond-window safety, replay verification and exact
divergence-frame detection, checksum sensitivity.
