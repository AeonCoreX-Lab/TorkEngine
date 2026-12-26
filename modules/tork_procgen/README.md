# tork_procgen — procedural generation (Rust)

- **WaveFunctionCollapse** (tiled model): own Rust solver —
  lowest-entropy collapse, arc-consistency propagation, weighted
  tiles, seeded/deterministic, solution verifier. Reference
  mxgmn/WaveFunctionCollapse is MIT; its sample tilesets are not
  part of the software licence — none shipped here.
- **Fractal noise**: own seeded value-noise fBm in the spirit of
  FastNoiseLite (MIT). Heightmap generation included.

Tests: 3. Bench (2026-12-26): WFC 64x64 in 39.7 ms;
512x512 heightmap in 28.9 ms.
