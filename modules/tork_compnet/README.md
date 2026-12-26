# tork_compnet — competitive FPS server layer for TorkEngine (Rust)

The server-side pieces a Valorant-style tactical shooter needs, as
clean-room TorkEngine implementations of the well-known ideas.
Zero external dependencies (std only), MIT (AeonCoreX). Time is
caller-driven everywhere; nothing reads the wall clock.

## What's here

- **128-tick clock + sub-tick timestamps** (`clock.rs`): fixed
  128 Hz simulation accumulator with a spiral-of-death cap and exact
  rational tick boundaries (no drift over a long match). Inputs carry
  microsecond `SimTime` stamps, so a shot between two ticks is
  validated at its true moment, not snapped to a tick.
  `validate_stamp` rejects future-stamped and too-old inputs.
- **Lag-compensation rewind** (`lagcomp.rs`): per-player hitbox
  history ring buffers (64 snapshots ≈ 500 ms at 128 Hz). A shot is
  validated by rewinding every other player to the shot moment —
  interpolating between bracketing snapshots — and ray-testing the
  rewound hitboxes; nearest hit wins, headshot multipliers ride on
  the hitbox. Rewind is capped (default 200 ms): older shots are
  *rejected*, not clamped, so inflating latency past the cap gains
  nothing. Wall occlusion composes via the caller's static-geometry
  hit distance.
- **Anti-wallhack visibility culling** (`visibility.rs`): a wallhack
  can only render what the client receives, so hidden players' state
  is never sent. Two composed filters: a PVS (potentially visible
  set) ground-plane grid — bakeable from wall boxes by centre
  sampling, hand-tunable per cell pair — and an exact line-of-sight
  segment test against wall boxes. `cull_for_client` returns only
  the players that may be replicated to that client; teammates can
  be exempted via `always_send` (a deliberate design reveal).
- **Deterministic spray + counter-strafe accuracy** (`spray.rs`):
  seeded spray patterns (climb, then sway; first shot accurate)
  generated identically on client and server, with burst decay/reset
  recovery. Movement accuracy scales with speed; counter-strafing
  (input against velocity) decelerates far faster than friction, so
  it reaches the accurate-speed threshold in a few ticks. Crouch
  tightens spread; airborne is never accurate.
- **Geometry** (`geom.rs`): vectors, rays, sphere/capsule/AABB
  hitboxes with ray intersection and interpolation.

## Honest limits

- This crate **decides and validates**; it does not move bytes
  (that's `tork_net`), simulate physics, synchronise client clocks,
  or render. Shot stamps must already be translated into server
  simulation time by the game's clock-sync layer.
- **Hitscan only.** Projectile travel time and material penetration
  are game systems above this layer.
- Visibility culling is a decision layer, not a guarantee: sound,
  shadows, abilities, or any other replicated system can still leak
  position if the game sends them unculled. PVS centre-sampling can
  over-cull around corners; culling is deliberately conservative
  (when in doubt, send) because pop-in is a gameplay bug.
- Spray/accuracy constants are tunable model values, not copied
  weapon data from any game. No game assets, patterns, or code from
  Valorant or any other title are used.

## Sources (primary / official)

Design input only; no code, weapon data, or assets taken from any
of these — every implementation here is TorkEngine's own.

- Riot Games, "Peeking into VALORANT's Netcode" — 128-tick
  server-authoritative simulation, peeker's-advantage arithmetic,
  minimal client/server buffering, rewinding the world to what the
  shooter saw: https://technology.riotgames.com/node/111
- Riot Games, "Demolishing Wallhacks with VALORANT's Fog of War" —
  the server withholds hidden enemies' positions so a wallhack has
  nothing to render; line-of-sight relevancy checks and
  precomputed visibility: https://technology.riotgames.com/node/108
- Valve Developer Community, "Source Multiplayer Networking" —
  tick simulation and lag compensation (history of recent player
  positions; command execution time = server time − packet latency
  − client view interpolation):
  https://developer.valvesoftware.com/wiki/Source_Multiplayer_Networking
- Yahn Bernier (Valve), "Latency Compensating Methods in
  Client/Server In-game Protocol Design and Optimization" (2001) —
  the foundational lag-compensation paper behind the Source model,
  via the Valve Developer Community.
- Valve, Counter-Strike 2 sub-tick announcement (2023) — servers
  know the exact instant motion starts, a shot is fired, or a
  grenade is thrown, instead of rounding inputs to tick boundaries;
  the model for this crate's sub-tick timestamps.
- Seth Teller's visibility research (1991–92) and id Software's
  Quake PVS — precomputed potentially-visible sets per cell/leaf,
  the classic origin of the PVS grid filter used here.

## Test

```sh
cargo test
```
