@tool
extends RefCounted
## Pure-logic model for the "Tork Sequencer" dock: the timeline
## behind the track-lane canvas, over a tork_sequencer JSON
## document, with playhead scrub sampling for value preview.
## No UI in this file, so the headless harness can exercise it.
##
## Track types, key fields, easing names and sampling rules mirror
## modules/tork_sequencer/src/{track,timeline,easing}.rs:
## keyframes sorted on insert, re-keying a time replaces it
## (audio/event items may share a time), sampling holds the
## first/last value outside the key range, camera = last cut at
## or before t with optional cross-fade, easing stored on a key
## governs the segment starting at that key. Honest limit:
## tork_sequencer has no serialisation format yet (see its
## README), so this JSON is the editor interchange format a
## future Rust loader must read.
##
## Schema (version 1):
##   {"version": 1, "kind": "tork_sequencer_timeline",
##    "duration": 10.0, "mode": "clamp|loop|pingpong",
##    "tracks": [
##      {"type": "camera", "keys": [{"time": 0.0,
##        "camera_id": "cam_a", "blend_duration": 0.0}]},
##      {"type": "transform", "target": "hero", "keys": [{"time": 0.0,
##        "position": [0,0,0], "rotation": [0,0,0,1],
##        "scale": [1,1,1], "easing": "linear"}]},
##      {"type": "blendshape", "target": "hero", "channel": "smile",
##       "keys": [{"time": 0.0, "value": 0.0, "easing": "linear"}]},
##      {"type": "audio", "keys": [{"time": 1.0, "clip_id": "sting",
##        "volume": 1.0, "pitch": 1.0}]},
##      {"type": "event", "keys": [{"time": 2.0, "name": "boom",
##        "kind": "event|particle", "payload": ""}]}]}
## The Rust Timeline holds one camera, one audio and one event
## track plus lists of transform/blendshape tracks; validate()
## warns when the document exceeds that shape.

const SCHEMA_VERSION := 1
const SCHEMA_KIND := "tork_sequencer_timeline"
const TRACK_TYPES := ["camera", "transform", "blendshape", "audio", "event"]
const MODES := ["clamp", "loop", "pingpong"]
## Easing enum names from easing.rs, in JSON snake_case.
const EASINGS := ["linear", "step", "smooth_step", "ease_in_quad",
	"ease_out_quad", "ease_in_out_quad", "ease_in_cubic",
	"ease_out_cubic", "ease_in_out_cubic", "ease_out_back"]
## Track types whose keys replace on duplicate time (Rust
## insert_sorted); audio/event append instead.
const REPLACE_ON_REKEY := ["camera", "transform", "blendshape"]

var duration := 10.0
var mode := "clamp"
var tracks: Array = []  # [{type, target, channel, keys: [Dictionary]}]


## Mirror of Easing::apply in easing.rs.
static func apply_easing(name: String, t: float) -> float:
	var x := clampf(t, 0.0, 1.0)
	match name:
		"step":
			return 1.0 if x >= 1.0 else 0.0
		"smooth_step":
			return x * x * (3.0 - 2.0 * x)
		"ease_in_quad":
			return x * x
		"ease_out_quad":
			return 1.0 - (1.0 - x) * (1.0 - x)
		"ease_in_out_quad":
			return 2.0 * x * x if x < 0.5 else 1.0 - pow(-2.0 * x + 2.0, 2.0) / 2.0
		"ease_in_cubic":
			return x * x * x
		"ease_out_cubic":
			return 1.0 - pow(1.0 - x, 3.0)
		"ease_in_out_cubic":
			return 4.0 * x * x * x if x < 0.5 else 1.0 - pow(-2.0 * x + 2.0, 3.0) / 2.0
		"ease_out_back":
			const C1 := 1.70158
			return 1.0 + (C1 + 1.0) * pow(x - 1.0, 3.0) + C1 * pow(x - 1.0, 2.0)
		_:
			return x


## Default key for a track type at a time (editor "add key").
static func default_key(track_type: String, time: float) -> Dictionary:
	match track_type:
		"camera":
			return {"time": time, "camera_id": "camera", "blend_duration": 0.0}
		"transform":
			return {"time": time, "position": [0.0, 0.0, 0.0],
				"rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0],
				"easing": "linear"}
		"blendshape":
			return {"time": time, "value": 0.0, "easing": "linear"}
		"audio":
			return {"time": time, "clip_id": "clip", "volume": 1.0, "pitch": 1.0}
		"event":
			return {"time": time, "name": "event", "kind": "event", "payload": ""}
	return {}


## Add a track; returns its index or -1 for an unknown type.
func add_track(track_type: String, target: String = "",
		channel: String = "") -> int:
	if not TRACK_TYPES.has(track_type):
		return -1
	tracks.append({"type": track_type, "target": target,
		"channel": channel, "keys": []})
	return tracks.size() - 1


func remove_track(index: int) -> bool:
	if index < 0 or index >= tracks.size():
		return false
	tracks.remove_at(index)
	return true


## Insert a key keeping keys sorted by time; re-keying an existing
## time replaces it for camera/transform/blendshape tracks.
## Returns "" or an error message.
func add_key(track_index: int, key: Dictionary) -> String:
	if track_index < 0 or track_index >= tracks.size():
		return "unknown track %d" % track_index
	if not key.has("time"):
		return "key needs a 'time'"
	var track: Dictionary = tracks[track_index]
	var merged := default_key(str(track["type"]), float(key["time"]))
	for field in key:
		merged[field] = key[field]
	var keys: Array = track["keys"]
	if REPLACE_ON_REKEY.has(str(track["type"])):
		for i in keys.size():
			if is_equal_approx(float(keys[i]["time"]), float(merged["time"])):
				keys[i] = merged
				return ""
	keys.append(merged)
	keys.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		return float(a["time"]) < float(b["time"]))
	return ""


func remove_key(track_index: int, key_index: int) -> bool:
	if track_index < 0 or track_index >= tracks.size():
		return false
	var keys: Array = tracks[track_index]["keys"]
	if key_index < 0 or key_index >= keys.size():
		return false
	keys.remove_at(key_index)
	return true


## Move a key to a new time (canvas drag), keeping its fields.
## Replace-on-rekey rules apply to the destination time, like
## add_key. Returns the key's new index, or -1 on bad input.
func move_key(track_index: int, key_index: int, new_time: float) -> int:
	if track_index < 0 or track_index >= tracks.size():
		return -1
	var keys: Array = tracks[track_index]["keys"]
	if key_index < 0 or key_index >= keys.size() or new_time < 0.0:
		return -1
	var key: Dictionary = keys[key_index].duplicate(true)
	keys.remove_at(key_index)
	key["time"] = new_time
	if add_key(track_index, key) != "":
		return -1
	# add_key re-sorts (and may replace); find the moved key.
	for i in keys.size():
		if is_equal_approx(float(keys[i]["time"]), new_time):
			return i
	return -1


## Discrete cues crossed moving the playhead from `from_t` to
## `to_t` in unwrapped playback time, half-open (from, to] like
## Timeline::events_between in Rust: audio before markers at the
## same instant, loop wraps included, reverse fires nothing.
## The dock's transport uses this to list fired cues; scrubbing
## by hand does not call it (silent, like Rust).
func cues_between(from_t: float, to_t: float) -> Array:
	var fired: Array = []
	if to_t <= from_t or duration <= 0.000000001:
		return fired
	for track in tracks:
		var track_type := str(track["type"])
		if track_type not in ["audio", "event"]:
			continue
		for key in track["keys"]:
			var base := float(key["time"])
			# Every loop wrap of this cue inside (from_t, to_t].
			var first_wrap := 0
			if mode == "loop":
				first_wrap = maxi(0,
					int(floor((from_t - base) / duration)) + 1)
			var wrap := first_wrap
			while true:
				var at := base + float(wrap) * duration \
					if mode == "loop" else base
				if at > to_t:
					break
				if at > from_t:
					fired.append({"type": track_type, "time": at,
						"timeline_time": base,
						"name": str(key.get("clip_id",
							key.get("name", "")))})
				if mode != "loop":
					break
				wrap += 1
	fired.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		if not is_equal_approx(float(a["time"]), float(b["time"])):
			return float(a["time"]) < float(b["time"])
		return str(a["type"]) == "audio" and str(b["type"]) != "audio")
	return fired


func total_keys() -> int:
	var n := 0
	for track in tracks:
		n += track["keys"].size()
	return n


## Mirror of Timeline::normalize_time.
func normalize_time(t: float) -> float:
	if duration <= 0.000000001:
		return 0.0
	match mode:
		"loop":
			return fposmod(t, duration)
		"pingpong":
			var period := 2.0 * duration
			var m := fposmod(t, period)
			return m if m <= duration else period - m
		_:
			return clampf(t, 0.0, duration)


static func _segment(keys: Array, t: float) -> Dictionary:
	# {a: key, b: key-or-empty, u: eased segment parameter}
	var first: Dictionary = keys[0]
	if t <= float(first["time"]):
		return {"a": first, "b": {}, "u": 0.0}
	var idx := 0
	for i in keys.size():
		if float(keys[i]["time"]) <= t:
			idx = i
	var a: Dictionary = keys[idx]
	if idx + 1 >= keys.size():
		return {"a": a, "b": {}, "u": 0.0}
	var b: Dictionary = keys[idx + 1]
	var span := float(b["time"]) - float(a["time"])
	var u := (t - float(a["time"])) / span if span > 0.000000001 else 1.0
	return {"a": a, "b": b, "u": apply_easing(str(a.get("easing", "linear")), u)}


static func _lerp3(a: Array, b: Array, u: float) -> Array:
	return [lerpf(float(a[0]), float(b[0]), u),
		lerpf(float(a[1]), float(b[1]), u),
		lerpf(float(a[2]), float(b[2]), u)]


## Quaternion slerp (shortest arc) over [x, y, z, w], mirroring
## the Rust Transform lerp used by TransformTrack::sample.
static func _slerp4(a: Array, b: Array, u: float) -> Array:
	var qa := Quaternion(float(a[0]), float(a[1]), float(a[2]), float(a[3]))
	var qb := Quaternion(float(b[0]), float(b[1]), float(b[2]), float(b[3]))
	if qa.length_squared() < 0.000001:
		qa = Quaternion.IDENTITY
	if qb.length_squared() < 0.000001:
		qb = Quaternion.IDENTITY
	var q := qa.normalized().slerp(qb.normalized(), clampf(u, 0.0, 1.0))
	return [q.x, q.y, q.z, q.w]


## Playhead scrub preview: sample every continuous track at t
## (normalised per mode). Discrete audio/event items are listed
## when they fall exactly at the scrub time is NOT how playback
## fires them — they fire on crossing in Rust — so the preview
## instead reports the next upcoming cue/marker per track.
## Returns {time, camera, transforms, blendshapes, upcoming}.
func sample(t: float) -> Dictionary:
	var time := normalize_time(t)
	var result := {"time": time, "camera": {}, "transforms": [],
		"blendshapes": [], "upcoming": []}
	for track in tracks:
		var keys: Array = track["keys"]
		if keys.is_empty():
			continue
		match str(track["type"]):
			"camera":
				var active: Dictionary = {}
				var previous_id := ""
				for key in keys:
					if float(key["time"]) <= time:
						if not active.is_empty():
							previous_id = str(active["camera_id"])
						active = key
				if not active.is_empty():
					var blend := 1.0
					var blend_duration := float(active.get("blend_duration", 0.0))
					if blend_duration > 0.000000001 and previous_id != "":
						blend = clampf((time - float(active["time"]))
							/ blend_duration, 0.0, 1.0)
					result["camera"] = {"camera_id": str(active["camera_id"]),
						"previous_camera_id": previous_id if blend < 1.0 else "",
						"blend": blend}
			"transform":
				var seg := _segment(keys, time)
				var a: Dictionary = seg["a"]
				var value := {"target": str(track["target"]),
					"position": a["position"].duplicate(),
					"rotation": a["rotation"].duplicate(),
					"scale": a["scale"].duplicate()}
				if not seg["b"].is_empty():
					var b: Dictionary = seg["b"]
					value["position"] = _lerp3(a["position"], b["position"], seg["u"])
					value["rotation"] = _slerp4(a["rotation"], b["rotation"], seg["u"])
					value["scale"] = _lerp3(a["scale"], b["scale"], seg["u"])
				result["transforms"].append(value)
			"blendshape":
				var seg := _segment(keys, time)
				var a: Dictionary = seg["a"]
				var value := float(a["value"])
				if not seg["b"].is_empty():
					value = lerpf(value, float(seg["b"]["value"]), seg["u"])
				result["blendshapes"].append({"target": str(track["target"]),
					"channel": str(track["channel"]), "value": value})
			"audio", "event":
				for key in keys:
					if float(key["time"]) >= time:
						result["upcoming"].append({"type": str(track["type"]),
							"time": float(key["time"]),
							"name": str(key.get("clip_id", key.get("name", "")))})
						break
	return result


## Structural validation. Returns {ok, errors, warnings};
## warnings cover shapes the Rust Timeline cannot hold yet
## (more than one camera/audio/event track).
func validate() -> Dictionary:
	var errors: Array = []
	var warnings: Array = []
	if duration < 0.0:
		errors.append("duration must be >= 0")
	if not MODES.has(mode):
		errors.append("unknown play mode '%s'" % mode)
	var single_counts := {"camera": 0, "audio": 0, "event": 0}
	for i in tracks.size():
		var track: Dictionary = tracks[i]
		var track_type := str(track["type"])
		if not TRACK_TYPES.has(track_type):
			errors.append("track %d: unknown type '%s'" % [i, track_type])
			continue
		if single_counts.has(track_type):
			single_counts[track_type] += 1
		if track_type in ["transform", "blendshape"] \
				and str(track.get("target", "")).is_empty():
			errors.append("track %d (%s) needs a target" % [i, track_type])
		if track_type == "blendshape" and str(track.get("channel", "")).is_empty():
			errors.append("track %d (blendshape) needs a channel" % i)
		for key in track["keys"]:
			if float(key.get("time", -1.0)) < 0.0:
				errors.append("track %d: key time must be >= 0" % i)
			if key.has("easing") and not EASINGS.has(str(key["easing"])):
				errors.append("track %d: unknown easing '%s'" % [i, key["easing"]])
	for track_type in single_counts:
		if single_counts[track_type] > 1:
			warnings.append("Rust Timeline holds one %s track; %d present" % [
				track_type, single_counts[track_type]])
	return {"ok": errors.is_empty(), "errors": errors, "warnings": warnings}


func to_dict() -> Dictionary:
	var out_tracks: Array = []
	for track in tracks:
		out_tracks.append({"type": str(track["type"]),
			"target": str(track.get("target", "")),
			"channel": str(track.get("channel", "")),
			"keys": track["keys"].duplicate(true)})
	return {"version": SCHEMA_VERSION, "kind": SCHEMA_KIND,
		"duration": duration, "mode": mode, "tracks": out_tracks}


func to_json() -> String:
	return JSON.stringify(to_dict(), "\t")


## Replace the timeline from a parsed dictionary. Returns "" or
## an error message; on error the current timeline is untouched.
func from_dict(data: Variant) -> String:
	if typeof(data) != TYPE_DICTIONARY:
		return "sequencer JSON must be an object"
	if int(data.get("version", 0)) != SCHEMA_VERSION:
		return "unsupported sequencer version %s (expected %d)" % [
			str(data.get("version", "?")), SCHEMA_VERSION]
	if typeof(data.get("tracks")) != TYPE_ARRAY:
		return "sequencer JSON has no 'tracks' array"
	var parsed: Array = []
	for entry in data["tracks"]:
		if typeof(entry) != TYPE_DICTIONARY or not entry.has("type"):
			return "each sequencer track needs a 'type'"
		var track_type := str(entry["type"])
		if not TRACK_TYPES.has(track_type):
			return "unknown sequencer track type '%s'" % track_type
		var keys: Array = []
		if typeof(entry.get("keys")) == TYPE_ARRAY:
			for raw_key in entry["keys"]:
				if typeof(raw_key) != TYPE_DICTIONARY or not raw_key.has("time"):
					return "each sequencer key needs a 'time'"
				var key := default_key(track_type, float(raw_key["time"]))
				for field in raw_key:
					key[field] = raw_key[field]
				keys.append(key)
		keys.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
			return float(a["time"]) < float(b["time"]))
		parsed.append({"type": track_type,
			"target": str(entry.get("target", "")),
			"channel": str(entry.get("channel", "")), "keys": keys})
	duration = maxf(0.0, float(data.get("duration", 10.0)))
	mode = str(data.get("mode", "clamp"))
	if not MODES.has(mode):
		mode = "clamp"
	tracks = parsed
	return ""


func from_json(text: String) -> String:
	var json := JSON.new()
	if json.parse(text) != OK:
		return "invalid JSON: %s (line %d)" % [
			json.get_error_message(), json.get_error_line()]
	return from_dict(json.data)


## Starter timeline: camera cut with cross-fade, a hero transform
## move, a smile blendshape, one audio cue, one particle marker.
static func example() -> RefCounted:
	var model = load("res://addons/tork_editor/src/sequencer_model.gd").new()
	model.duration = 6.0
	var camera: int = model.add_track("camera")
	model.add_key(camera, {"time": 0.0, "camera_id": "cam_wide"})
	model.add_key(camera, {"time": 3.0, "camera_id": "cam_close",
		"blend_duration": 1.0})
	var hero: int = model.add_track("transform", "hero")
	model.add_key(hero, {"time": 0.0, "position": [0.0, 0.0, 0.0]})
	model.add_key(hero, {"time": 4.0, "position": [4.0, 0.0, 0.0]})
	var smile: int = model.add_track("blendshape", "hero", "smile")
	model.add_key(smile, {"time": 1.0, "value": 0.0, "easing": "smooth_step"})
	model.add_key(smile, {"time": 2.0, "value": 1.0})
	var audio: int = model.add_track("audio")
	model.add_key(audio, {"time": 3.0, "clip_id": "sting"})
	var events: int = model.add_track("event")
	model.add_key(events, {"time": 3.5, "name": "sparkle",
		"kind": "particle", "payload": "fx_sparkle"})
	return model
