# tork_ecs — ECS simulation core (Rust, archetype storage)

Bevy-inspired entity-component-system for TorkEngine, real
implementation in Rust — no stub/demo. Modular crates:

- `crates/tork_ecs_core` — engine-independent core: archetype/chunk
  storage (1024-row chunks, dense typed columns), typed queries,
  parallel iteration (rayon over chunks), system schedule (stages +
  priority), resources, double-buffered events, change detection
  (per-column changed/added ticks), sparse-set storage for
  frequently toggled components (add/remove never moves the entity),
  query archetype caching, run conditions (state gating), access
  declarations with conflict-free parallel batch planning, deferred
  commands, hierarchy, plugins. Unit tests in `tests/ecs.rs` (12 tests), bench in `examples/bench.rs`.
- `crates/tork_ecs_godot` — GDExtension binding: `TorkWorld` /
  `TorkEcsNode` for GDScript, dynamic Variant components on the same
  archetype storage, GDScript systems, native movement step.

Renderer/editor stay Godot's; this module is simulation only.
Bevy is MIT/Apache dual-licensed; design ideas only, no code copied
(see `docs/licence-audit.md`). Dagor (BSD-3) ideas such as data-driven
content informed the layout; no Dagor code taken.

## Safety properties

- 64-bit generational handles; stale handle after despawn + id reuse
  never resolves. Archetype moves preserve values and fix swapped-row
  locations (tested across chunk boundaries, 2500 entities).
- Deterministic query order (sorted by entity id).
- Binding state behind a RefCell; no borrow held across system calls.
- Variant columns are main-thread only; parallel iteration is a
  typed-core feature and never touches Variant data.

## Build, test, bench

```sh
cargo test -p tork_ecs_core --release     # 7 tests
cargo run --release -p tork_ecs_core --example bench
scripts/build-ecs.sh                      # GDExtension -> bin/
scripts/install-ecs.sh /path/to/project   # -> addons/tork_ecs/
```

## Measured performance (this machine, 2026-12-26)

Typed core (`examples/bench.rs`, position+velocity step):

- 10,000 entities: serial 0.030 ms/step, parallel 0.046 ms/step
- 50,000 entities: serial 0.157 ms/step, parallel 0.081 ms/step
- 100,000 entities: serial 0.301 ms/step, parallel 0.142 ms/step

Godot binding (`examples/bench`, Variant components, native step):
10k entities 1.23 ms/step, 50k 6.21 ms/step. The earlier GDScript
prototype needed ~111 ms/step at 10k — why the core is Rust.
Numbers are regression tracking, not marketing claims.

## Honest limits

- Typed query API covers 1–2 component patterns today
  (`for_each`, `for_each_mut`, `par_for_each_mut`, changed filter);
  wider tuple queries come when a real system needs them.
- No archetype graph edges yet; insert/remove resolves the target
  archetype by signature lookup.
- Linux x86_64 library built and smoke-verified locally; Windows and
  Android libraries build in CI — not yet verified on a real phone.
