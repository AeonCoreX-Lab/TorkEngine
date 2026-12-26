@tool
extends VBoxContainer
## "Tork Sequencer" dock: visual timeline (track lanes,
## keyframe diamonds, audio/event cue markers, playhead) over a
## tork_sequencer timeline JSON document. All logic lives in
## sequencer_model.gd (mirroring the Rust track/timeline/easing
## rules); the lane canvas is sequencer_canvas.gd; this file is
## widgets, transport and wiring.
##
## Interactions: click/drag the ruler or a lane to scrub
## (silent, like Rust), click a key/cue to select it, drag it to
## move it in time, double-click a lane to add a key/cue there.
## Play runs the transport in the editor: continuous tracks are
## sampled for the preview and crossed audio/event cues are
## listed as fired -- it does not play audio, move cameras or
## fire game events (in Rust those cues are handed to the game).
## tork_sequencer has no JSON loader yet; export is the
## interchange document for that future loader.

const SeqModel := preload("res://addons/tork_editor/src/sequencer_model.gd")
const SeqCanvas := preload("res://addons/tork_editor/src/sequencer_canvas.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/sequencer_path"
const DEFAULT_PATH := "res://tork_sequencer.json"

var model: RefCounted = SeqModel.example()
var selected_track := -1
var selected_key := -1

var _canvas: Control
var _type_picker: OptionButton
var _target_edit: LineEdit
var _channel_edit: LineEdit
var _key_time: SpinBox
var _key_value: SpinBox
var _key_name: LineEdit
var _duration_spin: SpinBox
var _mode_picker: OptionButton
var _speed_spin: SpinBox
var _play_button: Button
var _playhead: HSlider
var _playhead_label: Label
var _preview: Label
var _fired_label: Label
var _path_edit: LineEdit
var _status: Label

var _playing := false
var _unwrapped := 0.0
var _fired: Array = []
var _syncing := false


func _ready() -> void:
	name = "Tork Sequencer"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine Sequencer"))

	var intro := Label.new()
	intro.text = "Timeline for a tork_sequencer sequence. Scrub " \
		+ "or press Play to preview sampled values and crossed " \
		+ "cues; double-click a lane to add a key/cue, drag " \
		+ "keys to move them. Preview is silent - no audio, " \
		+ "camera moves or game events."
	intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	intro.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(intro)

	_canvas = SeqCanvas.new()
	_canvas.model = model
	_canvas.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_canvas.custom_minimum_size = Vector2(0, 160)
	_canvas.playhead_scrubbed.connect(set_playhead)
	_canvas.key_selected.connect(_on_key_selected)
	_canvas.key_moved.connect(_on_key_moved)
	_canvas.add_key_requested.connect(_on_canvas_add_key)
	_canvas.track_selected.connect(_on_track_selected)
	add_child(_canvas)

	var transport := HFlowContainer.new()
	_play_button = _button("Play", _on_play_pause)
	transport.add_child(_play_button)
	transport.add_child(_button("Stop", _on_stop))
	_speed_spin = SpinBox.new()
	_speed_spin.min_value = 0.1
	_speed_spin.max_value = 4.0
	_speed_spin.step = 0.1
	_speed_spin.value = 1.0
	_speed_spin.prefix = "speed x"
	_speed_spin.custom_minimum_size = Vector2(128, 0)
	transport.add_child(_speed_spin)
	_duration_spin = SpinBox.new()
	_duration_spin.min_value = 0.0
	_duration_spin.max_value = 3600.0
	_duration_spin.step = 0.5
	_duration_spin.value = model.duration
	_duration_spin.prefix = "duration "
	_duration_spin.suffix = "s"
	_duration_spin.custom_minimum_size = Vector2(168, 0)
	_duration_spin.value_changed.connect(_on_duration_changed)
	transport.add_child(_duration_spin)
	_mode_picker = OptionButton.new()
	for mode_name in SeqModel.MODES:
		_mode_picker.add_item(str(mode_name))
	_mode_picker.selected = SeqModel.MODES.find(model.mode)
	_mode_picker.item_selected.connect(_on_mode_selected)
	transport.add_child(_mode_picker)
	add_child(transport)

	_playhead_label = Label.new()
	add_child(_playhead_label)
	_playhead = HSlider.new()
	_playhead.min_value = 0.0
	_playhead.max_value = model.duration
	_playhead.step = 0.01
	_playhead.value_changed.connect(func(v: float) -> void:
		if not _syncing:
			set_playhead(v))
	add_child(_playhead)
	_preview = Label.new()
	_preview.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_preview)
	_fired_label = Label.new()
	_fired_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_fired_label.add_theme_color_override(
		"font_color", TorkTheme.TEXT_MUTED)
	add_child(_fired_label)

	var track_row := HFlowContainer.new()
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

	var track_buttons := HFlowContainer.new()
	track_buttons.add_child(_button("Add track", _on_add_track))
	track_buttons.add_child(_button("Remove selected track",
		_on_remove_track))
	track_buttons.add_child(_button("Delete selected key",
		_on_delete_key))
	add_child(track_buttons)

	var key_row := HFlowContainer.new()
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
	var add_key_button := _button("Add key to selected track", _on_add_key)
	add_key_button.tooltip_text = "Value = blendshape weight / transform x; " \
		+ "name = camera/clip/event name"
	add_child(add_key_button)

	_path_edit = LineEdit.new()
	_path_edit.text = str(ProjectSettings.get_setting(
		SETTING_PATH, DEFAULT_PATH))
	_path_edit.placeholder_text = "res://tork_sequencer.json"
	add_child(_path_edit)

	var file_row := HFlowContainer.new()
	file_row.add_child(_button("Export JSON", _on_export))
	file_row.add_child(_button("Import JSON", _on_import))
	file_row.add_child(_button("Validate", _on_validate))
	add_child(file_row)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)
	_refresh("Starter timeline loaded (camera, hero transform, " \
		+ "smile blendshape, audio cue, particle marker).")


func _button(text: String, handler: Callable) -> Button:
	var button := Button.new()
	button.text = text
	button.pressed.connect(handler)
	return button


## Move the playhead (scrub or transport), sync canvas + slider,
## refresh the sampled-value preview. Scrubbing fires no cues.
func set_playhead(time: float) -> void:
	var normalized: float = model.normalize_time(time)
	_canvas.playhead = normalized
	_canvas.queue_redraw()
	_syncing = true
	_playhead.max_value = maxf(model.duration, 0.01)
	_playhead.value = normalized
	_syncing = false
	_refresh_preview(normalized)


func playhead_time() -> float:
	return _canvas.playhead


func _refresh(status: String) -> void:
	_canvas.model = model
	_canvas.selected_track = selected_track
	_canvas.selected_key = selected_key
	_canvas.refresh()
	_status.text = status
	set_playhead(_canvas.playhead)


func _refresh_preview(t: float) -> void:
	_playhead_label.text = "Playhead %.2fs / %.2fs (%s)%s" % [
		t, model.duration, model.mode,
		" - playing" if _playing else ""]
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


# --- Transport ---

func _on_play_pause() -> void:
	_playing = not _playing
	if _playing and _unwrapped == 0.0:
		# Rust Player fires cues at t=0 on the first step from
		# the start; start just before zero so cues_between's
		# half-open (from, to] includes them.
		_unwrapped = -0.0001
	_play_button.text = "Pause" if _playing else "Play"
	_refresh_preview(playhead_time())


func _on_stop() -> void:
	_playing = false
	_unwrapped = 0.0
	_fired.clear()
	_play_button.text = "Play"
	_fired_label.text = ""
	set_playhead(0.0)


func _process(delta: float) -> void:
	if not _playing:
		return
	var from_t := _unwrapped
	_unwrapped += delta * _speed_spin.value
	for cue in model.cues_between(from_t, _unwrapped):
		_fired.append(cue)
	if not _fired.is_empty():
		var names: Array = []
		for cue in _fired:
			names.append("%s '%s' @%.2fs" % [cue["type"],
				cue["name"], float(cue["timeline_time"])])
		_fired_label.text = "Cues crossed (preview only): " \
			+ ", ".join(names)
	if model.mode == "clamp" and _unwrapped >= model.duration:
		_unwrapped = model.duration
		_playing = false
		_play_button.text = "Play"
	set_playhead(_unwrapped)


# --- Canvas / selection ---

func _on_track_selected(track_index: int) -> void:
	selected_track = track_index
	selected_key = -1
	_refresh("Selected track %d (%s)." % [track_index,
		model.tracks[track_index]["type"]])


func _on_key_selected(track_index: int, key_index: int) -> void:
	selected_track = track_index
	selected_key = key_index
	var key: Dictionary = model.tracks[track_index]["keys"][key_index]
	_key_time.value = float(key["time"])
	_refresh("Selected %s key at %.2fs on track %d: %s" % [
		model.tracks[track_index]["type"], float(key["time"]),
		track_index, str(key)])


func _on_key_moved(track_index: int, key_index: int,
		new_time: float) -> void:
	var new_index: int = model.move_key(track_index, key_index, new_time)
	selected_track = track_index
	selected_key = new_index
	_refresh("Moved key to %.2fs on track %d." % [new_time, track_index]
		if new_index >= 0 else "Could not move that key.")


func _on_canvas_add_key(track_index: int, time: float) -> void:
	selected_track = track_index
	_key_time.value = snappedf(time, 0.01)
	_add_key_to_track(track_index, snappedf(time, 0.01))


func _on_duration_changed(value: float) -> void:
	model.duration = maxf(value, 0.1)
	_refresh("Duration %.2fs." % value)


func _on_mode_selected(index: int) -> void:
	model.mode = str(SeqModel.MODES[index])
	_refresh("Play mode: %s." % model.mode)


# --- Tracks / keys ---

func _on_add_track() -> void:
	var track_type := _type_picker.get_item_text(_type_picker.selected)
	var index: int = model.add_track(track_type,
		_target_edit.text.strip_edges(), _channel_edit.text.strip_edges())
	selected_track = index
	selected_key = -1
	_refresh("Added %s track %d." % [track_type, index]
		if index >= 0 else "Unknown track type '%s'." % track_type)


func _on_remove_track() -> void:
	if selected_track < 0:
		_refresh("Select a track lane first.")
		return
	var index := selected_track
	model.remove_track(index)
	selected_track = -1
	selected_key = -1
	_refresh("Removed track %d." % index)


func _on_delete_key() -> void:
	if selected_track < 0 or selected_key < 0:
		_refresh("Select a key/cue on the timeline first.")
		return
	model.remove_key(selected_track, selected_key)
	_refresh("Deleted key %d from track %d." % [
		selected_key, selected_track])
	selected_key = -1
	_canvas.selected_key = -1
	_canvas.queue_redraw()


func _on_add_key() -> void:
	if selected_track < 0:
		_refresh("Select a track lane first.")
		return
	_add_key_to_track(selected_track, _key_time.value)


func _add_key_to_track(index: int, time: float) -> void:
	var track_type := str(model.tracks[index]["type"])
	var key := {"time": time}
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
	_refresh("Added key at %.2fs to track %d." % [time, index]
		if error.is_empty() else error)


# --- Validate / files ---

func _on_validate() -> void:
	var result: Dictionary = model.validate()
	var text := "Valid timeline (%d track(s), %d key(s)/cue(s))." % [
		model.tracks.size(), model.total_keys()] if result["ok"] \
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
		_refresh("Cannot open %s (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	var error: String = model.from_json(file.get_as_text())
	file.close()
	selected_track = -1
	selected_key = -1
	_on_stop()
	_duration_spin.value = model.duration
	_mode_picker.selected = maxi(SeqModel.MODES.find(model.mode), 0)
	_refresh("Imported %d track(s) from %s." % [model.tracks.size(), path]
		if error.is_empty() else "Import failed: " + error)
