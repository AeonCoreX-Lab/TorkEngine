# tork_replay — match replay & low-latency client layer for TorkEngine (Rust)

Zero external dependencies (std only), MIT (AeonCoreX). The design
follows the primary sources cited below; all code is TorkEngine's
own clean-room implementation — no code copied from any game,
engine, or codec.

## What's here

- **Match replay recording** (`recording.rs`, `codec.rs`): an
  append-only stream of input records, authoritative state
  snapshots, and timeline markers, encoded to a compact binary form
  (LEB128 varints, zigzag signed values, millimetre/millidegree
  quantisation) with a magic/version header and CRC-32 trailer.
  Decode validates everything before trusting it — corrupt or
  tampered files return `ReplayError`, never panic. Playback
  queries: inputs at a tick (re-simulation), latest snapshot at or
  before a tick (observer seek), markers, duration. Recording both
  inputs *and* snapshots is deliberate: inputs re-simulate,
  snapshots seek and verify.
- **Observer tools** (`observer.rs`): free-fly camera (yaw/pitch
  look with wrap/clamp, camera-local movement with speed scaling,
  frame-rate-independent smoothed follow, look-at) and x-ray
  outline selection (All / EnemiesOnly / TeammatesOnly / Off,
  team-relative colour categories, dead/range filtering,
  nearest-first sorting). Observers are trusted and see everyone —
  the exact opposite policy from `tork_compnet`'s anti-wallhack
  culling for players; enabling x-ray only on observer clients is
  the game's policy to enforce.
- **Low-latency input queue + anti-lag pacing** (`input_queue.rs`):
  sub-frame polling samples carry microsecond timestamps; at frame
  time the freshest sample wins, look deltas from superseded polls
  are summed so no mouse movement is lost, and the queue is
  depth-limited so stale input is dropped, never queued. The frame
  pacer bounds the render queue (default 1 frame in flight),
  returns Wait instead of letting the CPU run ahead into queued
  latency, and DropStale after hitches.
- **Voice packet framing** (`voice.rs`): packetizer at Opus frame
  durations (2.5/5/10/20/40/60 ms), wrapping sequence numbers,
  sample-count timestamps, RMS silence flagging for DTX, an own
  12-byte wire header, and a jitter buffer with reorder, loss
  counting, and sequence-wrap handling.

## Honest limits

- **No Opus codec.** The payload is opaque bytes (raw PCM here so
  framing is testable end-to-end). Frame sizes/timestamps match
  what a real Opus encoder expects; plugging one in is the
  deployment's job. The wire header is TorkEngine's own, not RTP.
- Replay records are held in memory; compression, disk streaming,
  and seek indices for multi-hour files are above this layer.
  Re-simulation determinism is the simulation's property — this
  format only preserves the inputs and snapshots faithfully.
- The pacer/input queue decide *when* and *which sample*; they do
  not poll devices, present frames, or control GPU/driver queues.
  Compositor and display latency are outside any engine crate.
- X-ray selection is logic only — outline rendering is the
  engine's, and the trust policy (observers only) is the game's.

## Sources (primary / official)

Design input only; no code or assets taken from any of these.

- Riot Games, "Peeking into VALORANT's Netcode" — 128-tick
  server-authoritative simulation, minimal buffering, rewind to
  the shooter's view time:
  https://technology.riotgames.com/node/111
- Valve Developer Community, "Source Multiplayer Networking" —
  tick simulation, snapshot/interpolation model, lag-compensation
  history: https://developer.valvesoftware.com/wiki/Source_Multiplayer_Networking
- Glenn Fiedler, "Snapshot Interpolation" and "Deterministic
  Lockstep" (Gaffer On Games) — why replays record inputs plus
  snapshots, and the determinism caveat:
  https://gafferongames.com/post/snapshot_interpolation/
  https://gafferongames.com/post/deterministic_lockstep/
- NVIDIA, Reflex low-latency technology — pacing the CPU so it
  does not run ahead, effectively eliminating the render queue,
  sampling input closer to frame submission:
  https://www.nvidia.com/en-us/geforce/news/reflex-2-frame-warp-available-now-in-the-finals/
- IETF RFC 6716, "Definition of the Opus Audio Codec" — frame
  durations 2.5–60 ms, 20 ms real-time guidance (§2.1.4):
  http://www.rfc-editor.org/rfc/rfc6716.txt
- IETF RFC 7587, "RTP Payload Format for the Opus Speech and
  Audio Codec" — packetisation, up to 120 ms per packet:
  https://ftp.kaist.ac.kr/rfc/rfc7587.txt

## Test

```sh
cargo test
```
