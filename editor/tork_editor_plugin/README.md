# TorkEngine editor plugin

Godot editor customisation for TorkEngine projects: a two-tier
module panel, an ECS inspector dock, a PCG node-graph canvas, a
Sequencer timeline, and the dark Tork theme with logo. Editor
tooling only — it adds no runtime/engine features, and it does
not change rendering (TorkEngine keeps one renderer; this
styles editor UI).

GDScript is used because Godot editor plugins are GDScript (or
C#), and GDScript stays on alongside daslang scripting. The
repo rule "engine code is Rust" still holds for engine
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
      ecs_snapshot_model.gd    ECS snapshot parse/summary (pure)
      ecs_inspector.gd         "Tork ECS" dock
      pcg_graph_model.gd       PCG graph logic (pure, tested)
      pcg_preview.gd           PCG run-preview evaluator (pure)
      pcg_plot.gd              top-down preview point plot
      pcg_dock.gd              "Tork PCG" node canvas dock
      sequencer_model.gd       sequencer logic (pure, tested)
      sequencer_canvas.gd      timeline lanes/playhead canvas
      sequencer_dock.gd        "Tork Sequencer" dock
      tork_theme.gd            navy/orange theme + logo header
  examples/
    tork_modules.cfg.example
    tork_ecs_snapshot.example.json
    tork_pcg_graph.example.json
    tork_sequencer.example.json
  tests/
    harness.gd                 headless checks + click simulation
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

- A summary line counts runtime/compile-time modules and how
  many are on. A filter box and an "Only enabled" tick narrow
  the list. "Reload from disk" re-reads the file after hand
  edits; "Reset runtime to defaults" restores registry defaults.
- **Built-in — always on, not a tick**: GDScript (built into
  the Godot foundation, stays on alongside daslang) and Jolt
  physics (the default physics, `tork_physics`) are shown
  read-only. They are not registry modules and never enter
  `tork_modules.cfg`.
- **Runtime modules** (meshoptimizer, RVO2, LZ4, zstd, …) are
  live checkboxes with a default on/off badge. Toggling saves
  the file immediately; no rebuild. Export ships only enabled
  modules.
- **Compile-time backends** (Terrain3D, Steam Audio, FSR 3.1,
  XeSS, …) are shown **locked**: disabled checkbox, build
  feature flag (`--features terrain3d`), "needs rebuild". Off
  means not built at all. The panel never changes these —
  mirroring Rust `set_runtime` returning `NeedsRebuild`. To
  change one, edit the build feature set and rebuild; the
  config line records the selection.
- **daslang Scripting defaults on** (user decision 2026-12-26)
  — the one compile-time exception, badged "default on".
  **NVIDIA FleX / PBF and Intel XeSS are never defaults**,
  badged as such.
- Unknown module names / malformed lines in a hand-edited file
  are reported in the dock and preserved as
  `# [preserved] ...` comments on save, so the strict Rust
  parser still accepts the file and nothing is silently lost.
- Saves are write-temp-then-rename, so a crash mid-save cannot
  truncate the config.

The module table in `src/module_registry.gd` mirrors `MODULES`
in `modules/tork_modules/src/lib.rs` (88 entries, re-synced
2026-12-26; the earlier 36-entry mirror had drifted and missed
daslang). That duplication is deliberate and documented in the
file: the Rust registry has no generated export yet. Update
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
- Shows entity count, capture time, sample coverage,
  components-per-entity, per-component counts with coverage %
  (largest first), archetypes in the sample (distinct component
  sets, largest first), and a searchable entity sample
  (filter by id or component name; 200 rows shown max).
- Warnings are surfaced, not hidden: unsupported snapshot
  version, `entity_count` smaller than the sample, duplicate
  entity ids, component counts derived from the sample because
  the file carried none.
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

Visual node canvas (Godot `GraphEdit`) over a **tork_pcg graph
JSON** document (path: project setting `tork/pcg_graph_path`,
default `res://tork_pcg_graph.json`):

- Nodes (NoiseField, MaskThreshold, Scatter, SplinePath,
  Filter, Jitter, Merge — the `NodeKind` set from
  `modules/tork_pcg`) are boxes on a zoomable, snapping canvas
  with a minimap. Drag an output port (right) into an input
  port (left) to connect; ports are typed/coloured Field
  (cyan) vs Points (orange). Right-drag a connection to
  disconnect, Delete removes selected nodes, drag nodes to
  arrange them — positions persist in the JSON as editor-only
  `"position"` (a Rust loader ignores it; imports without
  positions auto-layout by graph depth).
- Toolbar: add node, duplicate (params copied, edges not),
  delete, auto-layout, validate (arity, input types, cycle
  detection naming the stuck nodes — mirroring
  `Graph::topological_order` in Rust; cycles can be built and
  are reported, like the Rust graph).
- Selecting a node shows a scalar-param inspector (seed, count,
  threshold, …). Array/object params (`control_points`,
  `area`, …) are edited in the exported JSON for now.
- **Run preview** evaluates the graph in the editor with a
  deterministic GDScript mirror of the Rust node semantics
  (`src/pcg_preview.gd`): per-node summaries (field size,
  height range, mask fraction, point counts) and a top-down
  XZ plot of the final points. It is a preview, not the Rust
  evaluator — noise/RNG differ, so exact heights/positions
  will differ from a `tork_pcg` run; counts and shapes are
  representative. Preview caps (256×256 grid, 20 000 scatter
  points) keep a click from stalling the editor and are
  labelled when hit.
- Export/import JSON. Node ids are stable editor ids (removing
  a node does not renumber the rest); params carry
  Rust-mirroring defaults.
- Honest limit: `tork_pcg` has no serialisation yet, so this
  JSON is the editor interchange format a future Rust loader
  must read — field names and rules match the Rust types so
  that loader is mechanical. See
  `examples/tork_pcg_graph.example.json`.

## Tork Sequencer dock

Visual timeline over a **tork_sequencer timeline JSON**
document (path: project setting `tork/sequencer_path`, default
`res://tork_sequencer.json`):

- One lane per track (camera, transform, blendshape, audio,
  event — the track types from `modules/tork_sequencer`) with a
  seconds ruler. Keyframes are diamonds, audio/event cues are
  triangle markers, the playhead is the orange line.
- Click/drag the ruler or a lane to scrub (silent, like Rust);
  click a key/cue to select it; drag it to move it in time;
  double-click a lane to add a key/cue there. Keys stay sorted;
  re-keying a time replaces it for camera/transform/blendshape
  tracks, while audio/event items may share a time — the same
  rules as the Rust tracks.
- Transport: Play/Pause/Stop, speed, duration and
  clamp/loop/pingpong mode editors. Playback previews sampled
  values (active camera with cross-fade blend, transform
  position/scale, blendshape weights with per-segment easing,
  next audio/event item) and lists audio/event cues as they
  are crossed, in Rust `events_between` order (half-open
  `(from, to]`, audio before markers, loop wraps included).
  Scrubbing fires nothing.
- Add/remove tracks, add key (value = blendshape weight /
  transform x, name = camera/clip/event), delete selected key,
  export/import JSON, and Validate (unknown easing, missing
  target/channel; warns when there is more than one
  camera/audio/event track, which the Rust `Timeline` cannot
  hold yet).
- Honest limits: `tork_sequencer` has no serialisation format
  yet, so this JSON is the editor interchange format for a
  future Rust loader. Preview playback is silent — it does not
  play audio, move cameras or fire game events (in Rust those
  fire on playhead crossing during playback, handed to the
  game). See `examples/tork_sequencer.example.json`.

## Tests

`tests/run_harness.sh` assembles a throwaway Godot project
(harness + a copy of `addons/tork_editor`) under the cache dir
and runs it headless (122 checks at last run): PCG/sequencer/
ECS/module model logic, PCG preview evaluation, dock
construction, and **click/press simulation** on every dock —
button presses, runtime tick toggles saving the config, module
filter, GraphEdit connect/disconnect/delete requests, param
spinbox edits, timeline ruler scrub, key select/drag,
double-click add-key, transport play/pause/stop with cue
crossing, ECS refresh + entity filter, export/import buttons.
Set `GODOT=/path/to/godot` to override the binary.

The docks were also rendered and screenshot-checked under Xvfb
at desktop (1280×900) and narrow dock (440×900) widths, and
the plugin loads in a headless editor run with all four docks.
What that does not prove: real mouse-drag feel on the canvas,
dock dragging in a human editor session, and layout on a
physical phone-sized editor window still want a human look.

## Tork theme

Dark navy surfaces (`#0B1D3A`) with the orange torque-arc accent
(`#FF7A1A`) from `branding/logo.svg`; all docks carry the logo
in their header, and the graph canvas/timeline/checkboxes use
the same palette. By default the theme applies **only to the
Tork docks**: Godot has no supported whole-editor theming API
for plugins, and overriding the user's editor theme silently
would be hostile.

Opt-in: set project setting
`tork/editor/apply_theme_to_editor = true` and restart the
plugin (disable/enable) to also assign the theme to the editor
base control. The previous theme is restored when the plugin
exits. Expect stock editor icons/fonts to remain — this
recolours surfaces, text, buttons, trees, and tabs; it is not
a full editor reskin.

## Honest limits

- Verified headless on Godot 4.8 (plugin loads in the editor
  with all four docks, harness checks pass — see
  `tests/run_harness.sh`) plus Xvfb screenshots of each dock.
  Real drag interaction, dock dragging, the whole-editor theme
  opt-in, and phone-sized editor windows still want a human
  look.
- The registry mirror can drift from Rust until a generated
  export exists; unknown-name warnings are the tripwire.
- No live ECS bridge, no entity editing, no module build
  triggering from the editor. Compile-time changes stay a
  build-system action.
- PCG/Sequencer JSON has no Rust loader yet (neither crate
  serialises); the docks author the interchange documents and
  mirror the Rust rules. PCG run preview is an editor mirror,
  not bit-identical Rust evaluation; sequencer preview is
  silent and fires no game events.
- One project at a time: config and snapshot paths are
  per-project, as they should be.
