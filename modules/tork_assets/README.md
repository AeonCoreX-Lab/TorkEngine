# tork_assets — asset dependency graph (Rust)

Godot imports per-file without an explicit dependency graph; O3DE's
Asset Processor cooks by dependency. Own Rust implementation:
register assets + dependencies + content hash (FNV-1a), deterministic
topological cook order, incremental recook set (changed + transitive
dependents), missing-dependency and cycle errors, change scanning.

Tests: 4 (`tests/assets.rs`). Bench (`examples/bench.rs`,
2026-12-26): 10,000 assets cook order 5.8 ms; single-texture change
affects exactly its 4-asset chain. No O3DE code used.
