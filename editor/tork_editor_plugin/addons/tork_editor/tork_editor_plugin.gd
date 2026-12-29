@tool
extends EditorPlugin
## TorkEngine editor customisation plugin.
##
## Adds seven docks and the Tork theme:
## - "Tork Modules" (left): two-tier module panel backed by
##   res://tork_modules.cfg. Runtime modules are live checkboxes;
##   compile-time backends are shown locked / needs rebuild.
## - "Tork ECS" (right): read-only ECS inspector over a snapshot
##   JSON file (no live bridge yet; honest empty state).
## - "Tork PCG" (left): node-graph canvas over a tork_pcg graph
##   JSON document (add/connect/delete/validate, scalar param
##   inspector, in-editor run preview with point plot, export).
## - "Tork Sequencer" (right): visual timeline over a
##   tork_sequencer timeline JSON document (track lanes,
##   keyframe/cue drag, playhead scrub, transport preview with
##   crossed-cue listing, export).
## - "Tork Terrain" (left): sculpt/paint brush panel over the
##   tork_terrain model (modes/falloff/layers, stroke undo,
##   grass preview, JSON interchange; mouse + touch), plus a
##   chunked 3D terrain node in the edited scene and a 3D
##   viewport brush forwarded from _forward_3d_gui_input
##   (analytic ray-heightfield pick, preview ring, editor
##   undo integration; camera buttons pass through).
## - "Tork Render" (right): GI tier, Hillaire atmosphere,
##   foliage, FSR/XeSS upscaling, SoundFont and accessibility
##   settings with quality presets and live validation.
## - "Tork Hub" (left): Module Hub lockfile/cache plan and
##   Tork Store index browsing.
## - Theme: dark navy/orange (branding/logo.svg palette) applied
##   to both docks. Optionally applied to the whole editor base
##   control when project setting tork/editor/apply_theme_to_editor
##   is true; the previous theme is restored on exit. Off by
##   default because it overrides the user's editor theme.
##
## Startup is lazy: placeholder dock hosts (src/dock_host.gd)
## are added immediately and each real dock is built one per
## frame with progress feedback, so the editor presents its
## first frame without parsing/building all seven docks. The
## host wrapper also bounds dock minimum size, which fixes
## the RenderingDevice error spam a huge dock minimum height
## caused in the central viewport (see dock_host.gd).
##
## GDScript is used here because Godot editor plugins are GDScript
## (or C#); this is editor tooling, not engine core. Engine
## features remain Rust modules. See README.md in
## editor/tork_editor_plugin/.

const DockHost := preload("res://addons/tork_editor/src/dock_host.gd")
const HubModel := preload("res://addons/tork_editor/src/hub_model.gd")
const DockLayout := preload("res://addons/tork_editor/src/dock_layout.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

# Dock scripts are load()ed one at a time during the lazy
# build sequence below, not preload()ed here: preloading all
# seven (plus their model scripts) made plugin load parse
# ~7000 lines of GDScript before the editor could present
# its first frame (the ~50s black screen on the phone).
# [tab name, dock slot, script path]
# All seven docks default to the upper-left slot as one tab
# strip (see dock_layout.gd): on the Android editor that is
# the column visible at phone width, so Terrain and Render
# are findable beside Modules and Hub. Order/names mirror
# DockLayout.DOCKS; scripts stay lazy-loaded by path.
const DOCK_DEFS := [
	["Modules", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/module_panel.gd"],
	["Terrain", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/terrain_dock.gd"],
	["Render", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/render_settings_dock.gd"],
	["Hub", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/hub_dock.gd"],
	["PCG", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/pcg_dock.gd"],
	["ECS", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/ecs_inspector.gd"],
	["Sequencer", DOCK_SLOT_LEFT_UL,
		"res://addons/tork_editor/src/sequencer_dock.gd"],
]

const SETTING_APPLY_TO_EDITOR := "tork/editor/apply_theme_to_editor"
const SETTING_SNAPSHOT_PATH := "tork/ecs_snapshot_path"
const SETTING_PCG_PATH := "tork/pcg_graph_path"
const SETTING_SEQUENCER_PATH := "tork/sequencer_path"
const SETTING_TERRAIN_PATH := "tork/terrain_path"
const SETTING_RENDER_PATH := "tork/render_settings_path"

var _hosts: Array = []
var _terrain_dock: Control
var _previous_editor_theme: Theme
var _applied_to_editor := false
# Bumped on exit so a lazy build still in flight stops
# instead of mounting docks into a dead plugin.
var _build_generation := 0


func _enter_tree() -> void:
	_register_settings()
	var theme := TorkTheme.build_theme()
	# Cheap placeholder hosts first: the editor can present
	# its first frame immediately, then each real dock is
	# built one per frame with progress feedback (see
	# dock_host.gd for why the host wrapper also fixes the
	# RenderingDevice error spam).
	for def in DOCK_DEFS:
		var host: Control = DockHost.new(def[0])
		host.theme = theme
		add_control_to_dock(def[1], host)
		_hosts.append(host)
	_register_asset_store_sources()
	if bool(ProjectSettings.get_setting(SETTING_APPLY_TO_EDITOR, false)):
		var base := EditorInterface.get_base_control()
		_previous_editor_theme = base.theme
		base.theme = theme
		_applied_to_editor = true
	_build_generation += 1
	_build_docks.call_deferred(_build_generation)


## Lazy dock build: one dock per frame, timed, with the
## placeholder of every not-yet-built dock showing progress.
## Timings print to Output so a slow device shows exactly
## which dock costs what instead of a silent black screen.
func _build_docks(generation: int) -> void:
	var total_start := Time.get_ticks_msec()
	for i in DOCK_DEFS.size():
		if generation != _build_generation:
			return
		var def: Array = DOCK_DEFS[i]
		for j in range(i, DOCK_DEFS.size()):
			if is_instance_valid(_hosts[j]):
				_hosts[j].set_progress(
					"Loading %s (%d/%d)..." % [def[0],
						i + 1, DOCK_DEFS.size()])
		# Yield a frame so the placeholder/progress paints
		# before this dock's script parse + UI build blocks
		# the main thread.
		await get_tree().process_frame
		if generation != _build_generation \
				or not is_instance_valid(_hosts[i]):
			return
		var start := Time.get_ticks_msec()
		var dock: Control = load(def[2]).new()
		_hosts[i].mount(dock)
		if def[0] == "Terrain":
			_terrain_dock = dock
		print("TorkEngine Editor: %s dock ready in %d ms (%d/%d)."
			% [def[0], Time.get_ticks_msec() - start,
				i + 1, DOCK_DEFS.size()])
	print("TorkEngine Editor plugin loaded: %d docks in %d ms."
		% [DOCK_DEFS.size(), Time.get_ticks_msec() - total_start])


## One-time migration for installs whose editor settings predate
## the Tork Store source: merge Tork Store into
## asset_store/available_urls beside the Godot official source
## (which stays first/selected), preserving custom sources.
## Fresh installs already get both from the patch-layer default
## (patches/0005). The marker makes this run once, so removing
## a source afterwards is respected and never silently undone.
func _register_asset_store_sources() -> void:
	var settings := EditorInterface.get_editor_settings()
	if settings == null:
		return
	if settings.has_setting("tork/asset_store_sources_registered") \
			and bool(settings.get_setting(
					"tork/asset_store_sources_registered")):
		return
	var existing: Dictionary = {}
	if settings.has_setting("asset_store/available_urls"):
		var current: Variant = settings.get_setting(
				"asset_store/available_urls")
		if current is Dictionary:
			existing = current
	settings.set_setting("asset_store/available_urls",
			HubModel.merge_asset_store_sources(existing))
	settings.set_setting("tork/asset_store_sources_registered", true)


func _exit_tree() -> void:
	_build_generation += 1
	if _applied_to_editor:
		EditorInterface.get_base_control().theme = _previous_editor_theme
		_applied_to_editor = false
		_previous_editor_theme = null
	for host in _hosts:
		if is_instance_valid(host):
			remove_control_from_docks(host)
			host.queue_free()
	_hosts.clear()
	_terrain_dock = null


func _handles(object: Object) -> bool:
	# Claim the terrain node so _forward_3d_gui_input runs
	# while it is the edited object (the dock selects it when
	# the 3D brush toggle turns on).
	return object is Node3D \
			and object.name == "TorkTerrain3D"


func _forward_3d_gui_input(camera: Camera3D,
		event: InputEvent) -> int:
	if _terrain_dock != null \
			and _terrain_dock.handle_3d_input(camera, event):
		return EditorPlugin.AFTER_GUI_INPUT_STOP
	return EditorPlugin.AFTER_GUI_INPUT_PASS


func _get_plugin_name() -> String:
	return "TorkEngine Editor"


func _register_settings() -> void:
	if not ProjectSettings.has_setting(SETTING_APPLY_TO_EDITOR):
		ProjectSettings.set_setting(SETTING_APPLY_TO_EDITOR, false)
	ProjectSettings.set_initial_value(SETTING_APPLY_TO_EDITOR, false)
	ProjectSettings.add_property_info({
		"name": SETTING_APPLY_TO_EDITOR,
		"type": TYPE_BOOL,
		"hint_string": "Apply the Tork theme to the whole editor, not just Tork docks (restored on plugin exit)",
	})
	if not ProjectSettings.has_setting(SETTING_SNAPSHOT_PATH):
		ProjectSettings.set_setting(SETTING_SNAPSHOT_PATH,
			"res://tork_ecs_snapshot.json")
	ProjectSettings.set_initial_value(SETTING_SNAPSHOT_PATH,
		"res://tork_ecs_snapshot.json")
	for path_setting in [[SETTING_PCG_PATH, "res://tork_pcg_graph.json"],
			[SETTING_SEQUENCER_PATH, "res://tork_sequencer.json"],
			[SETTING_TERRAIN_PATH, "res://tork_terrain.json"],
			[SETTING_RENDER_PATH, "res://tork_render_settings.json"]]:
		if not ProjectSettings.has_setting(path_setting[0]):
			ProjectSettings.set_setting(path_setting[0], path_setting[1])
		ProjectSettings.set_initial_value(path_setting[0], path_setting[1])
		ProjectSettings.add_property_info({
			"name": path_setting[0],
			"type": TYPE_STRING,
			"hint": PROPERTY_HINT_FILE,
			"hint_string": "*.json",
		})
	ProjectSettings.add_property_info({
		"name": SETTING_SNAPSHOT_PATH,
		"type": TYPE_STRING,
		"hint": PROPERTY_HINT_FILE,
		"hint_string": "*.json",
	})
