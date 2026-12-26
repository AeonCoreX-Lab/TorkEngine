# tork_persist — persistent world + encounter director (Rust)

Zero-dependency persistent-world model for TorkEngine: corpses and
dropped items that decay, sector-keyed storage, reputation/honor,
a context-aware ambient encounter director, and limb hit-zone
damage with entry/exit wound records.

## How it works

- **Corpses/items** (`corpse`): decay stages Fresh → Rotting →
  Skeletal → Dust by game-hour age (items weather far slower).
  Scavenger attraction peaks while rotting; `scavenger_pressure`
  sums nearby corpses with distance falloff for the director.
  Looting works once and not from dust.
- **Sectors** (`sector`): bodies live in a grid sector keyed by
  position, so streaming/saves touch only nearby sectors.
  `nearby` checks overlapped sectors then exact distance;
  `purge_dust` removes fully decayed bodies and empty sectors.
- **Reputation** (`reputation`): global honor and per-faction
  standing in [-100, 100], honor bands (Villain…Hero), hostile
  threshold, slow drift back toward neutral.
- **Encounter director** (`encounter`): reaction weights
  (greet/wary/fear/attack) from honor band, appearance
  (clean/dirty/bloodied/masked/uniformed), weapon drawn (group
  size matters), faction standing and scavenger pressure; plus an
  ambient spawn table (travellers/scavengers/patrol/ambush/none)
  shifted by the same context. Rolls take a caller-supplied
  uniform value, keeping the crate RNG-agnostic and deterministic.
- **Limb damage** (`limb`): per-limb health with vulnerability
  multipliers, entry/exit wound records (penetration decides
  through-and-through), bleeding with clotting, bandaging, blood
  pool, crippled limbs, movement factor, and body state
  (Healthy/Wounded/Crippled/Unconscious/Dead).

## Honest limits

Data/model layer only: no save-file serialisation format is
imposed (encode sector blobs with the engine's serial module), no
spawning or rendering, decay thresholds are fixed constants, and
encounter weights are hand-tuned, not learned or playtested.
Wound positions are body-local points, not mesh-accurate hits.

## Tests

`cargo test --release` — decay stages and scavenger pressure,
loot-once/dust rules, sector keys/nearby/purge, reputation bands
and decay, encounter weights by context, ambient table shifts,
limb wounds/bleeding/bandage/crippling, fatal bleeding.
