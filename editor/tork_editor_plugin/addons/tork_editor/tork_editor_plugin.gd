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
## GDScript is used here because Godot editor plugins are GDScript
## (or C#); this is editor tooling, not engine core. Engine
## features remain Rust modules. See README.md in
## editor/tork_editor_plugin/.

const ModulePanel := preload("res://addons/tork_editor/src/module_panel.gd")
const EcsInspector := preload("res://addons/tork_editor/src/ecs_inspector.gd")
const PcgDock := preload("res://addons/tork_editor/src/pcg_dock.gd")
const SequencerDock := preload("res://addons/tork_editor/src/sequencer_dock.gd")
const HubDock := preload("res://addons/tork_editor/src/hub_dock.gd")
const TerrainDock := preload("res://addons/tork_editor/src/terrain_dock.gd")
const RenderSettingsDock := preload("res://addons/tork_editor/src/render_settings_dock.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_APPLY_TO_EDITOR := "tork/editor/apply_theme_to_editor"
const SETTING_SNAPSHOT_PATH := "tork/ecs_snapshot_path"
const SETTING_PCG_PATH := "tork/pcg_graph_path"
const SETTING_SEQUENCER_PATH := "tork/sequencer_path"
const SETTING_TERRAIN_PATH := "tork/terrain_path"
const SETTING_RENDER_PATH := "tork/render_settings_path"

var _module_panel: Control
var _ecs_inspector: Control
var _pcg_dock: Control
var _sequencer_dock: Control
var _hub_dock: Control
var _terrain_dock: Control
var _render_dock: Control
var _previous_editor_theme: Theme
var _applied_to_editor := false


func _enter_tree() -> void:
	_register_settings()
	var theme := TorkTheme.build_theme()

	_module_panel = ModulePanel.new()
	_module_panel.theme = theme
	add_control_to_dock(DOCK_SLOT_LEFT_UL, _module_panel)

	_ecs_inspector = EcsInspector.new()
	_ecs_inspector.theme = theme
	add_control_to_dock(DOCK_SLOT_RIGHT_UL, _ecs_inspector)

	_pcg_dock = PcgDock.new()
	_pcg_dock.theme = theme
	add_control_to_dock(DOCK_SLOT_LEFT_BL, _pcg_dock)

	_sequencer_dock = SequencerDock.new()
	_sequencer_dock.theme = theme
	add_control_to_dock(DOCK_SLOT_RIGHT_BL, _sequencer_dock)

	_hub_dock = HubDock.new()
	_hub_dock.theme = theme
	add_control_to_dock(DOCK_SLOT_LEFT_UL, _hub_dock)

	_terrain_dock = TerrainDock.new()
	_terrain_dock.theme = theme
	add_control_to_dock(DOCK_SLOT_LEFT_BL, _terrain_dock)

	_render_dock = RenderSettingsDock.new()
	_render_dock.theme = theme
	add_control_to_dock(DOCK_SLOT_RIGHT_UL, _render_dock)

	if bool(ProjectSettings.get_setting(SETTING_APPLY_TO_EDITOR, false)):
		var base := EditorInterface.get_base_control()
		_previous_editor_theme = base.theme
		base.theme = theme
		_applied_to_editor = true

	print("TorkEngine Editor plugin loaded: Tork Modules + Tork ECS + Tork PCG + Tork Sequencer + Tork Hub + Tork Terrain + Tork Render docks.")


func _exit_tree() -> void:
	if _applied_to_editor:
		EditorInterface.get_base_control().theme = _previous_editor_theme
		_applied_to_editor = false
		_previous_editor_theme = null
	if _module_panel != null:
		remove_control_from_docks(_module_panel)
		_module_panel.queue_free()
		_module_panel = null
	if _ecs_inspector != null:
		remove_control_from_docks(_ecs_inspector)
		_ecs_inspector.queue_free()
		_ecs_inspector = null
	if _pcg_dock != null:
		remove_control_from_docks(_pcg_dock)
		_pcg_dock.queue_free()
		_pcg_dock = null
	if _sequencer_dock != null:
		remove_control_from_docks(_sequencer_dock)
		_sequencer_dock.queue_free()
		_sequencer_dock = null
	if _hub_dock != null:
		remove_control_from_docks(_hub_dock)
		_hub_dock.queue_free()
		_hub_dock = null
	if _terrain_dock != null:
		remove_control_from_docks(_terrain_dock)
		_terrain_dock.queue_free()
		_terrain_dock = null
	if _render_dock != null:
		remove_control_from_docks(_render_dock)
		_render_dock.queue_free()
		_render_dock = null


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
