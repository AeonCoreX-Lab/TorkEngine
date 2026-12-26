@tool
extends VBoxContainer
## "Tork Sequencer" dock: tracks/keyframes list editor over a
## tork_sequencer timeline JSON document, with a playhead scrub
## slider previewing sampled values. All logic lives in
## sequencer_model.gd (mirroring the Rust track/timeline/easing
## rules); this file is only widgets.
##
## Honest limits: list editor, not a visual timeline canvas; the
## scrub preview samples continuous tracks and names the next
## audio/event item — it does not play audio, move cameras or
## fire events (in Rust those fire on playhead crossing during
## playback, and cues are handed to the game to execute).
## tork_sequencer has no JSON loader yet; the exported file is
## the interchange document for that future loader.

const SeqModel := preload("res://addons/tork_editor/src/sequencer_model.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/sequencer_path"
const DEFAULT_PATH := "res://tork_sequencer.json"

var model: RefCounted = SeqModel.example()

var _list: ItemList
var _type_picker: OptionButton
var _target_edit: LineEdit
var _channel_edit: LineEdit
var _key_time: SpinBox
var _key_value: SpinBox
var _key_name: LineEdit
var _playhead: HSlider
var _playhead_label: Label
var _preview: Label
var _path_edit: LineEdit
var _status: Label


func _ready() -> void:
	name = "Tork Sequencer"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine Sequencer"))

	var intro := Label.new()
	intro.text = "Tracks/keyframes editor for a tork_sequencer " \
		+ "timeline. Scrub the playhead to preview sampled values; " \
		+ "export JSON for the game. Audio/event items fire on " \
		+ "crossing in playback — scrubbing here is silent."
	intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	intro.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(intro)

	_list = ItemList.new()
	_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_list.custom_minimum_size = Vector2(0, 140)
	add_child(_list)

	var track_row := HBoxContainer.new()
	_type_picker = OptionButton.new()
	for track_type in SeqModel.TRACK_TYPES:
		_type_picker.add_item(str(track_type))
	track_row.add_child(_type_picker)
	_target_edit = LineEdit.new()
	_target_edit.placeholder_text = "target"
	_target_edit.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	track_row.add_child(_target_edit)
	_channel_edit = LineEdit.new()
	_channel_edit.placeholder_text = "channel"
	_channel_edit.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	track_row.add_child(_channel_edit)
	add_child(track_row)

	var track_buttons := HBoxContainer.new()
	var add_track_button := Button.new()
	add_track_button.text = "Add track"
	add_track_button.pressed.connect(_on_add_track)
	track_buttons.add_child(add_track_button)
	var remove_track_button := Button.new()
	remove_track_button.text = "Remove selected track"
	remove_track_button.pressed.connect(_on_remove_track)
	track_buttons.add_child(remove_track_button)
	add_child(track_buttons)

	var key_row := HBoxContainer.new()
	_key_time = SpinBox.new()
	_key_time.min_value = 0.0
	_key_time.max_value = 3600.0
	_key_time.step = 0.1
	_key_time.prefix = "t="
	key_row.add_child(_key_time)
	_key_value = SpinBox.new()
	_key_value.min_value = -1000.0
	_key_value.max_value = 1000.0
	_key_value.step = 0.1
	_key_value.prefix = "v/x="
	key_row.add_child(_key_value)
	_key_name = LineEdit.new()
	_key_name.placeholder_text = "camera/clip/event name"
	_key_name.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	key_row.add_child(_key_name)
	add_child(key_row)

	var add_key_button := Button.new()
	add_key_button.text = "Add key to selected track (value = blendshape weight / transform x)"
	add_key_button.pressed.connect(_on_add_key)
	add_child(add_key_button)

	_playhead_label = Label.new()
	add_child(_playhead_label)
	_playhead = HSlider.new()
	_playhead.min_value = 0.0
	_playhead.max_value = model.duration
	_playhead.step = 0.01
	_playhead.value_changed.connect(func(_v: float) -> void: _refresh_preview())
	add_child(_playhead)
	_preview = Label.new()
	_preview.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_preview)

	_path_edit = LineEdit.new()
	_path_edit.text = str(ProjectSettings.get_setting(
		SETTING_PATH, DEFAULT_PATH))
	_path_edit.placeholder_text = "res://tork_sequencer.json"
	add_child(_path_edit)

	var file_row := HBoxContainer.new()
	var export_button := Button.new()
	export_button.text = "Export JSON"
	export_button.pressed.connect(_on_export)
	file_row.add_child(export_button)
	var import_button := Button.new()
	import_button.text = "Import JSON"
	import_button.pressed.connect(_on_import)
	file_row.add_child(import_button)
	var validate_button := Button.new()
	validate_button.text = "Validate"
	validate_button.pressed.connect(_on_validate)
	file_row.add_child(validate_button)
	add_child(file_row)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)
	_refresh("Starter timeline loaded (camera, hero transform, " \
		+ "smile blendshape, audio cue, particle marker).")


func _selected_track() -> int:
	var selected := _list.get_selected_items()
	return selected[0] if not selected.is_empty() else -1


func _refresh(status: String) -> void:
	_list.clear()
	for i in model.tracks.size():
		var track: Dictionary = model.tracks[i]
		var who := str(track["type"])
		if not str(track.get("target", "")).is_empty():
			who += " · " + str(track["target"])
		if not str(track.get("channel", "")).is_empty():
			who += "/" + str(track["channel"])
		var times: Array = []
		for key in track["keys"]:
			times.append("%.2fs" % float(key["time"]))
		_list.add_item("%d. %s — %d key(s)%s" % [i, who,
			track["keys"].size(),
			" at " + ", ".join(times) if not times.is_empty() else ""])
	_playhead.max_value = maxf(model.duration, 0.01)
	_status.text = status
	_refresh_preview()


func _refresh_preview() -> void:
	var t := _playhead.value
	_playhead_label.text = "Playhead %.2fs / %.2fs (%s)" % [
		t, model.duration, model.mode]
	var sampled: Dictionary = model.sample(t)
	var lines: Array = []
	if not sampled["camera"].is_empty():
		var camera: Dictionary = sampled["camera"]
		var line := "camera: %s" % camera["camera_id"]
		if str(camera["previous_camera_id"]) != "":
			line += " (fading from %s, blend %.2f)" % [
				camera["previous_camera_id"], float(camera["blend"])]
		lines.append(line)
	for entry in sampled["transforms"]:
		lines.append("%s pos %s scale %s" % [entry["target"],
			str(entry["position"]), str(entry["scale"])])
	for entry in sampled["blendshapes"]:
		lines.append("%s/%s = %.3f" % [entry["target"],
			entry["channel"], float(entry["value"])])
	for entry in sampled["upcoming"]:
		lines.append("next %s: %s at %.2fs" % [entry["type"],
			entry["name"], float(entry["time"])])
	_preview.text = "\n".join(lines) if not lines.is_empty() \
		else "(nothing sampled at this playhead)"


func _on_add_track() -> void:
	var track_type := _type_picker.get_item_text(_type_picker.selected)
	var index: int = model.add_track(track_type,
		_target_edit.text.strip_edges(), _channel_edit.text.strip_edges())
	_refresh("Added %s track %d." % [track_type, index]
		if index >= 0 else "Unknown track type '%s'." % track_type)


func _on_remove_track() -> void:
	var index := _selected_track()
	if index < 0:
		_refresh("Select a track in the list first.")
		return
	model.remove_track(index)
	_refresh("Removed track %d." % index)


func _on_add_key() -> void:
	var index := _selected_track()
	if index < 0:
		_refresh("Select a track in the list first.")
		return
	var track_type := str(model.tracks[index]["type"])
	var key := {"time": _key_time.value}
	var name_text := _key_name.text.strip_edges()
	match track_type:
		"camera":
			if name_text != "":
				key["camera_id"] = name_text
		"transform":
			key["position"] = [_key_value.value, 0.0, 0.0]
		"blendshape":
			key["value"] = _key_value.value
		"audio":
			if name_text != "":
				key["clip_id"] = name_text
		"event":
			if name_text != "":
				key["name"] = name_text
	var error: String = model.add_key(index, key)
	_refresh("Added key at %.2fs to track %d." % [_key_time.value, index]
		if error.is_empty() else error)


func _on_validate() -> void:
	var result: Dictionary = model.validate()
	var text := "Valid timeline." if result["ok"] \
		else "Invalid:\n" + "\n".join(result["errors"])
	if not result["warnings"].is_empty():
		text += "\nWarnings:\n" + "\n".join(result["warnings"])
	_refresh(text)


func _on_export() -> void:
	var path := _path_edit.text.strip_edges()
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		_refresh("Cannot open %s for writing (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	file.store_string(model.to_json() + "\n")
	file.close()
	_refresh("Exported %d track(s) to %s." % [model.tracks.size(), path])


func _on_import() -> void:
	var path := _path_edit.text.strip_edges()
	if not FileAccess.file_exists(path):
		_refresh("No file at %s." % path)
		return
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		_refresh("Cannot open %s (error %d)." % [path, FileAccess.get_open_error()])
		return
	var error: String = model.from_json(file.get_as_text())
	file.close()
	_playhead.value = 0.0
	_refresh("Imported %d track(s) from %s." % [model.tracks.size(), path]
		if error.is_empty() else "Import failed: " + error)
