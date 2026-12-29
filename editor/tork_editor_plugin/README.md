# TorkEngine editor plugin

Godot editor customisation for TorkEngine projects: a two-tier
module panel, an ECS inspector dock, a PCG node-graph canvas, a
Sequencer timeline, a Module Hub dock, a terrain sculpt/paint
brush panel, a GI/atmosphere/foliage/upscaling/SoundFont/
accessibility settings dock, and the dark Tork theme with logo.
The same docks ship in the desktop and Android editors (the
plugin is embedded in the editor binary and installed into a
project on first open); controls are touch-sized, wrap, and
scroll so they fit phone width. Editor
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
 addons/tork_editor/ <- copy this folder into a project
 plugin.cfg
 tork_editor_plugin.gd plugin entry: docks + theme
 icons/tork_logo.svg copy of branding/logo.svg
 src/
 module_registry.gd mirror of the Rust MODULES table
 module_config.gd tork_modules.cfg parse/write
 module_panel.gd "Tork Modules" dock
 ecs_snapshot_model.gd ECS snapshot parse/summary (pure)
 ecs_inspector.gd "Tork ECS" dock
 pcg_graph_model.gd PCG graph logic (pure, tested)
 pcg_preview.gd PCG run-preview evaluator (pure)
 pcg_plot.gd top-down preview point plot
 pcg_dock.gd "Tork PCG" node canvas dock
 sequencer_model.gd sequencer logic (pure, tested)
 sequencer_canvas.gd timeline lanes/playhead canvas
 sequencer_dock.gd "Tork Sequencer" dock
 hub_model.gd tork.lock / store index parse (pure)
 hub_dock.gd "Tork Hub" dock
 terrain_model.gd tork_terrain mirror: brush/undo/grass (pure)
 terrain_canvas.gd top-down map + mouse/touch brush input
 terrain_dock.gd "Tork Terrain" sculpt/paint dock
 terrain_mesh.gd chunked ArrayMesh terrain node (dirty
   rebuilds, splat shader, grass MultiMesh, collision)
 terrain_brush3d.gd 3D viewport brush (ray pick, ring)
 render_settings_model.gd settings schema/validate/presets (pure)
 render_settings_dock.gd "Tork Render" settings dock
 tork_theme.gd navy/orange theme + logo header
 dock_host.gd scroll host + lazy-load placeholder per dock
 examples/
 tork_modules.cfg.example
 tork_ecs_snapshot.example.json
 tork_pcg_graph.example.json
 tork_sequencer.example.json
 tork_terrain.example.json
 tork_render_settings.example.json
 tests/
 harness.gd headless checks + click simulation
 run_harness.sh assembles a temp project, runs Godot
 screenshot.gd renders every dock desktop + phone width
 run_screenshots.sh Xvfb screenshot pass for visual checks
```

## Install

1. Copy `addons/tork_editor/` into your project so the project
 contains `addons/tork_editor/plugin.cfg`:
 `cp -r editor/tork_editor_plugin/addons/tork_editor <project>/addons/`
 (A symlink also works for local development.)
2. Open the project in the editor (Godot/TorkEngine 4.8).
3. Project → Project Settings → Plugins → enable
 **TorkEngine Editor**.
4. Seven docks appear as one tab strip in the upper-left dock
 slot — **Modules**, **Terrain**, **Render**, **Hub**, **PCG**,
 **ECS**, **Sequencer** — so every dock is reachable in the
 Android editor at phone width, where only that column stays
 visible. Short tab names keep the first tabs on screen; each
 dock's header carries the full Tork title. Drag them to other
 dock slots if you prefer; Godot remembers the layout per
 project.

Startup is lazy: placeholder hosts appear immediately and
each dock builds one per frame with progress text, so the
editor presents its first frame without parsing and building
all seven docks first. Per-dock build times print to Output.
Each dock also sits in a scroll host that bounds its minimum
size; without it, stacked autowrap labels made dock minimum
heights reach tens of thousands of pixels and squeezed the
central viewport render target past the GPU texture limit
(RenderingDevice error spam on the phone editor).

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
- **daslang Scripting defaults on**
 — the one compile-time exception, badged "default on".
 **NVIDIA FleX / PBF and Intel XeSS are never defaults**,
 badged as such.
- Unknown module names / malformed lines in a hand-edited file
 are reported in the dock and preserved as
 `# [preserved]...` comments on save, so the strict Rust
 parser still accepts the file and nothing is silently lost.
- Saves are write-temp-then-rename, so a crash mid-save cannot
 truncate the config.

The module table in `src/module_registry.gd` mirrors `MODULES`
in `modules/tork_modules/src/lib.rs` (92 entries: 88 integrated, 3 Godot addons, 1 queued;
the summary line shows those counts, and addon/queued status
is badged per row). That duplication is deliberate and documented in the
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

## Tork Terrain dock

Sculpt/paint brush panel over the `tork_terrain` authoring
model (path: project setting `tork/terrain_path`, default
`res://tork_terrain.json`):

- Top-down map shaded by height with the dominant paint layer
 tinted in. Press-drag dabs along the path (interpolated, so
 fast drags stay continuous); mouse and touch both work, for
 the desktop and Android editors. One drag is one undo step:
 stroke coalescing with sparse deltas, mirroring the Rust
 command layer (earliest before, latest after, no-ops dropped).
- Modes raise / lower / smooth (toward the pre-dab mean, no
 scan-order bias) / flatten (toward a target height) / paint,
 with constant/linear/smooth falloff, radius and strength.
 Up to 8 splat layers; paint blends a layer toward full
 coverage scaling the others proportionally, so weights always
 sum to 1 — the mask source for PCG scatter.
- Undo/redo, dab-at-centre, new terrain (grid size, cell size,
 layer count), and a deterministic grass-scatter preview
 (slope/height/paint filtered; painting rock over a meadow
 clears its grass). Preview counts/shapes are representative;
 the hash differs from Rust, so it is not the cooked list.
- **3D viewport**: "Create/Update 3D terrain" puts a chunked
 `ArrayMesh` terrain node (`terrain_mesh.gd`) into the edited
 scene — one mesh per chunk with apron skirts, LOD by camera
 distance, two RGBA splat textures (8 paint layers) in a
 spatial shader, grass as one `MultiMesh` draw, and
 `HeightMapShape3D` collision refreshed on stroke end. Only
 dirty chunks rebuild after a dab (border/normal neighbours
 included, budgeted flush). With the "3D brush" toggle on,
 left mouse / touch in the 3D viewport sculpts directly:
 analytic ray-vs-heightfield picking (no physics needed),
 a terrain-draped preview ring, interpolated drag dabs, one
 drag = one undo step registered with the editor undo
 manager (viewport Ctrl+Z undoes the stroke). Right/middle
 camera navigation and misses pass through untouched, so
 Godot's layout and navigation stay Godot's. The node also
 works at runtime: set `terrain_json_path` and it builds
 itself from an exported document.
- Export/import JSON. Honest limits: `tork_terrain` has no
 serialisation yet, so this JSON is the editor interchange
 document a future Rust loader reads (field names mirror the
 Rust types). No Terrain3D file interop yet; splat textures
 refresh whole on paint flush (Godot has no partial
 ImageTexture update). See `examples/tork_terrain.example.json`.

## Tork Render dock

Settings for the newer modules, rendered from one schema
(`src/render_settings_model.gd`) so desktop and Android show
the identical panel. Save writes ProjectSettings
(`tork/render/...`, `tork/accessibility/...`) plus
`res://tork_render_settings.json`; Load re-reads them.

- **Global illumination**: tier choice mirroring `tork_gpu`
 `GiMode` (off / screen-space / SSGI / Radiance Cascades /
 Brixelizer / cascade+SSGI / brixel+SSGI), quality preset,
 temporal hysteresis, cascade levels/spacing/octa/interval,
 SSGI radius/rays/steps/thickness/temporal/denoise/half-res,
 Brixelizer probe/cache/hysteresis fields, plus measured-cost
 wiring: cost source (planning/measured/calibrated), GI
 budget, sample floor and the recorded `tork_gi_cost` table
 (validated; lavapipe/CPU provenance warns it must not
 calibrate a shipping budget). Compile-time tiers warn that
 the build must include the backend.
- **Far impostors**: LOD submission settings mirroring
 `tork_crowdvat` (kind profile, max screen error, cull size,
 minimum impostor distance, hysteresis, atlas grid/tile,
 alpha threshold, instance cap, crossfade) with live atlas
 size/memory and instance-cap readouts; oversize atlases are
 refused. Quality presets retune these with the GI budget.
- **Atmosphere (Hillaire)**: budget/full LUT quality, sun
 elevation/azimuth/intensity, Mie g/scattering, Rayleigh
 scale height, ozone centre, ground albedo.
- **Foliage**: bending recovery/interactor, fire spread/burn/
 wind, regrowth/moisture, flora generator (L-system / space
 colonization), seed, attraction points, pipe exponent.
- **Upscaling**: target platform, path (auto / FSR SDK
 temporal / shader pass / XeSS opt-in / none), FSR quality
 mode with live render-scale and render-size readouts at
 1080p and phone resolution, RCAS sharpness, DRS target.
 Validation mirrors `tork_upscale::policy`: XeSS without the
 opt-in tick and the SDK path on mobile without the explicit
 acknowledgement are errors and Save refuses them; FSR stays
 the default and XeSS is never a default (queued backend).
- **SoundFont**: FluidSynth opt-in tick, `.sf2` path, sample
 rate, gain, polyphony. Enabling warns plainly: LGPL,
 compile-time `fluidsynth-ffi` feature, dynamic link only,
 notices + replaceable library in a shipped build.
- **Accessibility & locale**: locale (bn_BD first), subtitles
 (font scale, background opacity, lines, speaker labels, SDH
 cues, position, reading speed), colour-vision correction
 kind/strength, game-speed preset.
- Quality preset buttons (Low/Medium/High/Ultra) retune
 GI/SSGI/FSR/atmosphere/foliage together, mirroring the
 `tork_scalability` ladder. Honest limit: no Rust loader
 reads the settings JSON yet; field names/defaults/ranges
 mirror the Rust structs and invalid combinations are
 refused here first, so the loader is mechanical.
 See `examples/tork_render_settings.example.json`.

## Tork Hub dock

Download-on-demand view over `res://tork.lock` and the offline
module cache (cached / to-download / no-download per locked
module), the registry summary line, and browsing of the
decentralised Tork Store index next to a Godot Asset Library
link. Installing runs through the hub tooling, which verifies
every pack against the lockfile SHA-256 pin before caching.

## Tests

`tests/run_harness.sh` assembles a throwaway Godot project
(harness + a copy of `addons/tork_editor`) under the cache dir
and runs it headless (221 checks at last run): PCG/sequencer/
ECS/module/terrain/render-settings/hub model logic, PCG
preview evaluation, dock construction for all seven docks, and
**click/press simulation** on every dock — button presses,
runtime tick toggles saving the config, module filter,
GraphEdit connect/disconnect/delete requests, param spinbox
edits, timeline ruler scrub, key select/drag, double-click
add-key, transport play/pause/stop with cue crossing, ECS
refresh + entity filter, Hub lockfile refresh, terrain
mouse + touch brush strokes with undo/redo/paint/grass/
export/import/new-terrain, terrain 3D ray picking, chunked
mesh dirty/LOD/grass/collision, and synthetic-camera 3D
viewport brush strokes (mouse + touch, camera-button
pass-through), render preset buttons, XeSS and
mobile-SDK validation refusals, SoundFont opt-in, settings
save/load/reset, a 360px phone-width layout check, and
export/import buttons.
Set `GODOT=/path/to/godot` to override the binary.

The docks were also rendered and screenshot-checked under Xvfb
at desktop (1280×900) and phone (390×844) widths
(`tests/run_screenshots.sh`, 14 shots, inspected visually),
and the plugin script compiles/loads in the harness.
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

- Verified headless on Godot 4.8 (all seven docks construct,
 harness checks pass — see
 `tests/run_harness.sh`) plus Xvfb screenshots of each dock.
 Real drag interaction, dock dragging, the whole-editor theme
 opt-in, and phone-sized editor windows still want a human
 look.
- The registry mirror can drift from Rust until a generated
 export exists; unknown-name warnings are the tripwire.
- No live ECS bridge, no entity editing, no module build
 triggering from the editor. Compile-time changes stay a
 build-system action.
- PCG/Sequencer/Terrain/Render-settings JSON has no Rust
 loader yet (those crates do not serialise); the docks author
 the interchange documents and mirror the Rust rules. PCG run
 preview and terrain grass preview are editor mirrors, not
 bit-identical Rust evaluation; sequencer preview is silent
 and fires no game events; terrain has no Terrain3D file
 interop yet, and its 3D brush is harness-proven with a
 synthetic camera — real editor drag feel and phone-editor
 touch still want a human/device pass.
- One project at a time: config and snapshot paths are
 per-project, as they should be.
