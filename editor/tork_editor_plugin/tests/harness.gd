extends SceneTree
## Headless harness for the TorkEngine editor plugin.
##
## Run via tests/run_harness.sh, which assembles a throwaway
## Godot project (this script + project.godot + a copy of
## addons/tork_editor) and runs:
##   godot --headless --path <tmp> --script res://harness.gd
##
## It exercises the pure-logic models behind the PCG,
## Sequencer, Terrain and Render-settings docks, constructs
## all seven dock controls,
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
const TerrainModel := preload("res://addons/tork_editor/src/terrain_model.gd")
const TerrainMesh := preload("res://addons/tork_editor/src/terrain_mesh.gd")
const TerrainBrush3D := preload("res://addons/tork_editor/src/terrain_brush3d.gd")
const SettingsModel := preload("res://addons/tork_editor/src/render_settings_model.gd")
const HubModel := preload("res://addons/tork_editor/src/hub_model.gd")
const DockHost := preload("res://addons/tork_editor/src/dock_host.gd")
const DockLayout := preload("res://addons/tork_editor/src/dock_layout.gd")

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
	_test_terrain_model()
	_test_terrain_3d()
	_test_render_settings_model()
	_test_hub_model()
	_test_dock_host()
	# Dock _ready() runs once the root enters the tree, i.e. on
	# the first frame; construction checks happen in _process.
	var dock_scripts := {
		"Modules": "res://addons/tork_editor/src/module_panel.gd",
		"ECS": "res://addons/tork_editor/src/ecs_inspector.gd",
		"PCG": "res://addons/tork_editor/src/pcg_dock.gd",
		"Sequencer": "res://addons/tork_editor/src/sequencer_dock.gd",
		"Hub": "res://addons/tork_editor/src/hub_dock.gd",
		"Terrain": "res://addons/tork_editor/src/terrain_dock.gd",
		"Render": "res://addons/tork_editor/src/render_settings_dock.gd",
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


func _test_dock_host() -> void:
	# Regression for the RenderingDevice error spam: stacked
	# autowrap labels report ~1px minimum width, so a dock's
	# minimum height explodes (measured 14602px for Tork
	# Render in the editor) and squeezes the central viewport
	# render target past the GPU texture limit. The host must
	# keep its own minimum height bounded whatever it holds,
	# and mount() must bound the labels themselves.
	var host: Control = DockHost.new("Tork Test")
	root.add_child(host)
	check("host: placeholder shows loading progress",
		not host.is_mounted()
		and host._progress.text.contains("Loading Tork Test"))
	host.set_progress("Loading Tork PCG (3/7)...")
	check("host: progress text updates",
		host._progress.text.contains("(3/7)"))
	var dock := VBoxContainer.new()
	var label := Label.new()
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.text = "word ".repeat(400)
	dock.add_child(label)
	var row := HBoxContainer.new()
	var row_label := Label.new()
	row_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	row_label.text = "row label"
	row.add_child(row_label)
	dock.add_child(row)
	host.mount(dock)
	check("host: mount replaces placeholder",
		host.is_mounted() and host.get_child_count() == 1
		and host.get_child(0) == dock)
	check("host: stacked autowrap label min width bounded",
		label.custom_minimum_size.x >= DockHost.LABEL_MIN_WIDTH)
	check("host: HBox row label width left alone",
		row_label.custom_minimum_size.x < DockHost.LABEL_MIN_WIDTH)
	check("host: minimum height bounded despite tall content",
		host.get_combined_minimum_size().y < 200.0)
	check("host: dock minimum height no longer explodes",
		dock.get_combined_minimum_size().y < 2000.0)
	root.remove_child(host)
	host.queue_free()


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
	check("modules: registry mirrors Rust table (92 entries)",
		Registry.MODULES.size() == 92
		and Registry.count_by_tier(Registry.TIER_RUNTIME) == 72
		and Registry.count_by_tier(Registry.TIER_COMPILE_TIME) == 20)
	check("modules: registry status counts 88/3/1",
		Registry.count_by_status(Registry.STATUS_INTEGRATED) == 88
		and Registry.count_by_status(Registry.STATUS_GODOT_ADDON) == 3
		and Registry.count_by_status(Registry.STATUS_QUEUED) == 1
		and Registry.summary_text()
			== "92 modules: 88 integrated, 3 Godot addons, 1 queued")
	var soundfont: Dictionary = Registry.find("FluidSynth SoundFont")
	check("modules: FluidSynth compile-time, never default",
		soundfont["tier"] == Registry.TIER_COMPILE_TIME
		and not bool(soundfont["default_enabled"])
		and Registry.default_badge("FluidSynth SoundFont")
			.contains("never"))
	var sculpt: Dictionary = Registry.find("Terrain Sculpt / Paint")
	check("modules: Terrain Sculpt runtime, default on",
		sculpt["tier"] == Registry.TIER_RUNTIME
		and bool(sculpt["default_enabled"])
		and sculpt["status"] == Registry.STATUS_INTEGRATED)
	check("modules: XeSS queued, LimboAI addon status",
		Registry.find("Intel XeSS")["status"]
			== Registry.STATUS_QUEUED
		and Registry.find("LimboAI")["status"]
			== Registry.STATUS_GODOT_ADDON
		and Registry.default_badge("LimboAI").contains("addon"))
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
	check("click: module summary shows 92/88 registry truth",
		dock._summary.text.contains("92 modules: 88 integrated")
		and dock._summary.text.contains("72 runtime")
		and dock._summary.text.contains("20 compile-time"))
	dock._search.text = "FluidSynth"
	dock._search.text_changed.emit("FluidSynth")
	var fluid := _find_checkbox(dock, "FluidSynth SoundFont")
	check("click: FluidSynth row locked off in panel",
		fluid != null and fluid.disabled
		and not fluid.button_pressed)
	dock._search.text = "Terrain Sculpt"
	dock._search.text_changed.emit("Terrain Sculpt")
	var sculpt_box := _find_checkbox(dock, "Terrain Sculpt / Paint")
	check("click: Terrain Sculpt row live tick, on",
		sculpt_box != null and not sculpt_box.disabled
		and sculpt_box.button_pressed)
	dock._search.text = ""
	dock._search.text_changed.emit("")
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

func _test_terrain_model() -> void:
	var model = TerrainModel.new(33, 33, 1.0, 4)
	check("terrain: falloff shapes",
		TerrainModel.falloff_weight("constant", 0.9) == 1.0
		and is_equal_approx(
			TerrainModel.falloff_weight("linear", 0.25), 0.75)
		and is_equal_approx(
			TerrainModel.falloff_weight("smooth", 0.0), 1.0)
		and TerrainModel.falloff_weight("smooth", 1.0) == 0.0)
	var raised: Dictionary = model.dab(Vector2(16, 16), 8.0,
		2.0, "smooth", "raise")
	check("terrain: raise dab lifts centre, spares far corner",
		bool(raised["ok"]) and int(raised["changed"]) > 0
		and model.sample_height(16, 16) > 1.9
		and model.height_at(0, 0) == 0.0)
	check("terrain: one dab is one undo step, redo restores",
		model.undo_depth() == 1 and model.undo()
		and model.sample_height(16, 16) == 0.0
		and model.redo() and model.sample_height(16, 16) > 1.9)
	model.begin_stroke()
	model.dab(Vector2(16, 16), 6.0, 1.0, "smooth", "raise")
	model.dab(Vector2(18, 16), 6.0, 0.9, "smooth", "paint", 2)
	model.dab(Vector2(16, 16), 6.0, 1.0, "smooth", "lower")
	var touched: int = model.end_stroke()
	check("terrain: mixed stroke coalesces to one undo step",
		touched > 0 and model.undo_depth() == 2
		and model.undo() and model.undo_depth() == 1)
	model.redo()
	var weights: Array = model.weights_at(18, 16)
	var weight_sum := 0.0
	for value in weights:
		weight_sum += float(value)
	check("terrain: paint weights sum to 1, layer dominant",
		is_equal_approx(weight_sum, 1.0)
		and model.dominant_layer(18, 16) == 2)
	var flat = TerrainModel.new(17, 17, 1.0, 2)
	flat.dab(Vector2(8, 8), 20.0, 1.0, "constant", "flatten",
		0, 3.0)
	check("terrain: flatten reaches target at full strength",
		is_equal_approx(flat.height_at(8, 8), 3.0))
	flat.dab(Vector2(8, 8), 4.0, 1.0, "constant", "smooth")
	check("terrain: smooth keeps flat field flat",
		is_equal_approx(flat.height_at(8, 8), 3.0))
	check("terrain: invalid brush/mode/layer rejected",
		not bool(model.dab(Vector2(0, 0), -1.0, 1.0,
			"smooth", "raise")["ok"])
		and not bool(model.dab(Vector2(0, 0), 4.0, 1.0,
			"smooth", "explode")["ok"])
		and not bool(model.dab(Vector2(0, 0), 4.0, 1.0,
			"smooth", "paint", 99)["ok"]))
	var grass_a: Dictionary = model.scatter_grass(
		{"density": 2.0, "seed": 7, "paint_layer": 0})
	var grass_b: Dictionary = model.scatter_grass(
		{"density": 2.0, "seed": 7, "paint_layer": 0})
	check("terrain: grass scatter deterministic by seed",
		bool(grass_a["ok"])
		and grass_a["count"] == grass_b["count"]
		and grass_a["points"] == grass_b["points"])
	var rock_only: Dictionary = model.scatter_grass(
		{"density": 2.0, "seed": 7, "paint_layer": 2,
			"min_paint_weight": 0.9})
	check("terrain: grass paint filter narrows instances",
		int(rock_only["count"]) < int(grass_a["count"]))
	var roundtrip = TerrainModel.new(9, 9, 2.0, 2)
	check("terrain: JSON round-trip preserves grid/paint",
		roundtrip.from_json(model.to_json()) == ""
		and roundtrip.width == 33 and roundtrip.layers() == 4
		and is_equal_approx(roundtrip.sample_height(16, 16),
			model.sample_height(16, 16))
		and roundtrip.dominant_layer(18, 16) == 2)
	var height_before: float = roundtrip.sample_height(16, 16)
	check("terrain: bad JSON rejected, terrain untouched",
		roundtrip.from_json("{not json") != ""
		and roundtrip.from_json(
			'{"version": 99, "width": 3}') != ""
		and roundtrip.width == 33
		and is_equal_approx(roundtrip.sample_height(16, 16),
			height_before))
	var truncated := '{"version": 1, "width": 5, "depth": 5,' \
		+ ' "cell_size": 1.0, "layer_names": ["grass"],' \
		+ ' "heights": [[0,0]], "paint": []}'
	check("terrain: truncated heights rejected, untouched",
		roundtrip.from_json(truncated) != ""
		and roundtrip.width == 33)
	check("terrain: example hill sculpted and painted",
		TerrainModel.example().stats()["max_height"] > 1.0)


func _test_terrain_3d() -> void:
	# Analytic ray-heightfield pick (no physics, no editor).
	var flat = TerrainModel.new(65, 65, 1.0, 4)
	var hit: Variant = TerrainBrush3D.ray_heightfield_intersect(
			flat, Vector3(32, 40, 72),
			(Vector3(32, 0, 32) - Vector3(32, 40, 72)).normalized())
	check("terrain3d: ray pick hits flat terrain centre",
		hit != null and Vector3(hit).distance_to(
			Vector3(32, 0, 32)) < 0.5)
	check("terrain3d: upward ray misses",
		TerrainBrush3D.ray_heightfield_intersect(
			flat, Vector3(32, 40, 32), Vector3.UP) == null)
	var hill = TerrainModel.example()
	var hill_hit: Variant = TerrainBrush3D \
			.ray_heightfield_intersect(hill, Vector3(32, 60, 32),
			Vector3.DOWN)
	check("terrain3d: vertical ray lands on hill height",
		hill_hit != null and absf(Vector3(hill_hit).y
			- hill.sample_height(32, 32)) < 0.01)

	# Chunked ArrayMesh node: dirty-only rebuilds, LOD, grass,
	# collision.
	var node = TerrainMesh.new()
	root.add_child(node)
	node.set_model(TerrainModel.example())
	check("terrain3d: 65x65 builds 2x2 chunks, all flushed",
		node.chunk_count() == 4 and node.dirty_count() == 0
		and int(node.stats["chunk_rebuilds"]) == 4)
	var arrays: Array = node.build_chunk_arrays(Vector2i(0, 0), 0)
	var verts: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
	var idx: PackedInt32Array = arrays[Mesh.ARRAY_INDEX]
	check("terrain3d: chunk arrays carry surface + apron",
		verts.size() == 33 * 33 + 128
		and idx.size() == (32 * 32 * 6 + 128 * 6))
	node.mark_dirty_rect(Vector2(8, 8), 4.0)
	check("terrain3d: small dab dirties one chunk only",
		node.dirty_count() == 1 and node.flush_dirty() == 1
		and node.dirty_count() == 0)
	node.mark_dirty_rect(Vector2(32, 32), 4.0)
	check("terrain3d: border dab dirties neighbour chunks",
		node.dirty_count() == 4)
	check("terrain3d: budgeted flush defers the rest",
		node.flush_dirty(2) == 2 and node.dirty_count() == 2
		and node.flush_dirty() == 2)
	var lod_changed: int = node.update_lod_for_position(
		Vector3(600, 0, 600))
	check("terrain3d: far camera coarsens chunk LOD",
		lod_changed == 4 and node.chunk_lod(Vector2i(0, 0)) > 0)
	node.update_lod_for_position(Vector3(32, 20, 32))
	check("terrain3d: near camera restores LOD 0",
		node.chunk_lod(Vector2i(0, 0)) == 0)
	var grass: Dictionary = node.model.scatter_grass(
		{"density": 1.0, "seed": 7, "max_instances": 500})
	node.set_grass(grass["points"])
	check("terrain3d: grass becomes one MultiMesh",
		node.grass_instance_count() == int(grass["count"])
		and node.get_node_or_null("TorkTerrainGrass") != null)
	var body := node.get_node_or_null("TorkTerrainCollision")
	check("terrain3d: HeightMap collision follows model",
		body != null and body.get_child(0).shape is HeightMapShape3D
		and body.get_child(0).shape.map_width == 65)
	node.queue_free()


func _test_render_settings_model() -> void:
	var defaults: Dictionary = SettingsModel.defaults()
	check("settings: defaults cover whole schema",
		defaults.size() == SettingsModel.SCHEMA.size()
		and defaults["gi.tier"] == "screen_space"
		and defaults["upscale.quality_mode"] == "quality"
		and not bool(defaults["soundfont.enabled"])
		and not bool(defaults["upscale.xess_opt_in"]))
	var clean: Dictionary = SettingsModel.sanitise({
		"gi.hysteresis": 5.0, "gi.tier": "bogus",
		"unknown.key": 1, "gi.ssgi_rays": 999})
	check("settings: sanitise clamps, drops unknown, fixes enum",
		is_equal_approx(float(clean["settings"]["gi.hysteresis"]),
			0.98)
		and clean["settings"]["gi.tier"] == "screen_space"
		and int(clean["settings"]["gi.ssgi_rays"]) == 64
		and clean["dropped"].has("unknown.key"))
	var xess := defaults.duplicate()
	xess["upscale.path"] = "xess_opt_in"
	check("settings: XeSS without opt-in is an error",
		not bool(SettingsModel.validate(xess)["ok"]))
	xess["upscale.xess_opt_in"] = true
	var xess_ok: Dictionary = SettingsModel.validate(xess)
	check("settings: XeSS with opt-in warns queued, passes",
		bool(xess_ok["ok"])
		and xess_ok["warnings"].size() >= 1)
	var mobile := defaults.duplicate()
	mobile["upscale.platform"] = "android"
	mobile["upscale.path"] = "fsr_sdk_temporal"
	check("settings: FSR SDK on mobile needs opt-in tick",
		not bool(SettingsModel.validate(mobile)["ok"]))
	mobile["upscale.sdk_mobile_opt_in"] = true
	check("settings: FSR SDK on mobile with opt-in passes",
		bool(SettingsModel.validate(mobile)["ok"]))
	var auto_mobile := defaults.duplicate()
	auto_mobile["upscale.platform"] = "android"
	check("settings: auto path is shader pass on mobile, SDK desktop",
		SettingsModel.derived(auto_mobile)[
			"effective_upscale_path"] == "shader_upscale_pass"
		and SettingsModel.derived(defaults)[
			"effective_upscale_path"] == "fsr_sdk_temporal")
	var balanced := defaults.duplicate()
	balanced["upscale.quality_mode"] = "balanced"
	var derived: Dictionary = SettingsModel.derived(balanced)
	check("settings: FSR balanced scale/size math",
		is_equal_approx(float(derived["render_scale"]), 1.0 / 1.7)
		and derived["render_size_1080p"] == Vector2i(1129, 635)
		and derived["render_size_phone"] == Vector2i(635, 1412))
	var sound := defaults.duplicate()
	sound["soundfont.enabled"] = true
	sound["soundfont.path"] = "res://bank.txt"
	check("settings: SoundFont bad extension error, LGPL warning",
		not bool(SettingsModel.validate(sound)["ok"]))
	sound["soundfont.path"] = "res://bank.sf2"
	var sound_ok: Dictionary = SettingsModel.validate(sound)
	check("settings: SoundFont .sf2 passes with LGPL warning",
		bool(sound_ok["ok"])
		and String(sound_ok["warnings"][0]).contains("LGPL"))
	var low: Dictionary = SettingsModel.apply_quality_preset(
		defaults, "low")
	var ultra: Dictionary = SettingsModel.apply_quality_preset(
		defaults, "ultra")
	check("settings: quality presets retune tier/FSR/atmosphere",
		low["gi.tier"] == "screen_space"
		and low["upscale.quality_mode"] == "performance"
		and ultra["gi.tier"] == "brixel_ssgi"
		and ultra["upscale.quality_mode"] == "native_aa"
		and ultra["atmosphere.quality"] == "full"
		and float(SettingsModel.derived(ultra)["render_scale"])
			> float(SettingsModel.derived(low)["render_scale"]))
	check("settings: MLAB off by default, composite on",
		not bool(defaults["mlab.enabled"])
		and bool(defaults["atmosphere.composite"])
		and int(defaults["atmosphere.apply_steps"]) == 16
		and float(SettingsModel.derived(defaults)[
				"mlab_buffer_mb_1080p"]) > 70.0)
	var mlab_bad := defaults.duplicate()
	mlab_bad["mlab.near"] = 50.0
	mlab_bad["mlab.far"] = 10.0
	check("settings: MLAB far<=near refused",
		not bool(SettingsModel.validate(mlab_bad)["ok"]))
	var mlab_mobile := defaults.duplicate()
	mlab_mobile["mlab.enabled"] = true
	mlab_mobile["upscale.platform"] = "android"
	var mlab_mobile_result: Dictionary = \
			SettingsModel.validate(mlab_mobile)
	check("settings: MLAB on mobile warns with cost",
		bool(mlab_mobile_result["ok"])
		and str(mlab_mobile_result["warnings"]).contains("36"))
	check("settings: presets retune apply steps + MLAB cap",
		int(low["atmosphere.apply_steps"]) == 8
		and not bool(low["mlab.enabled"])
		and int(low["mlab.max_fragments"]) == 65536
		and int(ultra["atmosphere.apply_steps"]) == 16
		and int(ultra["mlab.max_fragments"]) == 1048576)
	var parsed: Dictionary = SettingsModel.from_json(
		SettingsModel.to_json(ultra))
	check("settings: JSON round-trip",
		bool(parsed["ok"])
		and parsed["settings"]["gi.tier"] == "brixel_ssgi"
		and not bool(SettingsModel.from_json("{bad")["ok"])
		and not bool(SettingsModel.from_json(
			'{"version": 9, "settings": {}}')["ok"]))
	SettingsModel.save_to_project_settings(ultra)
	var loaded: Dictionary = \
		SettingsModel.load_from_project_settings()
	check("settings: ProjectSettings save/load round-trip",
		bool(loaded["found"])
		and loaded["settings"]["gi.tier"] == "brixel_ssgi"
		and SettingsModel.project_setting_name("gi.tier")
			== "tork/render/gi_tier"
		and SettingsModel.project_setting_name(
			"accessibility.locale")
			== "tork/accessibility/accessibility_locale")
	for entry in SettingsModel.SCHEMA:
		ProjectSettings.set_setting(
			SettingsModel.project_setting_name(entry[0]), null)
	# GI measured cost + far-impostor submission settings.
	check("settings: GI cost/far defaults mirror Rust contracts",
		defaults["gi.cost_source"] == "planning_estimate"
		and is_equal_approx(float(defaults["gi.budget_ms"]), 2.0)
		and int(defaults["gi.measured_min_samples"]) == 15
		and defaults["far_lod.kind"] == "vegetation"
		and is_equal_approx(
			float(defaults["far_lod.max_error_px"]), 2.5)
		and int(defaults["far_lod.max_instances"]) == 65536)
	var planning: Dictionary = SettingsModel.gi_planning_ms()
	check("settings: GI planning mirror monotone in tier",
		float(planning["screen_space"])
			< float(planning["ssgi"])
			and float(planning["brixel"])
			< float(planning["brixel_ssgi"])
		and is_equal_approx(
			float(planning["screen_space"]), 0.35))
	var measured := defaults.duplicate()
	measured["gi.cost_source"] = "calibrated"
	var no_table: Dictionary = SettingsModel.validate(measured)
	check("settings: calibrated without table warns fallback",
		bool(no_table["ok"])
		and no_table["warnings"].size() >= 1)
	measured["gi.measured_table"] = "GI_COST_JSON " + JSON.stringify({
		"kind": "tork_gi_cost", "version": 1,
		"provenance": "lavapipe_ci",
		"adapter": "llvmpipe (LLVM 20)",
		"width": 640, "height": 360,
		"modes": {"ssgi": {"samples": 21,
			"median_ms": 12.5, "p95_ms": 15.0},
			"brixel": {"samples": 4, "median_ms": 3.0,
				"p95_ms": 4.0}}})
	var lavapipe: Dictionary = SettingsModel.validate(measured)
	check("settings: lavapipe table warns, thin mode named",
		bool(lavapipe["ok"])
		and lavapipe["warnings"].size() >= 2)
	var measured_derived: Dictionary = \
			SettingsModel.derived(measured)
	check("settings: measured derived modes/provenance/atlas",
		int(measured_derived["gi_measured_modes"]) == 2
		and measured_derived["gi_measured_provenance"]
			== "lavapipe_ci"
		and measured_derived["far_atlas_size"]
			== Vector2i(1024, 1024)
		and float(measured_derived["far_atlas_mb"]) > 9.0)
	measured["gi.measured_table"] = "{bad json"
	check("settings: malformed measured table is an error",
		not bool(SettingsModel.validate(measured)["ok"]))
	var big_atlas := defaults.duplicate()
	big_atlas["far_lod.atlas_cols"] = 32
	big_atlas["far_lod.tile_size"] = 512
	check("settings: oversize impostor atlas is an error",
		not bool(SettingsModel.validate(big_atlas)["ok"]))
	check("settings: presets retune far impostors + GI budget",
		int(low["far_lod.max_instances"]) == 16384
		and int(ultra["far_lod.max_instances"]) == 131072
		and float(ultra["far_lod.max_error_px"])
			< float(low["far_lod.max_error_px"])
		and float(ultra["gi.budget_ms"])
			> float(low["gi.budget_ms"]))
	var indirect := defaults.duplicate()
	indirect["instancing.indirect_draw"] = true
	check("settings: indirect draw without cull is an error",
		not bool(SettingsModel.validate(indirect)["ok"]))
	indirect["instancing.enabled"] = true
	check("settings: indirect draw with cull passes, defaults sane",
		bool(SettingsModel.validate(indirect)["ok"])
		and defaults["instancing.vram_buffering"] == "triple"
		and int(defaults["instancing.vram_upload_budget_kb"]) == -1
		and not bool(defaults["instancing.enabled"]))
	check("settings: every section has fields, keys unique",
		_settings_schema_sane())


func _settings_schema_sane() -> bool:
	var seen := {}
	var per_section := {}
	for entry in SettingsModel.SCHEMA:
		if seen.has(entry[0]):
			return false
		seen[entry[0]] = true
		per_section[entry[1]] = int(per_section.get(entry[1], 0)) + 1
		if entry[3] == "enum" \
				and not (entry[8] as Array).has(entry[4]):
			return false
	for section in SettingsModel.SECTIONS:
		if int(per_section.get(section[0], 0)) < 3:
			return false
	return true


func _test_hub_model() -> void:
	var lock := "version = 1\nengine = \"0.1.1\"\n" \
		+ "platform = \"linux_x64\"\n[[module]]\n" \
		+ "name = \"fsr\"\nversion = \"3.1\"\n" \
		+ "distribution = \"prebuilt\"\nartifact = \"fsr.zip\"\n" \
		+ "sha256 = \"" + "a".repeat(64) + "\"\n[[module]]\n" \
		+ "name = \"daslang\"\nversion = \"1\"\n" \
		+ "distribution = \"builtin\"\n"
	var parsed: Dictionary = HubModel.parse_lockfile(lock)
	check("hub: lockfile parses with pins",
		bool(parsed["ok"]) and parsed["modules"].size() == 2)
	var actions: Array = HubModel.plan_actions(
		parsed["modules"], {"a".repeat(64): true})
	check("hub: plan cached vs no-download",
		actions[0]["action"] == "cached"
		and actions[1]["action"] == "no-download"
		and HubModel.summary(actions).contains("offline"))
	check("hub: prebuilt without sha256 pin rejected",
		not bool(HubModel.parse_lockfile(
			"[[module]]\nname = \"x\"\n")["ok"]))
	var index: Dictionary = HubModel.parse_store_index(
		'{"schema": 1, "packages": [{"package": '
		+ '{"name": "p", "title": "Pack", "kind": "module",'
		+ ' "licence": "MIT"}, "versions": [{"version": "1.0",'
		+ ' "distribution": "prebuilt"}], "policy": '
		+ '{"never_default": true}}]}')
	check("hub: store index parses, never_default kept",
		bool(index["ok"]) and index["packages"].size() == 1
		and bool(index["packages"][0]["never_default"]))
	# Live index is schema 2 (publishers + mandatory signatures);
	# the parser must accept it and surface the signed badge.
	var index2: Dictionary = HubModel.parse_store_index(
		'{"schema": 2, "publishers": [{"id": "aeoncorex"}],'
		+ ' "packages": [{"package": {"name": "tork_vehicle",'
		+ ' "title": "Tork Vehicle", "kind": "module",'
		+ ' "licence": "MIT", "publisher": "aeoncorex"},'
		+ ' "versions": [{"version": "0.1.0",'
		+ ' "distribution": "source",'
		+ ' "signature": "ed25519:abc"}],'
		+ ' "policy": {"never_default": false}}]}')
	check("hub: schema 2 index parses, signed + publisher kept",
		bool(index2["ok"]) and index2["packages"].size() == 1
		and bool(index2["packages"][0]["signed"])
		and index2["packages"][0]["publisher"] == "aeoncorex")
	check("hub: unknown store schema still rejected",
		not bool(HubModel.parse_store_index(
			'{"schema": 99, "packages": []}')["ok"]))
	# Asset Store sources: Godot official stays first (selected
	# default), Tork Store beside it, custom sources preserved.
	var merged: Dictionary = HubModel.merge_asset_store_sources({
		"My Mirror": "https://example.invalid/api",
		"Tork Store": "https://stale.invalid/"})
	check("store sources: Godot first, Tork second, custom kept",
		merged.keys() == ["godotengine.org (Official)",
			"Tork Store", "My Mirror"]
		and merged["godotengine.org (Official)"]
			== "https://store.godotengine.org/api/v1"
		and merged["Tork Store"]
			== "https://aeoncorex-lab.github.io/tork-store/api/v1"
		and merged["My Mirror"] == "https://example.invalid/api")
	var merged_empty: Dictionary = \
		HubModel.merge_asset_store_sources({})
	check("store sources: empty settings gain both shipped sources",
		merged_empty.size() == 2
		and merged_empty.keys()[0] == "godotengine.org (Official)")
	# Dock discoverability: one upper-left tab strip, everyday
	# docks first, short tab names for phone width.
	check("docks: tab order Modules/Terrain/Render/Hub first",
		DockLayout.tab_names() == ["Modules", "Terrain", "Render",
			"Hub", "PCG", "ECS", "Sequencer"]
		and DockLayout.SLOT_LEFT_UL == 0)
	var first_tabs_fit := true
	for tab_name in DockLayout.tab_names().slice(0, 4):
		if String(tab_name).length() > 7:
			first_tabs_fit = false
	check("docks: first four tab names fit phone width",
		first_tabs_fit)


func _test_hub_interactions(dock: Control) -> void:
	check("click: Hub Refresh press keeps honest state",
		_press(dock, "Refresh")
		and dock._status.text.contains("tork.lock"))
	var file := FileAccess.open("res://tork.lock",
		FileAccess.WRITE)
	file.store_string("version = 1\nengine = \"0.1.1\"\n"
		+ "platform = \"linux_x64\"\n[[module]]\n"
		+ "name = \"fsr\"\nversion = \"3.1\"\n"
		+ "distribution = \"prebuilt\"\n"
		+ "artifact = \"fsr.zip\"\nsha256 = \""
		+ "b".repeat(64) + "\"\n")
	file.close()
	check("click: Hub Refresh lists download plan from lockfile",
		_press(dock, "Refresh")
		and dock._list.item_count == 1
		and dock._status.text.contains("to download"))


func _test_terrain_interactions(dock: Control) -> void:
	var canvas: Control = dock._canvas
	canvas.size = Vector2(520, 520)
	var centre_height: float = dock.model.sample_height(32, 32)
	var centre_pos: Vector2 = canvas.world_to_canvas(
		Vector2(32, 32))
	check("click: terrain canvas world<->canvas round-trips",
		canvas.canvas_to_world(centre_pos)
			.distance_to(Vector2(32, 32)) < 0.5)
	canvas._gui_input(_mouse_button(centre_pos, true))
	canvas._gui_input(_mouse_motion(
		centre_pos + Vector2(30, 0)))
	canvas._gui_input(_mouse_button(
		centre_pos + Vector2(30, 0), false))
	check("click: terrain drag stroke raises + one undo step",
		dock.model.sample_height(32, 32) > centre_height
		and dock.model.undo_depth() == 1
		and dock._status.text.contains("Stroke applied"))
	check("click: terrain Undo/Redo buttons",
		_press(dock, "Undo") and dock.model.can_redo()
		and _press(dock, "Redo") and dock.model.can_undo())
	# Paint mode via picker, then centre dab.
	for i in dock._mode_picker.item_count:
		if String(dock._mode_picker
				.get_item_metadata(i)) == "paint":
			dock._mode_picker.selected = i
	dock._layer_picker.selected = 2
	check("click: terrain paint mode + layer picker + centre dab",
		dock.current_mode() == "paint"
		and dock.current_layer() == 2
		and _press(dock, "Dab at centre")
		and dock.model.dominant_layer(32, 32) == 2)
	# Touch stroke (Android editor path).
	var touch := InputEventScreenTouch.new()
	touch.pressed = true
	touch.position = centre_pos
	canvas._gui_input(touch)
	var drag := InputEventScreenDrag.new()
	drag.position = centre_pos + Vector2(0, 24)
	canvas._gui_input(drag)
	touch.pressed = false
	touch.position = drag.position
	canvas._gui_input(touch)
	check("click: terrain touch stroke dabs and ends",
		dock._status.text.contains("Stroke"))
	dock._radius_spin.value = 12.0
	check("click: terrain radius spin drives brush ring",
		is_equal_approx(dock._radius_spin.value, 12.0)
		and is_equal_approx(canvas.brush_radius, 12.0))
	check("click: terrain Grass preview button",
		_press(dock, "Grass preview")
		and dock._status.text.contains("Grass preview:")
		and canvas.grass_points.size() > 0)
	check("click: terrain Export then Import buttons",
		_press(dock, "Export JSON")
		and FileAccess.file_exists("res://tork_terrain.json")
		and _press(dock, "Import JSON")
		and dock.model.width == 65)
	# 3D viewport brush through the dock (synthetic camera).
	var scene_root := Node3D.new()
	root.add_child(scene_root)
	var terrain_node: Node3D = dock.create_terrain_node(scene_root)
	check("click: terrain Create 3D node builds chunks",
		terrain_node.chunk_count() == 4
		and terrain_node.dirty_count() == 0)
	dock._brush3d_toggle.button_pressed = true
	check("click: terrain 3D brush toggle enables controller",
		dock.brush3d.enabled)
	root.size = Vector2i(800, 600)
	var camera := Camera3D.new()
	root.add_child(camera)
	camera.transform = Transform3D(
		Basis.looking_at((Vector3(32, 0, 32)
			- Vector3(32, 40, 72)).normalized()),
		Vector3(32, 40, 72))
	camera.current = true
	var height_before: float = dock.model.sample_height(32, 32)
	var undo_before: int = dock.model.undo_depth()
	var centre_screen := Vector2(400, 300)
	check("click: terrain 3D press consumed + preview ring",
		dock.handle_3d_input(camera,
			_mouse_button(centre_screen, true))
		and dock.brush3d.preview_visible())
	dock.handle_3d_input(camera,
		_mouse_motion(centre_screen + Vector2(40, 0)))
	check("click: terrain 3D drag stroke = one undo step",
		dock.handle_3d_input(camera, _mouse_button(
			centre_screen + Vector2(40, 0), false))
		and dock.model.undo_depth() == undo_before + 1)
	var right := InputEventMouseButton.new()
	right.button_index = MOUSE_BUTTON_RIGHT
	right.pressed = true
	right.position = centre_screen
	check("click: terrain 3D right button passes to camera nav",
		not dock.handle_3d_input(camera, right))
	check("click: terrain 3D undo restores + re-dirties chunks",
		_press(dock, "Undo")
		and absf(dock.model.sample_height(32, 32)
			- height_before) < 0.001
		and terrain_node.dirty_count() == 0)
	# Touch stroke in the viewport (Android editor path).
	var touch3d := InputEventScreenTouch.new()
	touch3d.pressed = true
	touch3d.position = centre_screen
	var touch_ok: bool = dock.handle_3d_input(camera, touch3d)
	touch3d.pressed = false
	check("click: terrain 3D touch stroke dabs and ends",
		touch_ok and dock.handle_3d_input(camera, touch3d)
		and dock._status.text.contains("Stroke"))
	dock._brush3d_toggle.button_pressed = false
	camera.queue_free()
	scene_root.queue_free()
	dock.terrain_node = null
	dock._size_spin.value = 33
	dock._layers_spin.value = 3
	check("click: terrain New terrain button resets grid",
		_press(dock, "New terrain")
		and dock.model.width == 33 and dock.model.layers() == 3
		and dock._layer_picker.item_count == 3
		and not dock.model.can_undo())


func _test_render_interactions(dock: Control) -> void:
	check("click: render Ultra preset button retunes settings",
		_press(dock, "Ultra")
		and dock.settings["gi.tier"] == "brixel_ssgi"
		and dock.settings["upscale.quality_mode"] == "native_aa"
		and dock._status.text.contains("Brixelizer"))
	check("click: render Low preset button",
		_press(dock, "Low")
		and dock.settings["gi.tier"] == "screen_space"
		and dock.settings["upscale.quality_mode"]
			== "performance")
	var path_picker: OptionButton = dock._controls[
		"upscale.path"]
	for i in path_picker.item_count:
		if String(path_picker.get_item_metadata(i)) \
				== "xess_opt_in":
			path_picker.selected = i
			path_picker.item_selected.emit(i)
	check("click: render XeSS pick without opt-in errors",
		dock.settings["upscale.path"] == "xess_opt_in"
		and dock._status.text.contains("Error: XeSS"))
	check("click: render Save refused while invalid",
		_press(dock, "Save settings")
		and dock._status.text.contains("Save refused"))
	var xess_check: CheckBox = dock._controls[
		"upscale.xess_opt_in"]
	xess_check.button_pressed = true
	check("click: render XeSS opt-in tick clears error",
		bool(dock.settings["upscale.xess_opt_in"])
		and not dock._status.text.contains("Error: XeSS"))
	var rays_spin: SpinBox = dock._controls["gi.ssgi_rays"]
	rays_spin.value = 12
	check("click: render spinbox edits settings",
		int(dock.settings["gi.ssgi_rays"]) == 12)
	var sf_check: CheckBox = dock._controls["soundfont.enabled"]
	sf_check.button_pressed = true
	var sf_path: LineEdit = dock._controls["soundfont.path"]
	sf_path.text = "res://audio/bank.sf2"
	sf_path.text_changed.emit(sf_path.text)
	check("click: render SoundFont on warns LGPL, path kept",
		bool(dock.settings["soundfont.enabled"])
		and dock.settings["soundfont.path"]
			== "res://audio/bank.sf2"
		and dock._status.text.contains("LGPL"))
	check("click: render Save writes settings JSON",
		_press(dock, "Save settings")
		and FileAccess.file_exists(
			"res://tork_render_settings.json")
		and dock._status.text.contains("Saved"))
	check("click: render Reset then Load restores saved",
		_press(dock, "Reset defaults")
		and dock.settings["gi.tier"] == "screen_space"
		and _press(dock, "Load settings")
		and dock.settings["upscale.path"] == "xess_opt_in")
	# Phone-width layout: no control may demand more than a
	# narrow dock width (Android editor at phone size).
	dock.size = Vector2(360, 800)
	check("layout: render dock fits 360px phone width",
		_max_min_width(dock) <= 380.0)


func _max_min_width(node: Node) -> float:
	var widest := 0.0
	if node is Control and node != null:
		var control := node as Control
		if control.visible:
			widest = maxf(widest,
				control.get_combined_minimum_size().x)
	for child in node.get_children():
		widest = maxf(widest, _max_min_width(child))
	return widest


func _test_dock_construction() -> void:
	for i in _docks.size():
		var expected_name: String = _dock_names[i]
		var dock: Control = _docks[i]
		check("dock constructs: %s" % expected_name,
			dock.name == expected_name
			and dock.get_child_count() >= 3)
		if expected_name == "Modules":
			check("dock: module panel shows daslang/GDScript/Jolt",
				dock._summary.text.contains("daslang default on")
				and dock._summary.text.contains("GDScript on")
				and dock._summary.text.contains("Jolt"))
		if expected_name == "ECS":
			check("dock: ECS dock honest empty state (no snapshot)",
				dock._summary.text.contains("No ECS snapshot")
				or dock._summary.text.contains("entities"))
		if expected_name == "PCG":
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
		if expected_name == "Sequencer":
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
		if expected_name == "Terrain":
			check("dock: terrain starter hill + paint coverage",
				dock.model.stats()["max_height"] > 1.0
				and dock._stats_label.text.contains("65x65")
				and dock._layer_picker.item_count == 4)
		if expected_name == "Render":
			check("dock: render settings schema controls built",
				dock._controls.size() == SettingsModel.SCHEMA.size()
				and dock.settings["gi.tier"] == "screen_space"
				and dock._derived_label.text.contains("render"))
		if expected_name == "Hub":
			check("dock: hub shows registry + lockfile state",
				dock._status.text.contains("tork.lock"))
		match expected_name:
			"Modules":
				_test_module_interactions(dock)
			"ECS":
				_test_ecs_interactions(dock)
			"PCG":
				_test_pcg_interactions(dock)
			"Sequencer":
				_test_sequencer_interactions(dock)
			"Hub":
				_test_hub_interactions(dock)
			"Terrain":
				_test_terrain_interactions(dock)
			"Render":
				_test_render_interactions(dock)
		root.remove_child(dock)
		dock.queue_free()
	var plugin_script: Script = load(
		"res://addons/tork_editor/tork_editor_plugin.gd")
	check("plugin script loads and compiles",
		plugin_script != null
		and plugin_script.can_instantiate())
