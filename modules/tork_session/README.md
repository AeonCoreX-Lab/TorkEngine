# tork_session — net/save integration logic (Rust)

Zero dependencies, edition 2021. The logic layer between gameplay
state and the wire/disk: save/load, delta replication, interest
filtering, and the rollback snapshot ring hookup. **Socket
transport is `tork_net`** — this crate provides the wiring types
(`Transport` trait, opaque byte messages) and takes no dependency
on it, so it stays testable without sockets.

## Pieces

- **State** (`state.rs`): entity table (transform, velocity,
  health, flags, opaque `custom` blob) + named global blobs, with
  per-entity dirty flags and removal tombstones. Mutate through
  `upsert` / `mutate` / `remove` so dirty tracking stays correct.
- **Save/load** (`save.rs`): own binary format — magic
  `TORKSESS`, version, tick, entities, globals, CRC-32 trailer.
  Decoding validates magic/version/CRC before trusting counts;
  every read is bounds-checked with hard caps, so a corrupt file
  is an error, never a panic or a huge allocation.
- **Delta replication** (`replication.rs`): dirty-flag snapshots
  (`TORKDLTA`, versioned, CRC) carrying changed entities +
  removals + base tick. Applying a delta built on a tick the
  receiver is not at fails with `StaleBase` — request a full
  snapshot instead of silently diverging. Full snapshots apply at
  any tick.
- **Interest filtering** (`interest.rs`): radius filter plus a
  per-client `InterestSet` with enter/exit hysteresis, so
  boundary entities do not flicker. Interest deltas send entered
  entities even when not dirty, and exits as removals.
- **Rollback hookup** (`rollback.rs`): bounded per-tick snapshot
  ring whose blobs are save-format bytes — hand them to
  `tork_rollback`'s `DeterministicSim::save`/`load`. Checksums
  let peers verify agreement at a tick; evicted/missing/corrupt
  restores are explicit errors.
- **Session driver** (`session.rs`): per-tick calls tying it
  together — `advance_tick`, `full_snapshot_bytes`,
  `take_delta_bytes`, `delta_bytes_for` (per client),
  `apply_remote`, `save_bytes` / `load_bytes`, `rollback_to`.

## Wiring to tork_net

Implement `Transport` over a `tork_net::Connection`
(`send_reliable` / `send_unreliable`); the bytes are opaque to
the transport:

- client join / resync: full snapshot on the reliable channel;
- per tick per client: interest delta (unreliable if a lost delta
  just triggers a `StaleBase` resync, reliable if you prefer
  never resyncing);
- client on message: `session.apply_remote(&bytes)`.

## Honest limits

- Logic layer only: no sockets, matchmaking, NAT traversal,
  prediction or interpolation. `tork_rollback` owns rollback
  resimulation; this crate only supplies its snapshot blobs.
- Deltas send whole entities, not field-level packing (dirty
  flags record which field groups changed, for a future packer).
  No compression.
- CRC-32 detects corruption; it is not encryption or
  authentication. Do not expose saves/deltas to untrusted peers
  as a trust boundary.
- Save format version is checked, but there is no migration
  machinery yet: a future version must add explicit migration or
  old files fail with `UnsupportedVersion`.
- Interest is a single sphere per client (no zones/portals);
  dirty flags are shared across clients, so build every client's
  delta for a tick before `end_tick_replication()`.

## Tests

`cargo test --release` — 17 tests (1 CRC unit + 16 integration):
save round-trip, corruption/truncation/bad-magic/bad-version
rejection, dirty-flag tracking, delta sync + stale-base refusal
+ resync, interest radius/hysteresis/enter-exit deltas, rollback
ring eviction/overwrite/checksum, session rollback/load, and the
`Transport` wiring shape.
