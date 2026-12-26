# tork_perception — AI perception + environment query (Rust)

Own implementation of standard game-AI perception concepts and
the environment-query pattern (popularised by Unreal's EQS; no
Unreal code used). Zero external dependencies, deterministic.

**Position in the engine:** sits above/alongside TorkEngine's
default physics (Jolt). Perception queries geometry; it does not
simulate bodies and never replaces the physics backend.

## What it does

- **Sight:** view cone (half-FOV), range, proximity radius,
  line-of-sight against occluder segments (endpoint grazes don't
  block), and a 0..1 visibility strength (centre/distance
  weighted) for stealth awareness build-up.
- **Hearing:** inverse-square loudness falloff, per-wall muffling,
  audibility threshold, hard max range, localisation quality from
  loudness.
- **Stimulus memory:** sight/sound/damage memories with
  exponential decay, merging of nearby same-kind reports,
  capacity eviction of the weakest, strongest/freshest queries,
  last-known-position per source entity.
- **EQS:** grid and ring candidate generation; weighted scoring
  (near querier, cover from threat, sees target, far from
  threat); best-point selection with min-score filter and
  deterministic index tie-break. Cover-seeking, flanking, flee
  points are weight presets, not separate systems.

## Honest limits

Planar 2D model: occluders are ground-plane segments, so height
differences (balcony over a wall, crouching behind low cover)
are the caller's projection problem. No navmesh reachability
test in EQS scoring yet (candidates may be unreachable — filter
with tork_nav), no light/shadow or camouflage model, no
multi-sense fusion beyond the memory. Not yet wired into the
editor/GDExtension layer.

## Tests

`cargo test --release` — cone/range/occlusion/proximity,
visibility weighting, LOS endpoint graze, hearing falloff +
muffling + threshold, memory merge/decay/forget/evict, EQS
candidate counts, cover finding, sees-target + min-score
filtering, deterministic tie-break.
