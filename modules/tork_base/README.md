# tork_base — creature base automation (Rust)

Zero dependencies, edition 2021. The Palworld-flavoured half of
TorkEngine's world layer: captured creatures run a base while the
player is away, and the resulting state replicates cheaply.
All randomness is seeded and deterministic (splitmix64); there is no
entropy source.

Modules:

- `jobboard` — work-suitability assignment. Creatures carry a 0–5
  suitability per work kind (planting, watering, mining, crafting,
  hauling, powering, …); jobs carry priority and required level.
  The need solver runs first: exhausted creatures sleep (beds are
  limited), hungry ones eat (food stock is consumed), unmet needs
  idle and are reported instead of silently working. Remaining
  creatures are assigned greedily — highest-priority job first,
  best suitability wins, deterministic tie-breaks. `step` progresses
  work and burns satiety/energy. Haulage logistics plans loads
  split by carry capacity into trips with round-trip distance and
  ETA, fastest suitable carrier first.
- `capture` — capture probability from species base rate, remaining
  health (1.0× at full HP → 2.5× near faint), status effect
  (sleep/freeze 2.0×, paralysis 1.5×, poison/burn 1.2×), device
  tier, unaware/back bonus and level difference, clamped to
  [0.01, 0.95]. Attempts run four shake checks at `p^(1/4)` so the
  overall rate is exactly `p`; seeded, so replays reproduce.
- `breeding` — deterministic seeded inheritance: parental trait
  union (shared trait keeps the higher tier), seeded shuffle +
  per-trait inherit chance under a trait cap, mutation from a pool
  or tier shift, IV-style stats (parent A / B / average + jitter,
  0–31). Same parents + seed + config = same offspring, for
  replay/anti-cheat re-rolls. Mixed species flag as hybrid.
- `offscreen` — abstract production for unloaded bases: facilities
  consume/produce at rates scaled by staffing, shared power
  shortage and input stock; worker food upkeep with hungry-worker
  slowdown; chained facilities feed each other across hourly
  sub-steps; offline time credited up to a cap (default 72 h) so
  absence cannot mint unlimited goods. Reports produced/consumed,
  starved and power-limited facilities, per-facility utilisation.
- `replication` — dirty-flag delta replication. State is entries
  (entity id → field id → typed value); setting a field marks only
  that field dirty, and only on a bit-exact change. `encode_delta`
  emits only changed fields plus removal tombstones in a compact
  binary packet (LEB128 varints, zigzag ints, FNV-1a checksum) and
  clears the flags — an unchanged world is a 9-byte packet.
  `encode_full` snapshots for late joiners; `apply_delta` converges
  a replica without echoing. Malformed packets are rejected with
  typed errors, never panics.

## Sources

Ideas implemented in TorkEngine's own modular style; no code copied.

- Steele, Lea & Flood (2014). "Fast Splittable Pseudorandom Number
  Generators." *OOPSLA '14*. https://doi.org/10.1145/2660193.2660195
  — splitmix64 stream behind capture rolls and breeding.
- Fowler, Noll, Vo, Eastlake & Hansen, "The FNV Non-Cryptographic
  Hash Algorithm" (IETF). https://www.ietf.org/archive/id/draft-eastlake-fnv-25.html
  — FNV-1a 32 packet checksum.
- Fiedler, G. (2015). "Snapshot Compression." *Gaffer On Games*.
  https://github.com/mas-bandwidth/gafferongames/blob/HEAD/content/post/snapshot_compression.md
  — delta-against-baseline state replication framing (this crate
  uses dirty flags instead of acked baselines; see limits).
- Assignment is a deliberate greedy heuristic (priority ×
  suitability), not an optimal assignment solver (Hungarian /
  Kuhn–Munkres): base sizes are small and explainability ("why is
  this creature on this job?") beats marginal optimality.

## Honest limits

- **Greedy, not optimal.** Job assignment and haulage planning are
  deterministic heuristics; a globally better assignment can exist.
  One job per creature, one haul task per carrier per plan —
  re-plan as creatures free up. No pathfinding: haulage ETA is
  straight-line distance at a nominal walk speed.
- Need solving is threshold-based with instant eat/sleep recovery
  applied at assignment time; there is no sanity/mood system, no
  shift scheduling, and creatures do not choose jobs themselves.
- Capture/breeding formulas are original game-design parameters,
  not measurements of any existing game; trait/stat inheritance is
  a simplified model (no alleles, linkage or species-combo table —
  hybrid species resolution is the caller's data).
- Off-screen production is a rate model: no transport time between
  facilities, no spoilage, no breakdowns, and power is shared
  proportionally rather than by circuit priority.
- Replication has no ack/baseline tracking, relevancy filtering,
  quantization or interpolation: if a delta packet is lost, the
  sender does not know — the transport must be reliable, or the
  caller must periodically send `encode_full`. The FNV checksum
  detects corruption, it is not authentication.
