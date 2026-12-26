# tork_structure — structural integrity (Rust)

Support-graph collapse model, own implementation, zero external
dependencies.

**Position in the engine:** sits above/alongside TorkEngine's
default physics (Jolt). This module decides *what breaks*; Jolt
(and the fracture module) simulate the falling pieces. It never
replaces the default physics backend.

## What it does

- **Graph:** nodes (mass, position, anchored flag, chunk id) and
  bonds (strength in newtons). `BTreeMap` storage = sorted,
  deterministic iteration everywhere.
- **Stress propagation:** BFS distance-to-anchor, then each
  node's weight (plus load flowing through it) splits evenly
  across neighbours one step closer to an anchor. Bond stress =
  load carried; ratio > 1 fails.
- **Collapse cascade:** the single most-overloaded bond fails per
  round (ties by bond id), load redistributes, repeat until
  stable. Nodes with no path to an anchor are unsupported.
- **Hook output:** `Report::failing_chunks` — sorted unique chunk
  ids that lost a bond or support, ready for fracture/physics to
  spawn as dynamic debris. `apply_collapse()` also mutates the
  structure (removes failed bonds + unsupported nodes) and
  returns the same report.
- Removing a node (explosion, mining, vehicle impact) and
  re-evaluating is the intended gameplay loop.

## Honest limits

Graph load model, not finite-element analysis: no bending
moments, torsion, buckling, or fatigue; load splits evenly across
equal-length support paths regardless of geometry or stiffness
(a cantilever and a column of the same graph shape carry the
same); impact loads from falling chunks are not fed back in.
Right for game collapse, not engineering sign-off. Not yet wired
into the editor/GDExtension layer.

## Tests

`cargo test --release` — stable tower with base-heavy stress,
anchor removal collapsing all, overload cascade leaving a stable
remainder, diamond load sharing (exact halves), leg-cut
redistribution failure, deterministic ordering, anchored nodes
never unsupported, two-anchor bridge span.
