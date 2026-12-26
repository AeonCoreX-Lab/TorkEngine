# tork_data — data-driven content blocks (Rust)

Godot has no first-class data-block system. Dagor drives content with
blk files; this is an own Rust implementation of that idea — typed
parameters (`i/r/b/t/p2/p3/c`), nested blocks, template inheritance
(`cub : animal`), deep merge, hot-reload diff (only changed resolved
templates reported), line-numbered parse errors, cycle guard.

```text
animal { name:t="lion" speed:r=12.5 diet { meat:r=8.0 } }
cub : animal { speed:r=6.0 }
```

Tests: 5 (`tests/data.rs`). Bench: 2,000 templates parse+resolve
11 ms (`examples/bench.rs`, 2026-12-26). No Dagor code used.
