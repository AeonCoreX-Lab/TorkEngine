# TorkEngine editor plugin

Godot editor customisation for TorkEngine projects: a two-tier
module panel, an ECS inspector dock, a PCG graph dock, a
Sequencer timeline dock, and the dark Tork theme with logo. Editor tooling only — it adds no runtime/engine
features, and it does not change rendering (TorkEngine keeps one
renderer; this styles editor UI).

GDScript is used because Godot editor plugins are GDScript (or
C#). The repo rule "engine code is Rust" still holds for engine
core/features; this plugin is the editor-side harness, like the
smoke projects.

## Layout

```
editor/tork_editor_plugin/
  addons/tork_editor/          <- copy this folder into a project
    plugin.cfg
    tork_editor_plugin.gd      plugin entry: docks + theme
    icons/tork_logo.svg        copy of branding/logo.svg
    src/
      module_registry.gd       mirror of the Rust MODULES table
      module_config.gd         tork_modules.cfg parse/write
      module_panel.gd          "Tork Modules" dock
      ecs_inspector.gd         "Tork ECS" dock
      pcg_graph_model.gd       PCG graph logic (pure, harness-tested)
      pcg_dock.gd              "Tork PCG" dock
      sequencer_model.gd       sequencer logic (pure, harness-tested)
      sequencer_dock.gd        "Tork Sequencer" dock
      tork_theme.gd            navy/orange theme + logo header
  examples/
    tork_modules.cfg.example
    tork_ecs_snapshot.example.json
    tork_pcg_graph.example.json
    tork_sequencer.example.json
  tests/
    harness.gd                 headless checks (models + docks)
    run_harness.sh             assembles a temp project, runs Godot
```

## Install

1. Copy `addons/tork_editor/` into your project so the project
   contains `addons/tork_editor/plugin.cfg`:
   `cp -r editor/tork_editor_plugin/addons/tork_editor <project>/addons/`
   (A symlink also works for local development.)
2. Open the project in the editor (Godot/TorkEngine 4.8).
3. Project → Project Settings → Plugins → enable
   **TorkEngine Editor**.
4. Four docks appear: **Tork Modules** and **Tork PCG** (left),
   **Tork ECS** and **Tork Sequencer** (right). Drag them to
   other dock slots if you prefer; Godot remembers the layout
   per project.

To uninstall: disable the plugin, then delete
`addons/tork_editor/`. Your `tork_modules.cfg` stays — it is a
project file the engine/export reads, not plugin state.

## Tork Modules dock

Backed by `res://tork_modules.cfg`, the same file and format the
Rust side owns (`ModuleSet::to_config` / `from_config` in
`modules/tork_modules/src/toggle.rs`; rules in
`docs/module-toggles.md`):

- **Runtime modules** (meshoptimizer, RVO2, LZ4, zstd, …) are
  live checkboxes. Toggling saves the file immediately; no
  rebuild. "Reset runtime to defaults" restores registry
  defaults. Export ships only enabled modules.
- **Compile-time backends** (Terrain3D, Steam Audio, FSR 3.1,
  XeSS, FleX/PBF, …) are shown **locked**: disabled checkbox,
  build feature flag (`--features terrain3d`), "needs rebuild".
  Off means not built at all. The panel never changes these —
  mirroring Rust `set_runtime` returning `NeedsRebuild`. To
  change one, edit the build feature set and rebuild; the
  config line records the selection.
- A filter box narrows the list. "Reload from disk" re-reads
  the file after hand edits.
- Unknown module names / malformed lines in a hand-edited file
  are reported in the dock and preserved as
  `# [preserved] ...` comments on save, so the strict Rust
  parser still accepts the file and nothing is silently lost.
- Saves are write-temp-then-rename, so a crash mid-save cannot
  truncate the config.

The module table in `src/module_registry.gd` mirrors
`MODULES` in `modules/tork_modules/src/lib.rs` (copied
2026-12-26). That duplication is deliberate and documented in
the file: the Rust registry has no generated export yet. Update
both in the same change when modules are added/retiered.

## Tork ECS dock

Read-only inspector over an **ECS snapshot JSON file**. There is
no live editor↔game bridge in this plugin yet; the dock shows
exactly what the file contains, and an honest empty state when
no file exists. It never invents placeholder entities.

- Path: project setting `tork/ecs_snapshot_path`
  (default `res://tork_ecs_snapshot.json`). If absent,
  `user://tork_ecs_snapshot.json` is tried — where a running
  debug/exported game can write without touching the project.
- Shows entity count, capture time, per-component entity counts
  (largest first), and a capped entity sample (200 rows).
- Refreshes on dock visibility and via the Refresh button.

Snapshot schema (version 1):

```json
{
  "version": 1,
  "captured_at": "2026-12-26T18:00:00+06:00",
  "entity_count": 1234,
  "components": {"position": 1200, "velocity": 900},
  "entities": [{"id": 42, "components": ["position", "velocity"]}]
}
```

`components` may also be `[{"name": "position", "count": 1200}]`;
if omitted, counts are derived from the entity sample.
`entity_count` defaults to the sample size. See
`examples/tork_ecs_snapshot.example.json`; copy it to
`tork_ecs_snapshot.json` in a project root to see the dock
populated. Producing real snapshots from `tork_ecs` (a dump
call in the bridge/harness) is future work — the dock is ready
for it, the producer is not in this plugin.

## Tork PCG dock

Node-list editor over a **tork_pcg graph JSON** document
(path: project setting `tork/pcg_graph_path`, default
`res://tork_pcg_graph.json`):

- Add/remove nodes (NoiseField, MaskThreshold, Scatter,
  SplinePath, Filter, Jitter, Merge — the `NodeKind` set from
  `modules/tork_pcg`), connect an output into another node's
  next input slot, disconnect, and validate: arity, input types
  (Field vs Points) and cycle detection naming the stuck nodes,
  mirroring `Graph::topological_order` in Rust. Cycles can be
  built and are reported by Validate, like the Rust graph.
- Export/import JSON. Node ids are stable editor ids (removing a
  node does not renumber the rest); params carry Rust-mirroring
  defaults and are edited in the JSON file for now.
- Honest limit: `tork_pcg` has no serialisation yet, so this
  JSON is the editor interchange format a future Rust loader
  must read — field names and rules match the Rust types so
  that loader is mechanical. The dock does not evaluate the
  graph; evaluation stays in Rust. It is a list editor, not a
  visual node canvas. See `examples/tork_pcg_graph.example.json`.

## Tork Sequencer dock

Tracks/keyframes list editor over a **tork_sequencer timeline
JSON** document (path: project setting `tork/sequencer_path`,
default `res://tork_sequencer.json`):

- Add/remove tracks (camera, transform, blendshape, audio,
  event — the track types from `modules/tork_sequencer`) and
  keys. Keys stay sorted; re-keying a time replaces it for
  camera/transform/blendshape tracks, while audio/event items
  may share a time — the same rules as the Rust tracks.
- Playhead scrub slider previews sampled values: active camera
  (with cross-fade blend), transform position/scale, blendshape
  weights with per-segment easing, and the next audio/event
  item. Sampling holds first/last values outside the key range
  and honours clamp/loop/pingpong normalisation, like Rust.
- Export/import JSON, plus Validate (unknown easing, missing
  target/channel; warns when there is more than one
  camera/audio/event track, which the Rust `Timeline` cannot
  hold yet).
- Honest limits: `tork_sequencer` has no serialisation format
  yet, so this JSON is the editor interchange format for a
  future Rust loader. Scrubbing is silent — it does not play
  audio, move cameras or fire events (in Rust those fire on
  playhead crossing during playback, handed to the game). List
  editor, not a visual timeline canvas. See
  `examples/tork_sequencer.example.json`.

## Tests

`tests/run_harness.sh` assembles a throwaway Godot project
(harness + a copy of `addons/tork_editor`) under the cache dir
and runs it headless: PCG/sequencer model logic, dock
construction, module-config round-trip. Set `GODOT=/path/to/godot`
to override the binary.

## Tork theme

Dark navy surfaces (`#0B1D3A`) with the orange torque-arc accent
(`#FF7A1A`) from `branding/logo.svg`; both docks carry the logo
in their header. By default the theme applies **only to the
Tork docks**: Godot has no supported whole-editor theming API
for plugins, and overriding the user's editor theme silently
would be hostile.

Opt-in: set project setting
`tork/editor/apply_theme_to_editor = true` and restart the
plugin (disable/enable) to also assign the theme to the editor
base control. The previous theme is restored when the plugin
exits. Expect stock editor icons/fonts to remain — this recolours
surfaces, text, buttons, trees, and tabs; it is not a full
editor reskin.

## Honest limits

- Verified headless on Godot 4.8 (plugin loads in the editor
  with all four docks, harness checks pass — see
  `tests/run_harness.sh`). Visual layout in a real editor
  window, dock dragging, and the whole-editor theme opt-in
  still want a human look on desktop and phone-sized windows.
- The registry mirror can drift from Rust until a generated
  export exists; unknown-name warnings are the tripwire.
- No live ECS bridge, no entity editing, no module build
  triggering from the editor. Compile-time changes stay a
  build-system action.
- PCG/Sequencer JSON has no Rust loader yet (neither crate
  serialises); the docks author the interchange documents and
  mirror the Rust rules, they do not evaluate/play them.
- One project at a time: config and snapshot paths are
  per-project, as they should be.
