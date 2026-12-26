# tork_destruction — tactical apple-core destruction (Rust)

Battlefield-style building destruction, own implementation, zero
external dependencies, deterministic.

**Position in the engine:** pure logic layer. This module decides
*what breaks, what falls, and what cover remains*; TorkEngine's
default physics (Jolt) simulates the falling pieces and the
renderer shows cracks/dust/rubble. It never replaces the physics
backend. Complementary to `tork_structure` (stress graph) and
`tork_fracture` (chunk geometry).

## What it does

- **Layered per-part health** (`part.rs`): each part is a stack of
  material layers, outermost first — plaster skin over brick/
  concrete/steel structure. Damage eats the outer layer first;
  overkill carries inward scaled by the damage kind's penetration
  (bullet 0.35, melee 0.15, impact 0.85, explosive 1.0) and each
  material's resistance (plaster 0.5 … steel 4.5). A plaster-
  stripped wall still bears load while its structural layer lives.
- **Indestructible core nodes**: stairwell/frame spine parts that
  absorb all damage (`CoreImmune` event), never collapse, and act
  as support roots — the apple core. Strip a building completely
  and the core still stands as cover and a vertical route.
- **Support-graph collapse** (`building.rs`): parts rest on parts
  or the ground; losing the chain to ground/core cascades in one
  deterministic, sorted evaluation. `integrity()` reports the
  non-core fraction still standing.
- **Fracture seam warnings**: health fraction crossing 66% /
  33% downward emits `SeamWarning` (Hairline / Critical) once per
  threshold — hooks for crack decals, creak audio, AI reactions.
- **Rubble-pile cover** (`rubble.rs`): collapsed volume becomes a
  ground pile; height rates cover (Low ≥ 0.4 m, Crouched ≥ 0.9 m,
  Standing ≥ 1.4 m). Nearby piles merge (volume adds, centre
  shifts, height recomputes). Placement is a volume-weighted
  centroid plus deterministic hash scatter — same collapse, same
  pile on every client.
- **Debris + budgeter/LOD pool** (`debris.rs`): ballistic chunks
  with flying and landing collateral damage (mass × speed, shock
  radius falloff). Pool budget evicts smallest first (small expire,
  large merge to static cover); small debris expires in ~4 s,
  medium ~15 s, large never — it merges static once settled. LOD
  by camera distance: full < 30 m, quarter-rate integration
  < 80 m, culled beyond (age only, snapped to rest). Seeded burst
  spawning is deterministic.

## Research basis (ideas studied, code written from scratch)

- EA / Battlefield Studios, "Battlefield Labs — Destruction"
  community update (22 April 2025): buildings "apple-core" as
  they break down, leaving the core exposed with rubble and
  debris piling around it; surfaces visually degrade before
  breaking; rubble remains on the battlefield as usable cover;
  collateral damage from debris is a designed factor; smaller
  impacts (bullets) contribute to a wall already damaged by
  explosives. <https://www.ea.com/games/battlefield/news/battlefield-labs-destruction>
- Volition's Geo-Mod 2.0 (*Red Faction: Guerrilla*), developer
  tech interview: structural stability evaluated continuously
  as objects take damage, load from supported mass compared
  against material strength, creaking/groaning audio as stress
  rises, collapse when the final connection goes.
  <https://www.digitalfoundry.net/articles/digitalfoundry-red-faction-guerrilla-big-bang-theory-article>

This module takes the *design* lessons (persistent core, staged
surface degradation with warning signs, rubble-as-cover, debris
collateral, support-chain collapse) and implements them as its
own layered-health + support-graph model; no code or assets from
either source are used. Stress/load-capacity solving in the
Geo-Mod sense is deliberately left to `tork_structure`.

## Honest limits

Parts are boxes with scalar layered health — no per-hit hole
geometry or cut-outs, no stress/fatigue/buckling model (use
`tork_structure` alongside for load-driven failure), and support
is "any one live chain" with no load-capacity check per support.
Debris is ballistic points over a single flat ground height: no
chunk-vs-chunk collision, no rotation/tumbling, no terrain
sampling (run one pool per area or pre-place pieces). Rubble cover
is a height rating, not a navmesh carve or climb system. All
numbers (health, resistance, TTLs, LOD distances) are tuning
seeds. CPU reference logic only — editor/GDExtension wiring is
queued, not present.

## Tests

`cargo test --release` — plaster strips before structure and the
wall still bears load, explosive vs bullet penetration, core
immunity, seam thresholds firing once, intact house, one-wall
loss, two-wall cascade, apple-core survival + re-support,
structural-loss collapse, determinism, rubble cover + merge,
debris settle/merge-static, small-debris expiry, collateral
damage, budget eviction order, deterministic budgeted burst,
far-debris LOD culling.
