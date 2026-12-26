# tork_motion — motion matching (Rust, zero dependencies)

Own implementation of the motion-matching approach (database
search over pose + trajectory features, as in Clavet's / Ubisoft's
motion matching and Holden et al.'s Learned Motion Matching),
written from the published technique descriptions. No code copied.

## Pipeline

1. **Clips** (`src/procedural.rs`): bootstrap idle / walk /
   turning walks / run generated from gait equations (sinusoidal
   foot swing/lift, knee bend, arm counter-swing, pelvis bob,
   breathing idle), 9 joints, 30 fps, whole gait cycles so loops
   wrap without a pop. Captured clips can be supplied as `Clip`
   values the same way.
2. **Database** (`src/database.rs`): every frame stored with its
   future trajectory (0.2/0.4/0.6/1.0 s horizons, root-relative in
   the facing frame, wrap-extrapolated) and a normalised,
   weighted feature vector.
3. **Features** (`src/features.rs`): joint positions + velocities
   + trajectory positions/directions; per-dimension mean/std
   normalisation with per-group std floors (trajectory horizons
   would otherwise dominate), per-group weights (trajectory
   dominates locomotion choice). `PcaProjection` learns the
   principal axes of the feature set from the database itself
   (covariance + power iteration/deflation) for cheaper projected
   search — the learned-embedding role at small scale, not a
   neural network.
4. **Search** (`src/search.rs`): exact KD-tree (greatest-spread
   median splits, branch and bound), brute force with early-out,
   or projected search. Exact methods agree (tested).
5. **Matcher** (`src/matcher.rs`): plays frames forward with
   sub-frame interpolation, re-queries every 0.1 s against the
   desired trajectory, switches only when the new match beats
   continuing by a margin (hysteresis), and hides switches with
   **inertialisation** (`src/blend.rs`): the pose/velocity offset
   decays via a critically damped spring, so the output equals the
   old pose exactly at the switch instant and never pops.

## Honest limits

- "Learned" = PCA projection fitted to the database, not a neural
  network; no training pipeline.
- Procedural gaits are simple sinusoids, not mocap; turning clips
  do not loop seamlessly in heading (joints do).
- Poses are joint positions/velocities (no rotations/skinning —
  that is `tork_anim`); root motion is in clip space, the caller
  owns the character transform.

## Tests

`cargo test --release` — 8 integration tests: exact-query nearest
frame, KD-tree vs brute force on perturbed queries, trajectory
matching selects idle/walk/run/turning clips by desired velocity
and heading, normalisation mean/variance, inertialisation
continuity + decay, PCA orthonormality/reconstruction/projected
search, procedural clip speeds/gaits, matcher idle→walk→run
transitions without popping.
