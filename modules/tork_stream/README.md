# tork_stream — world streaming + LOD rings (Rust)

Godot has no built-in world streaming. Dagor streams large worlds in
distance rings; this is an own Rust implementation: chunk grid,
Chebyshev LOD rings, budgeted load/unload queues (nearest first,
unloads drain first), hysteresis against border thrash, LOD-change
events, flush for teleports. Renderer-agnostic.

Tests: 3 (`tests/stream.rs`). Bench (`examples/bench.rs`,
2026-12-26): rings 4/8/16/32 chunks — initial flush 4,225 events /
1,234 loaded in ~5 ms; walking updates ~0.65 ms each at that ring
size (desired-set recompute per chunk crossing; smaller rings are
proportionally cheaper). No Dagor code used.
