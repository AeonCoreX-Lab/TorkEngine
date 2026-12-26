@tool
extends VBoxContainer
## "Tork ECS" dock: read-only inspector over an ECS snapshot
## JSON file. Parsing/summarising lives in ecs_snapshot_model.gd;
## this file is widgets + file lookup.
##
## Data source, honestly: there is no live editor<->game bridge
## in this plugin. It reads a snapshot file written by the game,
## a test harness, or a future bridge export, and shows exactly
## what is in that file: entity count, capture time, component
## counts with coverage, archetypes in the sample, and a
## searchable entity sample. No file = honest empty state,
## never invented placeholder entities.
##
## Path: project setting tork/ecs_snapshot_path
## (default res://tork_ecs_snapshot.json); if that file is
## absent, user://tork_ecs_snapshot.json is tried, which is
## where a running exported/debug game can write without
## touching the project.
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

const SnapshotModel := preload(
	"res://addons/tork_editor/src/ecs_snapshot_model.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/ecs_snapshot_path"
const DEFAULT_PATH := "res://tork_ecs_snapshot.json"
const FALLBACK_PATH := "user://tork_ecs_snapshot.json"
const MAX_ENTITY_ROWS := 200
const MAX_ARCHETYPE_ROWS := 50

var snapshot: Dictionary = {}

var _summary: Label
var _search: LineEdit
var _tree: Tree
var _detail: RichTextLabel
var _ready_done := false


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
	_tree.columns = 3
	_tree.set_column_title(0, "Component / archetype (sample)")
	_tree.set_column_title(1, "Entities")
	_tree.set_column_title(2, "Coverage")
	_tree.column_titles_visible = true
	_tree.hide_root = true
	_tree.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_tree.custom_minimum_size = Vector2(0, 150)
	add_child(_tree)

	_search = LineEdit.new()
	_search.placeholder_text = "Filter entity sample by id or component..."
	_search.clear_button_enabled = true
	_search.text_changed.connect(func(_t: String) -> void:
		_show_entity_sample())
	add_child(_search)

	_detail = RichTextLabel.new()
	_detail.custom_minimum_size = Vector2(0, 110)
	_detail.selection_enabled = true
	add_child(_detail)

	_ready_done = true
	refresh()


func _notification(what: int) -> void:
	# Visibility can change before _ready builds the widgets
	# (headless harness caught refresh() on a null tree).
	if what == NOTIFICATION_VISIBILITY_CHANGED \
			and _ready_done and is_visible_in_tree():
		refresh()


func _snapshot_path() -> String:
	var configured := str(ProjectSettings.get_setting(
		SETTING_PATH, DEFAULT_PATH))
	if FileAccess.file_exists(configured):
		return configured
	if configured != FALLBACK_PATH \
			and FileAccess.file_exists(FALLBACK_PATH):
		return FALLBACK_PATH
	return configured


func refresh() -> void:
	if not _ready_done:
		return
	_tree.clear()
	_detail.text = ""
	snapshot = {}
	var path := _snapshot_path()
	if not FileAccess.file_exists(path):
		_summary.text = "No ECS snapshot found.\n\n" \
			+ "Looked for %s and %s.\n" % [path, FALLBACK_PATH] \
			+ "Write a snapshot JSON from the game or a test " \
			+ "harness (schema in the plugin README), or set " \
			+ "the project setting %s. " % SETTING_PATH \
			+ "Nothing is shown until real data exists."
		_summary.add_theme_color_override(
			"font_color", TorkTheme.TEXT_MUTED)
		return

	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		_show_error("Cannot open %s (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	var text := file.get_as_text()
	file.close()

	var parsed: Dictionary = SnapshotModel.parse(text)
	if not parsed["ok"]:
		_show_error("Snapshot %s: %s" % [path, parsed["error"]])
		return
	snapshot = parsed["snapshot"]
	_show_snapshot(path)


func _show_error(message: String) -> void:
	_summary.text = message
	_summary.add_theme_color_override("font_color", TorkTheme.ORANGE)


func _show_snapshot(path: String) -> void:
	var captured := str(snapshot["captured_at"])
	_summary.text = "%d entities%s\n" % [snapshot["entity_count"],
		" - captured " + captured if captured != "" else ""] \
		+ "Sample: %d entities (%.1f%%), %.1f components/entity, " % [
			snapshot["sample_size"],
			float(snapshot["sample_coverage"]) * 100.0,
			float(snapshot["avg_components_per_entity"])] \
		+ "%d component type(s), %d archetype(s) in sample\n" % [
			snapshot["components"].size(),
			snapshot["archetypes"].size()] \
		+ "Snapshot: %s" % path
	if not snapshot["warnings"].is_empty():
		_summary.text += "\nWarning: " \
			+ "; ".join(snapshot["warnings"])
	_summary.add_theme_color_override("font_color",
		TorkTheme.ORANGE if not snapshot["warnings"].is_empty()
		else TorkTheme.TEXT)

	var root := _tree.create_item()
	if snapshot["components"].is_empty():
		var item := _tree.create_item(root)
		item.set_text(0, "(no component data in snapshot)")
		item.set_custom_color(0, TorkTheme.TEXT_MUTED)
	for row in snapshot["components"]:
		var item := _tree.create_item(root)
		item.set_text(0, str(row["name"]))
		item.set_text(1, str(row["count"]))
		item.set_text(2, "%.1f%%" % (float(row["coverage"]) * 100.0))
	if not snapshot["archetypes"].is_empty():
		var heading := _tree.create_item(root)
		heading.set_text(0, "Archetypes in sample")
		heading.set_custom_color(0, TorkTheme.ORANGE)
		var shown := 0
		for row in snapshot["archetypes"]:
			if shown >= MAX_ARCHETYPE_ROWS:
				var more := _tree.create_item(root)
				more.set_text(0, "... (%d more archetypes)" % [
					snapshot["archetypes"].size() - shown])
				more.set_custom_color(0, TorkTheme.TEXT_MUTED)
				break
			var item := _tree.create_item(root)
			item.set_text(0, "  " + str(row["signature"]))
			item.set_text(1, str(row["count"]))
			item.set_text(2, "%.1f%% of sample" % [
				float(row["count"])
				/ maxf(float(snapshot["sample_size"]), 1.0) * 100.0])
			shown += 1
	_show_entity_sample()


func _show_entity_sample() -> void:
	if snapshot.is_empty():
		return
	var entities: Array = SnapshotModel.filter_entities(
		snapshot["entities"], _search.text)
	if snapshot["entities"].is_empty():
		_detail.text = "No entity sample in snapshot (counts only)."
		return
	if entities.is_empty():
		_detail.text = "No sampled entity matches '%s'." % _search.text
		return
	var lines: Array[String] = [
		"Entity sample (%d matching, showing %d of %d total):" % [
			entities.size(), mini(entities.size(), MAX_ENTITY_ROWS),
			snapshot["entity_count"]]]
	for i in mini(entities.size(), MAX_ENTITY_ROWS):
		var entity: Variant = entities[i]
		if typeof(entity) == TYPE_DICTIONARY:
			var comps: Array = entity.get("components", []) \
				if typeof(entity.get("components")) == TYPE_ARRAY else []
			lines.append("#%s: %s" % [str(entity.get("id", i)),
				", ".join(comps)])
		else:
			lines.append("#%d: %s" % [i, str(entity)])
	if entities.size() > MAX_ENTITY_ROWS:
		lines.append("... (%d more matching, not shown)" % [
			entities.size() - MAX_ENTITY_ROWS])
	_detail.text = "\n".join(lines)
