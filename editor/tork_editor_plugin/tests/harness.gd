extends SceneTree
## Headless harness for the TorkEngine editor plugin.
##
## Run via tests/run_harness.sh, which assembles a throwaway
## Godot project (this script + project.godot + a copy of
## addons/tork_editor) and runs:
##   godot --headless --path <tmp> --script res://harness.gd
##
## It exercises the pure-logic models behind the PCG and
## Sequencer docks, constructs all four dock controls,
## simulates clicks/presses/drags on every dock's controls
## (button pressed signals, checkbox toggles, GraphEdit
## connection/delete requests, timeline mouse scrub/key drag,
## search fields, transport), and re-checks the module-config
## round-trip. Prints one line per
## check and "HARNESS: <passed>/<total> passed"; exit code is
## non-zero when anything fails. It does not open a real editor
## window, so dock layout/dragging still wants a human look.

const PcgModel := preload("res://addons/tork_editor/src/pcg_graph_model.gd")
const SeqModel := preload("res://addons/tork_editor/src/sequencer_model.gd")
const ModuleConfig := preload("res://addons/tork_editor/src/module_config.gd")
const Registry := preload("res://addons/tork_editor/src/module_registry.gd")
const PcgPreview := preload("res://addons/tork_editor/src/pcg_preview.gd")
const EcsSnapshot := preload("res://addons/tork_editor/src/ecs_snapshot_model.gd")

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
	_test_pcg_preview()
	_test_sequencer_model()
	_test_ecs_snapshot_model()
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


func _test_pcg_preview() -> void:
	var example = PcgModel.example()
	var result: Dictionary = PcgPreview.evaluate(example)
	check("pcg preview: example evaluates ok", result["ok"])
	check("pcg preview: final points plotted",
		result["point_count"] > 0
		and result["points"].size() == result["point_count"])
	check("pcg preview: per-node summaries for every node",
		result["summaries"].size() == example.node_count())
	var again: Dictionary = PcgPreview.evaluate(PcgModel.example())
	check("pcg preview: deterministic for same graph/seeds",
		again["point_count"] == result["point_count"]
		and again["points"] == result["points"])
	var cyclic = PcgModel.new()
	var a: int = cyclic.add_node("Jitter")
	var b: int = cyclic.add_node("Jitter")
	cyclic.connect_nodes(a, b)
	cyclic.connect_nodes(b, a)
	check("pcg preview: invalid graph reports errors, no points",
		not PcgPreview.evaluate(cyclic)["ok"]
		and PcgPreview.evaluate(cyclic)["points"].is_empty())
	var spline = PcgModel.new()
	spline.add_node("SplinePath")
	check("pcg preview: spline path produces points",
		PcgPreview.evaluate(spline)["point_count"] >= 2)
	# Canvas-model helpers: positions, duplicate, params, layout.
	var model = PcgModel.example()
	check("pcg: auto-layout puts sources left of sinks",
		model.node_position(0).x < model.node_position(4).x)
	check("pcg: set_node_position round-trips through JSON",
		model.set_node_position(0, 123.0, 45.0)
		and _pcg_reloaded(model).node_position(0) == Vector2(123, 45))
	var dup: int = model.duplicate_node(2)
	check("pcg: duplicate copies kind/params, not edges",
		dup > 4 and model.node_by_id(dup)["kind"] == "Scatter"
		and model.node_by_id(dup)["inputs"].is_empty())
	check("pcg: set_param edits known param, rejects unknown",
		model.set_param(2, "count", 50) == ""
		and int(model.node_by_id(2)["params"]["count"]) == 50
		and model.set_param(2, "nope", 1) != "")
	var no_pos = PcgModel.new()
	check("pcg: import without positions auto-layouts",
		no_pos.from_json('{"version": 1, "nodes": ['
			+ '{"id": 0, "kind": "NoiseField", "inputs": []},'
			+ '{"id": 1, "kind": "MaskThreshold", "inputs": [0]}]}') == ""
		and no_pos.node_position(1).x > no_pos.node_position(0).x)


func _pcg_reloaded(model: RefCounted) -> RefCounted:
	var fresh = PcgModel.new()
	fresh.from_json(model.to_json())
	return fresh


func _test_ecs_snapshot_model() -> void:
	var parsed: Dictionary = EcsSnapshot.parse(
		'{"version": 1, "captured_at": "2026-12-26T18:00:00+06:00",'
		+ ' "entity_count": 4,'
		+ ' "components": {"position": 4, "velocity": 2},'
		+ ' "entities": ['
		+ '  {"id": 1, "components": ["position", "velocity"]},'
		+ '  {"id": 2, "components": ["position"]},'
		+ '  {"id": 3, "components": ["position", "velocity"]}]}')
	check("ecs: snapshot parses", parsed["ok"])
	var snap: Dictionary = parsed["snapshot"]
	check("ecs: component counts sorted with coverage",
		snap["components"][0]["name"] == "position"
		and is_equal_approx(float(snap["components"][0]["coverage"]), 1.0)
		and is_equal_approx(float(snap["components"][1]["coverage"]), 0.5))
	check("ecs: archetypes grouped from sample",
		snap["archetypes"].size() == 2
		and snap["archetypes"][0]["count"] == 2)
	check("ecs: sample coverage + avg components",
		is_equal_approx(float(snap["sample_coverage"]), 0.75)
		and is_equal_approx(
			float(snap["avg_components_per_entity"]), 5.0 / 3.0))
	check("ecs: filter by component and by id",
		EcsSnapshot.filter_entities(snap["entities"], "velocity").size() == 2
		and EcsSnapshot.filter_entities(snap["entities"], "2").size() == 1
		and EcsSnapshot.filter_entities(snap["entities"], "").size() == 3)
	check("ecs: bad JSON and non-object rejected",
		not EcsSnapshot.parse("{nope")["ok"]
		and not EcsSnapshot.parse("[1,2]")["ok"])
	var derived: Dictionary = EcsSnapshot.parse(
		'{"version": 1, "entities": ['
		+ '{"id": 1, "components": ["a"]},'
		+ '{"id": 1, "components": ["a", "b"]}]}')["snapshot"]
	check("ecs: derived counts + duplicate-id warning",
		derived["components"][0]["name"] == "a"
		and derived["warnings"].size() == 2)
	var future: Dictionary = EcsSnapshot.parse(
		'{"version": 99, "entity_count": 1, "components": {"a": 2},'
		+ ' "entities": ['
		+ '{"id": 1, "components": []},'
		+ '{"id": 2, "components": []}]}')["snapshot"]
	check("ecs: future version + count<sample warn, sample wins",
		future["entity_count"] == 2 and future["warnings"].size() == 2)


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
	var moved = SeqModel.example()
	var new_index: int = moved.move_key(1, 1, 5.0)
	check("seq: move_key retimes and re-sorts",
		new_index == 1
		and is_equal_approx(
			float(moved.tracks[1]["keys"][1]["time"]), 5.0)
		and moved.move_key(1, 99, 1.0) == -1)
	var cues: Array = example.cues_between(0.0, 6.0)
	check("seq: cues_between fires audio before marker, in order",
		cues.size() == 2 and cues[0]["name"] == "sting"
		and cues[1]["name"] == "sparkle")
	check("seq: cues_between reverse/scrub fires nothing",
		example.cues_between(6.0, 0.0).is_empty()
		and example.cues_between(3.0, 3.0).is_empty())
	var loop_cues = SeqModel.example()
	loop_cues.mode = "loop"
	check("seq: cues_between wraps in loop mode",
		loop_cues.cues_between(0.0, 13.0).size() == 4)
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
	check("modules: registry mirrors Rust table (88 entries)",
		Registry.MODULES.size() == 88
		and Registry.count_by_tier(Registry.TIER_RUNTIME)
			+ Registry.count_by_tier(Registry.TIER_COMPILE_TIME) == 88)
	var daslang: Dictionary = Registry.find("daslang Scripting")
	check("modules: daslang compile-time, default ON",
		daslang["tier"] == Registry.TIER_COMPILE_TIME
		and bool(daslang["default_enabled"])
		and bool(defaults["daslang Scripting"]))
	check("modules: FleX and XeSS never default",
		not bool(Registry.find("NVIDIA FleX / PBF")["default_enabled"])
		and not bool(Registry.find("Intel XeSS")["default_enabled"])
		and Registry.default_badge("Intel XeSS").contains("never"))
	check("modules: GDScript + Jolt are built-ins, not ticks",
		Registry.BUILT_INS.size() == 2
		and Registry.find("GDScript").is_empty()
		and not defaults.has("GDScript"))
	check("modules: config text carries daslang on by default",
		text.contains("daslang Scripting = on"))


# --- Click/press simulation helpers ---

func _find_button(root_node: Node, text: String) -> Button:
	for child in root_node.get_children():
		if child is Button and not child is CheckBox \
				and child.text == text:
			return child
		var found := _find_button(child, text)
		if found != null:
			return found
	return null


func _find_checkbox(root_node: Node, text: String) -> CheckBox:
	for child in root_node.get_children():
		if child is CheckBox and child.text == text:
			return child
		var found := _find_checkbox(child, text)
		if found != null:
			return found
	return null


func _press(root_node: Node, text: String) -> bool:
	var button := _find_button(root_node, text)
	if button == null:
		return false
	button.pressed.emit()
	return true


func _mouse_button(pos: Vector2, pressed: bool,
		double_click: bool = false) -> InputEventMouseButton:
	var event := InputEventMouseButton.new()
	event.button_index = MOUSE_BUTTON_LEFT
	event.pressed = pressed
	event.double_click = double_click
	event.position = pos
	return event


func _mouse_motion(pos: Vector2) -> InputEventMouseMotion:
	var event := InputEventMouseMotion.new()
	event.position = pos
	return event


func _test_module_interactions(dock: Control) -> void:
	var meshopt := _find_checkbox(dock, "meshoptimizer")
	check("click: runtime checkbox found, on by default",
		meshopt != null and meshopt.button_pressed
		and not meshopt.disabled)
	meshopt.button_pressed = false
	var cfg_text := FileAccess.get_file_as_string(
		"res://tork_modules.cfg")
	check("click: runtime tick off saves config immediately",
		cfg_text.contains("meshoptimizer = off")
		and cfg_text.contains("daslang Scripting = on"))
	meshopt = _find_checkbox(dock, "meshoptimizer")
	meshopt.button_pressed = true
	check("click: runtime tick back on saves again",
		FileAccess.get_file_as_string("res://tork_modules.cfg")
			.contains("meshoptimizer = on"))
	var daslang := _find_checkbox(dock, "daslang Scripting")
	check("click: daslang checkbox locked on (compile-time)",
		daslang != null and daslang.disabled and daslang.button_pressed)
	var flex := _find_checkbox(dock, "NVIDIA FleX / PBF")
	check("click: FleX off and never default in panel",
		flex != null and not flex.button_pressed)
	dock._search.text = "daslang"
	dock._search.text_changed.emit("daslang")
	check("click: module filter narrows to daslang",
		_find_checkbox(dock, "daslang Scripting") != null
		and _find_checkbox(dock, "meshoptimizer") == null)
	dock._search.text = ""
	dock._search.text_changed.emit("")
	dock._only_enabled.button_pressed = true
	check("click: only-enabled filter hides FleX, keeps daslang",
		_find_checkbox(dock, "NVIDIA FleX / PBF") == null
		and _find_checkbox(dock, "daslang Scripting") != null)
	dock._only_enabled.button_pressed = false
	check("click: reload + reset buttons press cleanly",
		_press(dock, "Reload from disk")
		and _press(dock, "Reset runtime to defaults")
		and _find_checkbox(dock, "meshoptimizer").button_pressed)


func _test_ecs_interactions(dock: Control) -> void:
	var file := FileAccess.open("res://tork_ecs_snapshot.json",
		FileAccess.WRITE)
	file.store_string('{"version": 1, "entity_count": 3,'
		+ ' "components": {"position": 3, "velocity": 1},'
		+ ' "entities": ['
		+ '{"id": 1, "components": ["position", "velocity"]},'
		+ '{"id": 2, "components": ["position"]},'
		+ '{"id": 3, "components": ["position"]}]}')
	file.close()
	check("click: ECS refresh button loads snapshot",
		_press(dock, "Refresh snapshot")
		and dock._summary.text.contains("3 entities")
		and dock.snapshot["components"].size() == 2)
	dock._search.text = "velocity"
	dock._search.text_changed.emit("velocity")
	check("click: ECS entity filter narrows sample",
		dock._detail.text.contains("velocity")
		and dock._detail.text.contains("1 matching"))
	dock._search.text = "nope"
	dock._search.text_changed.emit("nope")
	check("click: ECS filter with no match says so",
		dock._detail.text.contains("No sampled entity matches"))


func _test_pcg_interactions(dock: Control) -> void:
	# Add a Merge node via the toolbar button.
	for i in dock._kind_picker.item_count:
		if dock._kind_picker.get_item_text(i) == "Merge":
			dock._kind_picker.selected = i
	var before: int = dock.model.node_count()
	check("click: PCG Add node button adds Merge",
		_press(dock, "Add node")
		and dock.model.node_count() == before + 1)
	var merge_id: int = dock._selected_id
	# Connect Jitter (#4) into Merge by emitting the GraphEdit
	# connection request a port drag would produce.
	dock._graph.connection_request.emit(
		"node_4", 0, "node_%d" % merge_id, 0)
	check("click: PCG port-drag connect wires the model",
		dock.model.node_by_id(merge_id)["inputs"] == [4])
	dock._graph.disconnection_request.emit(
		"node_4", 0, "node_%d" % merge_id, 0)
	check("click: PCG right-drag disconnect unwires",
		dock.model.node_by_id(merge_id)["inputs"].is_empty())
	dock._graph.connection_request.emit(
		"node_4", 0, "node_%d" % merge_id, 0)
	check("click: PCG Validate + Run preview buttons",
		_press(dock, "Validate graph")
		and dock._status.text.contains("Valid DAG")
		and _press(dock, "Run preview")
		and dock.preview_result["ok"]
		and dock.preview_result["point_count"] > 0)
	# Select Scatter on the canvas, edit its count spinbox.
	var scatter_node: GraphNode = dock._graph.get_node("node_2")
	dock._graph.node_selected.emit(scatter_node)
	var count_spin: SpinBox = null
	for row in dock._inspector.get_children():
		for child in row.get_children():
			if child is SpinBox and int(child.value) == 200:
				count_spin = child
	check("click: PCG node select shows param inspector",
		count_spin != null and dock._selected_id == 2)
	count_spin.value = 60.0
	check("click: PCG param spinbox edits the model",
		int(dock.model.node_by_id(2)["params"]["count"]) == 60)
	check("click: PCG Duplicate button copies selected node",
		_press(dock, "Duplicate")
		and dock.model.node_count() == before + 2)
	check("click: PCG Delete button removes the duplicate",
		_press(dock, "Delete")
		and dock.model.node_count() == before + 1)
	check("click: PCG Auto-layout button repositions nodes",
		_press(dock, "Auto-layout")
		and dock.model.node_position(0).x
			< dock.model.node_position(merge_id).x)
	# Delete-key path: GraphEdit delete_nodes_request.
	dock._graph.delete_nodes_request.emit(
		["node_%d" % merge_id])
	check("click: PCG Delete-key request removes node + edges",
		dock.model.node_by_id(merge_id).is_empty()
		and dock.model.node_count() == before)
	check("click: PCG Export then Import round-trips via buttons",
		_press(dock, "Export JSON")
		and FileAccess.file_exists("res://tork_pcg_graph.json")
		and _press(dock, "Import JSON")
		and dock.model.node_count() == before
		and dock.model.validate()["ok"])


func _test_sequencer_interactions(dock: Control) -> void:
	var canvas: Control = dock._canvas
	canvas.size = Vector2(900, 300)
	# Scrub: press on the ruler at t=2, drag to t=4, release.
	canvas._gui_input(_mouse_button(
		Vector2(canvas.time_to_x(2.0), 10), true))
	check("click: timeline ruler press scrubs playhead",
		is_equal_approx(dock.playhead_time(), 2.0))
	canvas._gui_input(_mouse_motion(
		Vector2(canvas.time_to_x(4.0), 10)))
	canvas._gui_input(_mouse_button(
		Vector2(canvas.time_to_x(4.0), 10), false))
	check("click: timeline drag scrubs, release stops",
		is_equal_approx(dock.playhead_time(), 4.0))
	# Double-click transform lane at t=5 adds a key there.
	var keys_before: int = dock.model.tracks[1]["keys"].size()
	canvas._gui_input(_mouse_button(Vector2(canvas.time_to_x(5.0),
		canvas.lane_top(1) + 13.0), true, true))
	check("click: timeline double-click adds key on lane",
		dock.model.tracks[1]["keys"].size() == keys_before + 1)
	# Click the transform key at t=4 to select, drag it to 4.5.
	var key_pos := Vector2(canvas.time_to_x(4.0),
		canvas.lane_top(1) + 13.0)
	canvas._gui_input(_mouse_button(key_pos, true))
	check("click: timeline key click selects it",
		dock.selected_track == 1 and dock.selected_key >= 0)
	canvas._gui_input(_mouse_motion(Vector2(canvas.time_to_x(4.5),
		canvas.lane_top(1) + 13.0)))
	canvas._gui_input(_mouse_button(Vector2(canvas.time_to_x(4.5),
		canvas.lane_top(1) + 13.0), false))
	var times: Array = []
	for key in dock.model.tracks[1]["keys"]:
		times.append(float(key["time"]))
	check("click: timeline key drag moves key to 4.5s",
		times.has(4.5) and not times.has(4.0))
	# Transport: Play from 0, step past both cues, Pause, Stop.
	dock.set_playhead(0.0)
	check("click: Play button starts transport",
		_press(dock, "Play") and dock._playing)
	dock._process(3.6)
	check("click: playback advances + lists crossed cues",
		absf(dock.playhead_time() - 3.6) < 0.001
		and dock._fired_label.text.contains("sting")
		and dock._fired_label.text.contains("sparkle"))
	check("click: Pause button halts transport",
		_press(dock, "Pause") and not dock._playing)
	check("click: Stop button rewinds + clears cues",
		_press(dock, "Stop")
		and is_equal_approx(dock.playhead_time(), 0.0)
		and dock._fired_label.text.is_empty())
	# Duration + mode controls.
	dock._duration_spin.value = 8.0
	check("click: duration spinbox edits timeline",
		is_equal_approx(dock.model.duration, 8.0))
	dock._mode_picker.selected = 1
	dock._mode_picker.item_selected.emit(1)
	check("click: mode picker switches to loop",
		dock.model.mode == "loop")
	# Add/remove track + add/delete key buttons.
	var tracks_before: int = dock.model.tracks.size()
	dock._type_picker.selected = 4  # event
	dock._target_edit.text = ""
	check("click: Add track button appends event track",
		_press(dock, "Add track")
		and dock.model.tracks.size() == tracks_before + 1)
	dock._key_time.value = 1.5
	dock._key_name.text = "boom"
	check("click: Add key button keys the selected track",
		_press(dock, "Add key to selected track")
		and dock.model.tracks[tracks_before]["keys"].size() == 1)
	dock.selected_key = 0
	check("click: Delete selected key button removes it",
		_press(dock, "Delete selected key")
		and dock.model.tracks[tracks_before]["keys"].is_empty())
	check("click: Remove selected track button removes it",
		_press(dock, "Remove selected track")
		and dock.model.tracks.size() == tracks_before)
	check("click: Sequencer Validate + Export/Import buttons",
		_press(dock, "Validate")
		and dock._status.text.contains("Valid timeline")
		and _press(dock, "Export JSON")
		and FileAccess.file_exists("res://tork_sequencer.json")
		and _press(dock, "Import JSON")
		and dock.model.tracks.size() == tracks_before)

func _test_dock_construction() -> void:
	for i in _docks.size():
		var expected_name: String = _dock_names[i]
		var dock: Control = _docks[i]
		check("dock constructs: %s" % expected_name,
			dock.name == expected_name and dock.get_child_count() > 3)
		if expected_name == "Tork Modules":
			check("dock: module panel shows daslang/GDScript/Jolt",
				dock._summary.text.contains("daslang default on")
				and dock._summary.text.contains("GDScript on")
				and dock._summary.text.contains("Jolt"))
		if expected_name == "Tork ECS":
			check("dock: ECS dock honest empty state (no snapshot)",
				dock._summary.text.contains("No ECS snapshot")
				or dock._summary.text.contains("entities"))
		if expected_name == "Tork PCG":
			check("dock: PCG dock holds a valid starter graph",
				dock.model.validate()["ok"])
			var graph_nodes := 0
			for child in dock._graph.get_children():
				if child is GraphNode:
					graph_nodes += 1
			check("dock: PCG canvas shows a GraphNode per node",
				graph_nodes == dock.model.node_count()
				and dock._graph.get_connection_list().size() == 5)
			var preview: Dictionary = dock.run_preview()
			check("dock: PCG run preview plots points",
				preview["ok"] and preview["point_count"] > 0
				and dock._plot.points.size() == preview["point_count"])
			var added: int = dock.add_node_of_kind("Merge")
			check("dock: PCG add node on canvas",
				added >= 0 and dock.model.node_count() == 6)
			dock._on_delete_selected()
			check("dock: PCG delete selected node",
				dock.model.node_count() == 5)
		if expected_name == "Tork Sequencer":
			dock.set_playhead(3.5)
			check("dock: sequencer scrub preview updates",
				dock._preview.text.contains("cam_close")
				and is_equal_approx(dock.playhead_time(), 3.5))
			dock._canvas.size = Vector2(900, 300)
			check("dock: timeline time<->x geometry round-trips",
				is_equal_approx(dock._canvas.x_to_time(
					dock._canvas.time_to_x(3.0)), 3.0))
			var hit: Vector2i = dock._canvas.key_at_position(Vector2(
				dock._canvas.time_to_x(3.0),
				dock._canvas.lane_top(0) + 13.0))
			check("dock: timeline hit-tests the camera key at 3s",
				hit == Vector2i(0, 1))
			dock._on_key_moved(0, 1, 2.5)
			check("dock: timeline key drag moves the key",
				is_equal_approx(float(
					dock.model.tracks[0]["keys"][1]["time"]), 2.5))
		match expected_name:
			"Tork Modules":
				_test_module_interactions(dock)
			"Tork ECS":
				_test_ecs_interactions(dock)
			"Tork PCG":
				_test_pcg_interactions(dock)
			"Tork Sequencer":
				_test_sequencer_interactions(dock)
		root.remove_child(dock)
		dock.queue_free()
	check("plugin script loads",
		load("res://addons/tork_editor/tork_editor_plugin.gd") != null)
