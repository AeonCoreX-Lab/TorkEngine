@tool
extends VBoxContainer
## "Tork ECS" dock: read-only view of an ECS snapshot JSON file.
##
## Data source, honestly: there is no live editor<->game bridge in
## this plugin. It reads a snapshot file written by the game, a
## test harness, or a future bridge export, and shows exactly what
## is in that file. No file = honest empty state, never invented
## placeholder entities.
##
## Path: project setting tork/ecs_snapshot_path
## (default res://tork_ecs_snapshot.json); if that file is absent,
## user://tork_ecs_snapshot.json is tried, which is where a running
## exported/debug game can write without touching the project.
##
## Snapshot schema (version 1):
##   {
##     "version": 1,
##     "captured_at": "2026-12-26T18:00:00+06:00",   // optional
##     "entity_count": 1234,                          // optional
##     "components": {"position": 1200, "velocity": 900},
##     "entities": [{"id": 42, "components": ["position"]}]
##   }
## "components" may also be a list of {"name": ..., "count": ...}.
## "entities" is a sample for display; entity_count is the total.

const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/ecs_snapshot_path"
const DEFAULT_PATH := "res://tork_ecs_snapshot.json"
const FALLBACK_PATH := "user://tork_ecs_snapshot.json"
const MAX_ENTITY_ROWS := 200

var _summary: Label
var _detail: RichTextLabel
var _tree: Tree


func _ready() -> void:
	name = "Tork ECS"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine ECS"))

	var refresh_button := Button.new()
	refresh_button.text = "Refresh snapshot"
	refresh_button.pressed.connect(refresh)
	add_child(refresh_button)

	_summary = Label.new()
	_summary.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_summary)

	_tree = Tree.new()
	_tree.columns = 2
	_tree.set_column_title(0, "Component")
	_tree.set_column_title(1, "Entities")
	_tree.column_titles_visible = true
	_tree.hide_root = true
	_tree.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_tree)

	_detail = RichTextLabel.new()
	_detail.fit_content = true
	_detail.scroll_active = false
	_detail.selection_enabled = true
	add_child(_detail)

	refresh()


func _notification(what: int) -> void:
	if what == NOTIFICATION_VISIBILITY_CHANGED and is_visible_in_tree():
		refresh()


func _snapshot_path() -> String:
	var configured := str(ProjectSettings.get_setting(SETTING_PATH, DEFAULT_PATH))
	if FileAccess.file_exists(configured):
		return configured
	if configured != FALLBACK_PATH and FileAccess.file_exists(FALLBACK_PATH):
		return FALLBACK_PATH
	return configured


func refresh() -> void:
	_tree.clear()
	_detail.text = ""
	var path := _snapshot_path()
	if not FileAccess.file_exists(path):
		_summary.text = "No ECS snapshot found.\n\n" \
			+ "Looked for %s and %s.\n" % [path, FALLBACK_PATH] \
			+ "Write a snapshot JSON from the game or a test harness " \
			+ "(schema in the plugin README), or set the project " \
			+ "setting %s. Nothing is shown until real data exists." % SETTING_PATH
		_summary.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		return

	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		_show_error("Cannot open %s (error %d)." % [path, FileAccess.get_open_error()])
		return
	var text := file.get_as_text()
	file.close()

	var json := JSON.new()
	if json.parse(text) != OK:
		_show_error("Snapshot %s is not valid JSON: %s (line %d)."
			% [path, json.get_error_message(), json.get_error_line()])
		return
	if typeof(json.data) != TYPE_DICTIONARY:
		_show_error("Snapshot %s must contain a JSON object at the top level." % path)
		return
	_show_snapshot(path, json.data)


func _show_error(message: String) -> void:
	_summary.text = message
	_summary.add_theme_color_override("font_color", TorkTheme.ORANGE)


func _show_snapshot(path: String, data: Dictionary) -> void:
	var entities: Array = data.get("entities", []) if typeof(data.get("entities")) == TYPE_ARRAY else []
	var entity_count := int(data.get("entity_count", entities.size()))
	var captured := str(data.get("captured_at", ""))
	_summary.text = "%d entities%s\nSnapshot: %s" % [
		entity_count,
		(" · captured " + captured) if captured != "" else "",
		path,
	]
	_summary.add_theme_color_override("font_color", TorkTheme.TEXT)

	# Component counts, largest first.
	var counts := _component_counts(data.get("components", {}), entities)
	var names := counts.keys()
	names.sort_custom(func(a: String, b: String) -> bool: return counts[a] > counts[b])
	var root := _tree.create_item()
	if names.is_empty():
		var item := _tree.create_item(root)
		item.set_text(0, "(no component data in snapshot)")
		item.set_custom_color(0, TorkTheme.TEXT_MUTED)
	for component_name in names:
		var item := _tree.create_item(root)
		item.set_text(0, component_name)
		item.set_text(1, str(counts[component_name]))

	# Sample entities, capped so a huge snapshot cannot stall the dock.
	if entities.is_empty():
		_detail.text = "No entity sample in snapshot (counts only)."
		return
	var lines: Array[String] = ["Entity sample (%d of %d):" % [
		mini(entities.size(), MAX_ENTITY_ROWS), entity_count]]
	for i in mini(entities.size(), MAX_ENTITY_ROWS):
		var entity: Variant = entities[i]
		if typeof(entity) == TYPE_DICTIONARY:
			var comps: Array = entity.get("components", []) \
				if typeof(entity.get("components")) == TYPE_ARRAY else []
			lines.append("#%s: %s" % [str(entity.get("id", i)), ", ".join(comps)])
		else:
			lines.append("#%d: %s" % [i, str(entity)])
	if entities.size() > MAX_ENTITY_ROWS:
		lines.append("... (%d more in file, not shown)"
			% (entities.size() - MAX_ENTITY_ROWS))
	_detail.text = "\n".join(lines)


## Accept {"name": count} or [{"name": n, "count": c}]; if the
## snapshot has neither, derive counts from the entity sample and
## say so via the counts themselves being sample-sized. Returns
## {component_name: count}.
func _component_counts(raw: Variant, entities: Array) -> Dictionary:
	var counts := {}
	if typeof(raw) == TYPE_DICTIONARY:
		for key in raw:
			counts[str(key)] = int(raw[key])
	elif typeof(raw) == TYPE_ARRAY:
		for entry in raw:
			if typeof(entry) == TYPE_DICTIONARY and entry.has("name"):
				counts[str(entry["name"])] = int(entry.get("count", 0))
	if counts.is_empty():
		for entity in entities:
			if typeof(entity) == TYPE_DICTIONARY \
					and typeof(entity.get("components")) == TYPE_ARRAY:
				for component_name in entity["components"]:
					var key := str(component_name)
					counts[key] = int(counts.get(key, 0)) + 1
	return counts
