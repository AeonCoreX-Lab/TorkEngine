extends SceneTree
## Headless harness for the TorkEngine editor plugin.
##
## Run via tests/run_harness.sh, which assembles a throwaway
## Godot project (this script + project.godot + a copy of
## addons/tork_editor) and runs:
##   godot --headless --path <tmp> --script res://harness.gd
##
## It exercises the pure-logic models behind the PCG and
## Sequencer docks, constructs all four dock controls, and
## re-checks the module-config round-trip. Prints one line per
## check and "HARNESS: <passed>/<total> passed"; exit code is
## non-zero when anything fails. It does not open a real editor
## window, so dock layout/dragging still wants a human look.

const PcgModel := preload("res://addons/tork_editor/src/pcg_graph_model.gd")
const SeqModel := preload("res://addons/tork_editor/src/sequencer_model.gd")
const ModuleConfig := preload("res://addons/tork_editor/src/module_config.gd")
const Registry := preload("res://addons/tork_editor/src/module_registry.gd")

var _passed := 0
var _total := 0


func check(label: String, condition: bool) -> void:
	_total += 1
	if condition:
		_passed += 1
		print("ok %d - %s" % [_total, label])
	else:
		print("FAIL %d - %s" % [_total, label])


var _docks: Array = []
var _dock_names: Array = []


func _initialize() -> void:
	_test_pcg_model()
	_test_sequencer_model()
	_test_existing_logic()
	# Dock _ready() runs once the root enters the tree, i.e. on
	# the first frame; construction checks happen in _process.
	var dock_scripts := {
		"Tork Modules": "res://addons/tork_editor/src/module_panel.gd",
		"Tork ECS": "res://addons/tork_editor/src/ecs_inspector.gd",
		"Tork PCG": "res://addons/tork_editor/src/pcg_dock.gd",
		"Tork Sequencer": "res://addons/tork_editor/src/sequencer_dock.gd",
	}
	for expected_name in dock_scripts:
		var dock: Control = load(dock_scripts[expected_name]).new()
		root.add_child(dock)
		_docks.append(dock)
		_dock_names.append(expected_name)


func _process(_delta: float) -> bool:
	_test_dock_construction()
	print("HARNESS: %d/%d passed" % [_passed, _total])
	quit(0 if _passed == _total else 1)
	return true


func _test_pcg_model() -> void:
	var model = PcgModel.new()
	check("pcg: unknown kind rejected", model.add_node("Nope") == -1)
	var noise: int = model.add_node("NoiseField")
	var mask: int = model.add_node("MaskThreshold")
	var scatter: int = model.add_node("Scatter")
	check("pcg: ids assigned in order", [noise, mask, scatter] == [0, 1, 2])
	check("pcg: defaults mirror Rust fields",
		model.node_by_id(noise)["params"].has("feature_size")
		and model.node_by_id(scatter)["params"].has("min_distance"))
	check("pcg: connect ok", model.connect_nodes(noise, mask) == "")
	check("pcg: duplicate connect rejected",
		model.connect_nodes(noise, mask) != "")
	check("pcg: self connect rejected",
		model.connect_nodes(noise, noise) != "")
	check("pcg: unknown node connect rejected",
		model.connect_nodes(99, mask) != "")
	check("pcg: arity cap enforced on connect",
		model.connect_nodes(scatter, mask) != "")
	check("pcg: scatter accepts masked field",
		model.connect_nodes(mask, scatter) == "")
	var valid: Dictionary = model.validate()
	check("pcg: valid graph validates", valid["ok"])
	check("pcg: topo order respects edges",
		valid["order"].find(noise) < valid["order"].find(mask)
		and valid["order"].find(mask) < valid["order"].find(scatter))

	var cyclic = PcgModel.new()
	var a: int = cyclic.add_node("Jitter")
	var b: int = cyclic.add_node("Jitter")
	cyclic.connect_nodes(a, b)
	cyclic.connect_nodes(b, a)
	var cycle_result: Dictionary = cyclic.validate()
	check("pcg: cycle detected and nodes named",
		not cycle_result["ok"]
		and cycle_result["cycle_nodes"].has(a)
		and cycle_result["cycle_nodes"].has(b))

	var typed = PcgModel.new()
	var points: int = typed.add_node("SplinePath")
	var mask2: int = typed.add_node("MaskThreshold")
	typed.connect_nodes(points, mask2)
	check("pcg: type mismatch reported (Points into Field)",
		not typed.validate()["ok"])
	var hungry = PcgModel.new()
	hungry.add_node("Jitter")
	check("pcg: missing required input reported",
		not hungry.validate()["ok"])

	check("pcg: remove node drops its edges",
		model.remove_node(mask)
		and model.node_by_id(scatter)["inputs"].is_empty()
		and model.node_count() == 2)
	var later: int = model.add_node("Merge")
	check("pcg: ids stable after removal (no renumber)", later == 3)

	var example = PcgModel.example()
	check("pcg: example chain validates", example.validate()["ok"])
	var roundtrip = PcgModel.new()
	var roundtrip2 = PcgModel.new()
	# JSON numbers parse as floats, so compare the second
	# round-trip for exact stability (export->import->export).
	check("pcg: JSON round-trip stable",
		roundtrip.from_json(example.to_json()) == ""
		and roundtrip.node_count() == example.node_count()
		and roundtrip.validate()["ok"]
		and roundtrip2.from_json(roundtrip.to_json()) == ""
		and roundtrip2.to_dict() == roundtrip.to_dict())
	var before: int = roundtrip.node_count()
	check("pcg: bad JSON rejected, graph untouched",
		roundtrip.from_json("{not json") != ""
		and roundtrip.node_count() == before)
	check("pcg: wrong version rejected",
		roundtrip.from_json('{"version": 99, "nodes": []}') != "")


func _test_sequencer_model() -> void:
	var model = SeqModel.new()
	check("seq: unknown track type rejected", model.add_track("nope") == -1)
	var smile: int = model.add_track("blendshape", "hero", "smile")
	model.add_key(smile, {"time": 2.0, "value": 1.0})
	model.add_key(smile, {"time": 1.0, "value": 0.0, "easing": "smooth_step"})
	check("seq: keys kept sorted on insert",
		float(model.tracks[smile]["keys"][0]["time"]) == 1.0)
	model.add_key(smile, {"time": 2.0, "value": 0.5})
	check("seq: re-keying a time replaces it",
		model.tracks[smile]["keys"].size() == 2
		and float(model.tracks[smile]["keys"][1]["value"]) == 0.5)
	check("seq: scrub midpoint uses segment easing",
		is_equal_approx(float(model.sample(1.5)["blendshapes"][0]["value"]), 0.25))
	check("seq: sampling holds first/last outside range",
		is_equal_approx(float(model.sample(0.0)["blendshapes"][0]["value"]), 0.0)
		and is_equal_approx(float(model.sample(9.0)["blendshapes"][0]["value"]), 0.5))

	var audio: int = model.add_track("audio")
	model.add_key(audio, {"time": 1.0, "clip_id": "a"})
	model.add_key(audio, {"time": 1.0, "clip_id": "b"})
	check("seq: audio cues may share a time (append, no replace)",
		model.tracks[audio]["keys"].size() == 2)
	check("seq: scrub preview names next cue",
		model.sample(0.5)["upcoming"][0]["name"] == "a")

	var example = SeqModel.example()
	var at_blend: Dictionary = example.sample(3.5)
	check("seq: camera cross-fade preview",
		at_blend["camera"]["camera_id"] == "cam_close"
		and at_blend["camera"]["previous_camera_id"] == "cam_wide"
		and is_equal_approx(float(at_blend["camera"]["blend"]), 0.5))
	check("seq: transform position lerps at scrub time",
		is_equal_approx(float(example.sample(2.0)["transforms"][0]["position"][0]), 2.0))
	check("seq: example validates clean", example.validate()["ok"])

	var looped = SeqModel.example()
	looped.mode = "loop"
	check("seq: loop mode normalises playhead",
		is_equal_approx(looped.normalize_time(7.5), 1.5))
	looped.mode = "pingpong"
	check("seq: pingpong mode mirrors playhead",
		is_equal_approx(looped.normalize_time(7.5), 4.5))

	var doubled = SeqModel.new()
	doubled.add_track("camera")
	doubled.add_track("camera")
	check("seq: second camera track warns (Rust holds one)",
		doubled.validate()["warnings"].size() == 1)
	var broken = SeqModel.new()
	var orphan: int = broken.add_track("blendshape", "", "")
	broken.add_key(orphan, {"time": 0.0, "value": 0.0, "easing": "wobbly"})
	check("seq: missing target/channel + bad easing reported",
		not broken.validate()["ok"]
		and broken.validate()["errors"].size() >= 3)

	var roundtrip = SeqModel.new()
	check("seq: JSON round-trip",
		roundtrip.from_json(example.to_json()) == ""
		and roundtrip.tracks.size() == example.tracks.size()
		and roundtrip.to_dict() == example.to_dict())
	var before: int = roundtrip.tracks.size()
	check("seq: bad JSON rejected, timeline untouched",
		roundtrip.from_json("[1,2") != "" and roundtrip.tracks.size() == before)
	check("seq: remove track/key",
		roundtrip.remove_key(0, 0) and roundtrip.remove_track(0)
		and not roundtrip.remove_track(99))
	check("seq: easing curves match Rust shapes",
		is_equal_approx(SeqModel.apply_easing("smooth_step", 0.5), 0.5)
		and is_equal_approx(SeqModel.apply_easing("ease_in_quad", 0.5), 0.25)
		and SeqModel.apply_easing("step", 0.9) == 0.0)


func _test_existing_logic() -> void:
	var defaults: Dictionary = Registry.defaults()
	var text: String = ModuleConfig.to_text(defaults, ["bogus = on"])
	check("modules: config text lists registry + preserved comment",
		text.contains("# [preserved] bogus = on")
		and text.split("\n").size() > Registry.MODULES.size())
	var missing: Dictionary = ModuleConfig.load_config(
		"res://definitely_missing_tork_modules.cfg")
	check("modules: missing config falls back to defaults",
		not missing["exists"] and missing["enabled"] == defaults)


func _test_dock_construction() -> void:
	for i in _docks.size():
		var expected_name: String = _dock_names[i]
		var dock: Control = _docks[i]
		check("dock constructs: %s" % expected_name,
			dock.name == expected_name and dock.get_child_count() > 3)
		if expected_name == "Tork PCG":
			check("dock: PCG dock holds a valid starter graph",
				dock.model.validate()["ok"])
		if expected_name == "Tork Sequencer":
			dock._playhead.value = 3.5
			check("dock: sequencer scrub preview updates",
				dock._preview.text.contains("cam_close"))
		root.remove_child(dock)
		dock.queue_free()
	check("plugin script loads",
		load("res://addons/tork_editor/tork_editor_plugin.gd") != null)
