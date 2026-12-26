# tork_retarget — skeleton retargeting + IK (Rust)

Zero-dependency pose retargeting between skeletons with different
bone names, proportions and rest poses, plus limb IK solvers.

## Retargeting

- `Skeleton`: bones with names, parents (listed parent-first,
  validated) and rest offsets/rotations. `Pose` is a root position
  plus one local rotation per bone; FK gives world positions and
  rotations.
- `BoneMapping::by_names` for explicit pairs (unknown names are an
  error), or `BoneMapping::auto` for best-effort matching that
  ignores case/separators/common rig prefixes (`mixamorig:` etc.)
  and knows synonyms (pelvis↔hips, thigh/shin/clavicle vocabularies).
  Auto-mapping is a starting point — inspect `pairs` before trusting
  it on a new rig; `leftleg` in particular means thigh in some rigs
  and shin in others (exact-name matches win first).
- `Retargeter::retarget` transfers world rotation relative to rest
  (`target_world = source_world · source_rest⁻¹ · target_rest`), so
  a T-pose capture lands correctly on an A-pose rig and a rest pose
  retargets to the target's own rest pose. Root motion scales by
  leg-length ratio (`with_leg_chain`, hip→foot) or rest-height ratio
  (`new`), so taller characters take proportionally longer steps.
  Unmapped target bones keep rest rotation but follow mapped
  ancestors.

## IK

- `solve_fabrik`: FABRIK (Aristidou & Lasenby, 2011) over a joint
  chain, root pinned, segment lengths preserved exactly. Reachable
  targets converge to the given tolerance; unreachable targets
  stretch the chain straight toward them and report `reached: false`
  with the residual error.
- `solve_two_bone`: analytic arm/leg solver with a pole vector for
  the bend direction; end effector clamps to the reachable sphere.
- `rotations_for_chain`: converts solved joint positions back to
  per-bone world rotation corrections (shortest-arc swing; twist
  about the bone axis is not preserved).

## Honest limits

No joint limits or hinge constraints in FABRIK, no twist
preservation, no foot-locking/ground-IK policy (solvers only — the
caller decides targets), no animation file import; skeletons and
poses are plain structs. Retargeting assumes both rigs share world
axes and units up to the root scale.

## Tests

`cargo test --release` — auto-mapping synonyms/prefixes, explicit
mapping errors, leg-ratio root scaling, retargeted geometry matching
scaled source joints, rest-pose preservation across different rest
rotations, FABRIK reach/unreachable-stretch with segment-length
invariants, two-bone reach/pole bend/clamp, skeleton validation.
