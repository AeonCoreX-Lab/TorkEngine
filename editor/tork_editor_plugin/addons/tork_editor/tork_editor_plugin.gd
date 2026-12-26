@tool
extends EditorPlugin
## TorkEngine editor customisation plugin.
##
## Adds two docks and the Tork theme:
## - "Tork Modules" (left): two-tier module panel backed by
##   res://tork_modules.cfg. Runtime modules are live checkboxes;
##   compile-time backends are shown locked / needs rebuild.
## - "Tork ECS" (right): read-only ECS inspector over a snapshot
##   JSON file (no live bridge yet; honest empty state).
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
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_APPLY_TO_EDITOR := "tork/editor/apply_theme_to_editor"
const SETTING_SNAPSHOT_PATH := "tork/ecs_snapshot_path"

var _module_panel: Control
var _ecs_inspector: Control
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

	if bool(ProjectSettings.get_setting(SETTING_APPLY_TO_EDITOR, false)):
		var base := EditorInterface.get_base_control()
		_previous_editor_theme = base.theme
		base.theme = theme
		_applied_to_editor = true

	print("TorkEngine Editor plugin loaded: Tork Modules + Tork ECS docks.")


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
	ProjectSettings.add_property_info({
		"name": SETTING_SNAPSHOT_PATH,
		"type": TYPE_STRING,
		"hint": PROPERTY_HINT_FILE,
		"hint_string": "*.json",
	})
