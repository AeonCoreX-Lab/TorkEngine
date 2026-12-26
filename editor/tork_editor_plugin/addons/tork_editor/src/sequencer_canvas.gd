@tool
extends Control
## Visual timeline canvas for the "Tork Sequencer" dock: ruler,
## one lane per track, keyframe diamonds (camera / transform /
## blendshape), cue markers (audio / event), and the playhead.
## Drawing + pointer geometry only; the dock owns the model.
##
## Interactions (emitted as signals):
## - click/drag on ruler or empty lane: scrub the playhead
## - click a key/cue: select it; drag it: move it in time
##   (key_moved fires on release, ghost shown while dragging)
## - double-click a lane: add a key/cue at that time
## Scrubbing is silent by design (see sequencer_model.gd).

signal playhead_scrubbed(time: float)
signal key_selected(track_index: int, key_index: int)
signal key_moved(track_index: int, key_index: int, new_time: float)
signal add_key_requested(track_index: int, time: float)
signal track_selected(track_index: int)

const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const HEADER_WIDTH := 152.0
const RULER_HEIGHT := 22.0
const LANE_HEIGHT := 26.0
const KEY_RADIUS := 6.0

const TRACK_COLORS := {
	"camera": Color("35c4dc"),
	"transform": Color("7ee08a"),
	"blendshape": Color("e08ad8"),
	"audio": Color("ffd166"),
	"event": Color("ff7a1a"),
}

var model: RefCounted
var playhead := 0.0
var selected_track := -1
var selected_key := -1

var _scrubbing := false
var _drag_track := -1
var _drag_key := -1
var _drag_time := 0.0


func refresh() -> void:
	custom_minimum_size = Vector2(0,
		RULER_HEIGHT + LANE_HEIGHT * maxi(_track_count(), 1) + 4)
	queue_redraw()


func _track_count() -> int:
	return model.tracks.size() if model != null else 0


func _duration() -> float:
	return maxf(model.duration, 0.01) if model != null else 1.0


func time_to_x(time: float) -> float:
	var span := maxf(size.x - HEADER_WIDTH - 8.0, 1.0)
	return HEADER_WIDTH + span * clampf(time / _duration(), 0.0, 1.0)


func x_to_time(x: float) -> float:
	var span := maxf(size.x - HEADER_WIDTH - 8.0, 1.0)
	return clampf((x - HEADER_WIDTH) / span, 0.0, 1.0) * _duration()


func lane_top(track_index: int) -> float:
	return RULER_HEIGHT + LANE_HEIGHT * track_index


func track_at_y(y: float) -> int:
	if y < RULER_HEIGHT:
		return -1
	var index := int((y - RULER_HEIGHT) / LANE_HEIGHT)
	return index if index < _track_count() else -1


## Nearest key/cue within grab distance, as Vector2i(track, key)
## or Vector2i(-1, -1).
func key_at_position(pos: Vector2) -> Vector2i:
	if model == null:
		return Vector2i(-1, -1)
	var best := Vector2i(-1, -1)
	var best_distance := KEY_RADIUS + 4.0
	for track_index in model.tracks.size():
		var centre_y := lane_top(track_index) + LANE_HEIGHT * 0.5
		if absf(pos.y - centre_y) > LANE_HEIGHT * 0.5:
			continue
		var keys: Array = model.tracks[track_index]["keys"]
		for key_index in keys.size():
			var at := Vector2(time_to_x(float(keys[key_index]["time"])),
				centre_y)
			var distance := pos.distance_to(at)
			if distance < best_distance:
				best_distance = distance
				best = Vector2i(track_index, key_index)
	return best


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), TorkTheme.NAVY_DARK)
	var font := get_theme_default_font()
	_draw_ruler(font)
	if model == null or model.tracks.is_empty():
		draw_string(font, Vector2(HEADER_WIDTH + 8, RULER_HEIGHT + 18),
			"No tracks yet - add one below.",
			HORIZONTAL_ALIGNMENT_LEFT, -1, 12, TorkTheme.TEXT_MUTED)
	for track_index in _track_count():
		_draw_lane(font, track_index)
	# Playhead over everything.
	var px := time_to_x(playhead)
	draw_line(Vector2(px, 0), Vector2(px, size.y),
		TorkTheme.ORANGE, 2.0)
	draw_colored_polygon(PackedVector2Array([
		Vector2(px - 6, 0), Vector2(px + 6, 0), Vector2(px, 10)]),
		TorkTheme.ORANGE)


func _draw_ruler(font: Font) -> void:
	draw_rect(Rect2(0, 0, size.x, RULER_HEIGHT), TorkTheme.NAVY_PANEL)
	var duration := _duration()
	var step := 1.0
	while duration / step > 24.0:
		step *= 2.0
	var t := 0.0
	while t <= duration + 0.0001:
		var x := time_to_x(t)
		draw_line(Vector2(x, RULER_HEIGHT - 6),
			Vector2(x, RULER_HEIGHT), TorkTheme.TEXT_MUTED, 1.0)
		draw_string(font, Vector2(x + 2, 14), "%.0fs" % t,
			HORIZONTAL_ALIGNMENT_LEFT, -1, 11, TorkTheme.TEXT_MUTED)
		t += step
	draw_string(font, Vector2(6, 14), "track",
		HORIZONTAL_ALIGNMENT_LEFT, -1, 11, TorkTheme.TEXT_MUTED)


func _draw_lane(font: Font, track_index: int) -> void:
	var track: Dictionary = model.tracks[track_index]
	var top := lane_top(track_index)
	var lane := Rect2(0, top, size.x, LANE_HEIGHT)
	var bg := TorkTheme.NAVY_PANEL if track_index % 2 == 0 \
		else TorkTheme.NAVY
	if track_index == selected_track:
		bg = TorkTheme.NAVY_RAISED
	draw_rect(lane, bg)
	draw_line(Vector2(0, top + LANE_HEIGHT),
		Vector2(size.x, top + LANE_HEIGHT), TorkTheme.BORDER, 1.0)
	var color: Color = TRACK_COLORS.get(str(track["type"]),
		TorkTheme.TEXT)
	draw_rect(Rect2(0, top, 4, LANE_HEIGHT), color)
	var label := str(track["type"])
	if not str(track.get("target", "")).is_empty():
		label += " " + str(track["target"])
	if not str(track.get("channel", "")).is_empty():
		label += "/" + str(track["channel"])
	draw_string(font, Vector2(8, top + 17), label,
		HORIZONTAL_ALIGNMENT_LEFT, HEADER_WIDTH - 12, 12,
		TorkTheme.TEXT)
	# Second gridlines inside the lane.
	var t := 0.0
	while t <= _duration() + 0.0001:
		var x := time_to_x(t)
		draw_line(Vector2(x, top), Vector2(x, top + LANE_HEIGHT),
			Color(TorkTheme.BORDER, 0.45), 1.0)
		t += 1.0
	var centre_y := top + LANE_HEIGHT * 0.5
	var keys: Array = track["keys"]
	for key_index in keys.size():
		var key_time := float(keys[key_index]["time"])
		if track_index == _drag_track and key_index == _drag_key:
			key_time = _drag_time
		var at := Vector2(time_to_x(key_time), centre_y)
		var selected := track_index == selected_track \
			and key_index == selected_key
		if str(track["type"]) in ["audio", "event"]:
			# Cue marker: triangle + stem.
			draw_colored_polygon(PackedVector2Array([
				at + Vector2(-KEY_RADIUS, -KEY_RADIUS),
				at + Vector2(KEY_RADIUS, -KEY_RADIUS),
				at + Vector2(0, KEY_RADIUS)]), color)
			draw_line(at + Vector2(0, KEY_RADIUS),
				Vector2(at.x, top + LANE_HEIGHT), color, 1.0)
		else:
			draw_colored_polygon(PackedVector2Array([
				at + Vector2(0, -KEY_RADIUS),
				at + Vector2(KEY_RADIUS, 0),
				at + Vector2(0, KEY_RADIUS),
				at + Vector2(-KEY_RADIUS, 0)]), color)
		if selected:
			draw_arc(at, KEY_RADIUS + 3.0, 0, TAU, 24,
				Color.WHITE, 1.5)


func _gui_input(event: InputEvent) -> void:
	if model == null:
		return
	if event is InputEventMouseButton:
		var button := event as InputEventMouseButton
		if button.button_index != MOUSE_BUTTON_LEFT:
			return
		if button.pressed:
			var hit := key_at_position(button.position)
			if hit.x >= 0:
				_drag_track = hit.x
				_drag_key = hit.y
				_drag_time = float(
					model.tracks[hit.x]["keys"][hit.y]["time"])
				key_selected.emit(hit.x, hit.y)
			elif button.double_click:
				var track_index := track_at_y(button.position.y)
				if track_index >= 0 \
						and button.position.x >= HEADER_WIDTH:
					add_key_requested.emit(track_index,
						x_to_time(button.position.x))
			else:
				var track_index := track_at_y(button.position.y)
				if track_index >= 0:
					track_selected.emit(track_index)
				if button.position.x >= HEADER_WIDTH:
					_scrubbing = true
					playhead_scrubbed.emit(x_to_time(button.position.x))
			accept_event()
		else:
			if _drag_track >= 0:
				var original := float(model.tracks[_drag_track][
					"keys"][_drag_key]["time"])
				if not is_equal_approx(_drag_time, original):
					key_moved.emit(_drag_track, _drag_key, _drag_time)
				_drag_track = -1
				_drag_key = -1
				queue_redraw()
			_scrubbing = false
			accept_event()
	elif event is InputEventMouseMotion:
		var motion := event as InputEventMouseMotion
		if _drag_track >= 0:
			_drag_time = x_to_time(motion.position.x)
			queue_redraw()
			accept_event()
		elif _scrubbing:
			playhead_scrubbed.emit(x_to_time(motion.position.x))
			accept_event()
