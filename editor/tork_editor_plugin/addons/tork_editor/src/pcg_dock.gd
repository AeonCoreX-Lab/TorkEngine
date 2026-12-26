@tool
extends VBoxContainer
## "Tork PCG" dock: visual node canvas (GraphEdit) over a
## tork_pcg graph JSON document. All graph logic lives in
## pcg_graph_model.gd; the run preview evaluator is
## pcg_preview.gd and its top-down point plot is pcg_plot.gd.
## This file is only widgets and wiring.
##
## Canvas: drag from a node's output port (right) into another
## node's input port (left) to connect; right-drag a connection
## to disconnect; Delete removes selected nodes; drag nodes to
## arrange them (positions persist in the JSON as editor-only
## "position"). Port colours/types are Field (cyan) and Points
## (orange); the model still enforces arity/type/cycle rules and
## Validate names any problem, exactly like the Rust graph.
##
## Run preview evaluates the graph in the editor (GDScript
## mirror of the Rust node semantics, not bit-identical -- see
## pcg_preview.gd) and plots the final points. Honest limits:
## tork_pcg has no JSON loader yet, so export is the interchange
## document for that future loader; array/object params
## (control_points, area, ...) are edited in the JSON, scalar
## params in the inspector row under the canvas.

const PcgModel := preload("res://addons/tork_editor/src/pcg_graph_model.gd")
const PcgPreview := preload("res://addons/tork_editor/src/pcg_preview.gd")
const PcgPlot := preload("res://addons/tork_editor/src/pcg_plot.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/pcg_graph_path"
const DEFAULT_PATH := "res://tork_pcg_graph.json"
const TYPE_FIELD := 1
const TYPE_POINTS := 2
const COLOR_FIELD := Color("35c4dc")
const COLOR_POINTS := Color("ff7a1a")
## Visual input slots for Merge (model input count is unbounded;
## the canvas shows this many ports, connections compact to the
## top slots on rebuild).
const MERGE_SLOTS := 6

var model: RefCounted = PcgModel.example()
var preview_result: Dictionary = {}

var _graph: GraphEdit
var _kind_picker: OptionButton
var _path_edit: LineEdit
var _status: Label
var _preview_label: Label
var _plot: Control
var _inspector: VBoxContainer
var _selected_id := -1
var _building_inspector := false
var _reframe_pending := false
var _reframe_frames := 0


func _ready() -> void:
	name = "Tork PCG"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine PCG"))

	var intro := Label.new()
	intro.text = "Node canvas for a tork_pcg graph. Drag output " \
		+ "ports into input ports to connect, Delete removes " \
		+ "selected nodes, Run preview evaluates in-editor " \
		+ "(preview mirror, not the Rust evaluator)."
	intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	intro.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(intro)

	_graph = GraphEdit.new()
	_graph.custom_minimum_size = Vector2(0, 260)
	_graph.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_graph.minimap_enabled = true
	_graph.minimap_size = Vector2(120, 80)
	_graph.show_grid = true
	_graph.snapping_enabled = true
	_graph.snapping_distance = 10
	_graph.right_disconnects = true
	_graph.add_valid_connection_type(TYPE_FIELD, TYPE_FIELD)
	_graph.add_valid_connection_type(TYPE_POINTS, TYPE_POINTS)
	_graph.connection_request.connect(_on_connection_request)
	_graph.disconnection_request.connect(_on_disconnection_request)
	_graph.delete_nodes_request.connect(_on_delete_nodes_request)
	_graph.node_selected.connect(_on_node_selected)
	_graph.node_deselected.connect(_on_node_deselected)
	_graph.resized.connect(_on_graph_resized)
	add_child(_graph)

	var toolbar := HFlowContainer.new()
	_kind_picker = OptionButton.new()
	for kind in PcgModel.kind_names():
		_kind_picker.add_item(str(kind))
	toolbar.add_child(_kind_picker)
	toolbar.add_child(_button("Add node", _on_add_node))
	toolbar.add_child(_button("Duplicate", _on_duplicate_node))
	toolbar.add_child(_button("Delete", _on_delete_selected))
	toolbar.add_child(_button("Auto-layout", _on_auto_layout))
	add_child(toolbar)

	var run_row := HFlowContainer.new()
	run_row.add_child(_button("Validate graph", _on_validate))
	run_row.add_child(_button("Run preview", _on_run_preview))
	add_child(run_row)

	_inspector = VBoxContainer.new()
	add_child(_inspector)

	_plot = PcgPlot.new()
	_plot.custom_minimum_size = Vector2(0, 130)
	add_child(_plot)

	_preview_label = Label.new()
	_preview_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_preview_label)

	_path_edit = LineEdit.new()
	_path_edit.text = str(ProjectSettings.get_setting(
		SETTING_PATH, DEFAULT_PATH))
	_path_edit.placeholder_text = "res://tork_pcg_graph.json"
	add_child(_path_edit)

	var file_row := HFlowContainer.new()
	file_row.add_child(_button("Export JSON", _on_export))
	file_row.add_child(_button("Import JSON", _on_import))
	add_child(file_row)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)
	_rebuild_canvas()
	_set_status("Starter graph loaded (NoiseField -> MaskThreshold " \
		+ "-> Scatter -> Filter -> Jitter). Run preview to see points.")


func _notification(what: int) -> void:
	# GraphEdit does not arrange its GraphNodes when the dock
	# starts hidden and is shown later (dock tab switch); a
	# rebuild from the model on show fixes the blank canvas
	# (verified by screenshot under Xvfb).
	if what == NOTIFICATION_VISIBILITY_CHANGED and _graph != null:
		_rebuild_when_shown.call_deferred()


func _rebuild_when_shown() -> void:
	if _graph != null and is_visible_in_tree():
		_sync_positions_from_canvas()
		# A hidden GraphEdit drifts its scroll offset while
		# resized (nodes end up below the canvas, screenshot-
		# verified); showing the dock reframes to the origin
		# once the canvas size settles (see _on_graph_resized).
		_reframe_pending = true
		_reframe_frames = 3
		_graph.scroll_offset = Vector2.ZERO
		_rebuild_canvas()


func _on_graph_resized() -> void:
	if _reframe_pending:
		_reframe_frames = maxi(_reframe_frames, 2)


func _process(_delta: float) -> void:
	# The scroll drift lands a layout pass after the dock is
	# shown, so the reframe waits a few frames, then sticks.
	if _reframe_pending and _graph != null and is_visible_in_tree():
		_reframe_frames -= 1
		if _reframe_frames <= 0:
			_graph.scroll_offset = Vector2.ZERO
			_reframe_pending = false


func _button(text: String, handler: Callable) -> Button:
	var button := Button.new()
	button.text = text
	button.pressed.connect(handler)
	return button


func _set_status(text: String) -> void:
	_status.text = text


static func _node_name(id: int) -> String:
	return "node_%d" % id


static func _id_from_name(node_name: StringName) -> int:
	return int(str(node_name).trim_prefix("node_"))


func _input_slots(node: Dictionary) -> int:
	var max_inputs := int(PcgModel.NODE_KINDS[node["kind"]]["max_inputs"])
	if max_inputs < 0:
		return MERGE_SLOTS
	return maxi(max_inputs, 1)


func _port_type(type_name: String) -> int:
	return TYPE_FIELD if type_name == "Field" else TYPE_POINTS


func _port_color(type_name: String) -> Color:
	return COLOR_FIELD if type_name == "Field" else COLOR_POINTS


## Rebuild GraphNodes + connections from the model. The model is
## the source of truth; the canvas never holds extra state.
func _rebuild_canvas() -> void:
	_graph.clear_connections()
	for child in _graph.get_children():
		if child is GraphNode:
			_graph.remove_child(child)
			child.queue_free()
	for node in model.nodes:
		_graph.add_child(_make_graph_node(node))
	for node in model.nodes:
		var inputs: Array = node["inputs"]
		for slot in inputs.size():
			_graph.connect_node(_node_name(int(inputs[slot])), 0,
				_node_name(int(node["id"])), slot)
	_rebuild_inspector()


func _make_graph_node(node: Dictionary) -> GraphNode:
	var id := int(node["id"])
	var kind := str(node["kind"])
	var spec: Dictionary = PcgModel.NODE_KINDS[kind]
	var graph_node := GraphNode.new()
	graph_node.name = _node_name(id)
	graph_node.title = "#%d %s" % [id, kind]
	graph_node.position_offset = model.node_position(id)
	graph_node.custom_minimum_size = Vector2(190, 0)
	var slots := _input_slots(node)
	var input_types: Array = spec["input_types"]
	for slot in slots:
		var row := Label.new()
		var has_input := int(spec["max_inputs"]) != 0
		if has_input:
			var type_name := str(input_types[
				mini(slot, input_types.size() - 1)])
			row.text = "in %d: %s" % [slot, type_name]
		else:
			row.text = "source"
		if slot == 0:
			row.text += "    out: %s" % spec["output"]
		row.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		graph_node.add_child(row)
		var left_type := TYPE_FIELD
		var left_color := COLOR_FIELD
		if has_input:
			var type_name := str(input_types[
				mini(slot, input_types.size() - 1)])
			left_type = _port_type(type_name)
			left_color = _port_color(type_name)
		graph_node.set_slot(slot, has_input, left_type, left_color,
			slot == 0, _port_type(str(spec["output"])),
			_port_color(str(spec["output"])))
	graph_node.dragged.connect(
		func(_from: Vector2, to: Vector2) -> void:
			model.set_node_position(id, to.x, to.y))
	return graph_node


func _sync_positions_from_canvas() -> void:
	for child in _graph.get_children():
		if child is GraphNode:
			model.set_node_position(_id_from_name(child.name),
				child.position_offset.x, child.position_offset.y)


# --- Canvas signals ---

func _on_connection_request(from_node: StringName, _from_port: int,
		to_node: StringName, _to_port: int) -> void:
	var from_id := _id_from_name(from_node)
	var to_id := _id_from_name(to_node)
	var error: String = model.connect_nodes(from_id, to_id)
	_rebuild_canvas()
	_set_status("Connected #%d -> #%d." % [from_id, to_id]
		if error.is_empty() else error)


func _on_disconnection_request(from_node: StringName, _from_port: int,
		to_node: StringName, _to_port: int) -> void:
	var from_id := _id_from_name(from_node)
	var to_id := _id_from_name(to_node)
	var done: bool = model.disconnect_nodes(from_id, to_id)
	_rebuild_canvas()
	_set_status("Disconnected #%d -> #%d." % [from_id, to_id] if done
		else "#%d is not an input of #%d." % [from_id, to_id])


func _on_delete_nodes_request(node_names: Array) -> void:
	var removed := 0
	for node_name in node_names:
		if model.remove_node(_id_from_name(node_name)):
			removed += 1
	_selected_id = -1
	_rebuild_canvas()
	_set_status("Deleted %d node(s) and their edges." % removed)


func _on_node_selected(node: Node) -> void:
	_selected_id = _id_from_name(node.name)
	_rebuild_inspector()


func _on_node_deselected(node: Node) -> void:
	if _selected_id == _id_from_name(node.name):
		_selected_id = -1
		_rebuild_inspector()


# --- Toolbar ---

func _on_add_node() -> void:
	var kind := _kind_picker.get_item_text(_kind_picker.selected)
	add_node_of_kind(kind)


## Add a node near the visible canvas centre. Returns its id.
func add_node_of_kind(kind: String) -> int:
	var centre := _graph.scroll_offset + _graph.size * 0.5 \
		/ maxf(_graph.zoom, 0.01)
	var id: int = model.add_node(kind, {},
		[centre.x - 95.0, centre.y - 40.0])
	_selected_id = id
	_rebuild_canvas()
	_set_status("Added node #%d (%s) with default params." % [id, kind]
		if id >= 0 else "Unknown node kind '%s'." % kind)
	return id


func _on_duplicate_node() -> void:
	if _selected_id < 0:
		_set_status("Select a node on the canvas first.")
		return
	var id: int = model.duplicate_node(_selected_id)
	_selected_id = id
	_rebuild_canvas()
	_set_status("Duplicated as node #%d (edges not copied)." % id)


func _on_delete_selected() -> void:
	if _selected_id < 0:
		_set_status("Select a node on the canvas first.")
		return
	var id := _selected_id
	model.remove_node(id)
	_selected_id = -1
	_rebuild_canvas()
	_set_status("Removed node #%d and its edges." % id)


func _on_auto_layout() -> void:
	model.auto_layout()
	_rebuild_canvas()
	_set_status("Auto-layout by graph depth.")


func _on_validate() -> void:
	var result: Dictionary = model.validate()
	if result["ok"]:
		_set_status("Valid DAG. Evaluation order: %s" % str(result["order"]))
	else:
		_set_status("Invalid:\n" + "\n".join(result["errors"]))


## Evaluate the preview, plot final points, list per-node
## summaries. Returns the preview result dictionary.
func run_preview() -> Dictionary:
	preview_result = PcgPreview.evaluate(model)
	if not preview_result["ok"]:
		_plot.set_result([], Rect2(),
			"Preview failed: graph is invalid (see status).")
		_preview_label.text = ""
		_set_status("Invalid:\n" + "\n".join(preview_result["errors"]))
		return preview_result
	var lines: Array = []
	for id in preview_result["order"]:
		lines.append("#%d %s" % [int(id),
			preview_result["summaries"][int(id)]])
	_preview_label.text = "\n".join(lines)
	_plot.set_result(preview_result["points"], preview_result["bounds"],
		"Preview: %d final point(s), top-down XZ%s" % [
			preview_result["point_count"],
			" (preview caps hit)" if preview_result["capped"] else ""])
	_set_status("Preview ran (editor mirror; Rust tork_pcg is " \
		+ "the source of truth for exact output).")
	return preview_result


func _on_run_preview() -> void:
	run_preview()


# --- Selected-node scalar param inspector ---

func _rebuild_inspector() -> void:
	_building_inspector = true
	for child in _inspector.get_children():
		_inspector.remove_child(child)
		child.queue_free()
	var node: Dictionary = model.node_by_id(_selected_id) \
		if _selected_id >= 0 else {}
	if node.is_empty():
		var hint := Label.new()
		hint.text = "Select a node to edit its scalar params."
		hint.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		_inspector.add_child(hint)
		_building_inspector = false
		return
	var heading := Label.new()
	heading.text = "Node #%d %s params" % [_selected_id, node["kind"]]
	heading.add_theme_color_override("font_color", TorkTheme.ORANGE)
	_inspector.add_child(heading)
	var keys: Array = node["params"].keys()
	keys.sort()
	for key in keys:
		_inspector.add_child(_param_row(node, str(key)))
	_building_inspector = false


func _param_row(node: Dictionary, key: String) -> Control:
	var row := HBoxContainer.new()
	var label := Label.new()
	label.text = key
	label.custom_minimum_size = Vector2(130, 0)
	row.add_child(label)
	var value: Variant = node["params"][key]
	match typeof(value):
		TYPE_BOOL:
			var check := CheckBox.new()
			check.button_pressed = bool(value)
			check.toggled.connect(func(on: bool) -> void:
				if not _building_inspector:
					model.set_param(_selected_id, key, on))
			row.add_child(check)
		TYPE_INT, TYPE_FLOAT:
			var spin := SpinBox.new()
			spin.min_value = -100000.0
			spin.max_value = 100000.0
			spin.step = 1.0 if typeof(value) == TYPE_INT else 0.1
			spin.value = float(value)
			spin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			spin.value_changed.connect(func(v: float) -> void:
				if not _building_inspector:
					model.set_param(_selected_id, key,
						int(v) if typeof(value) == TYPE_INT else v))
			row.add_child(spin)
		_:
			var text := Label.new()
			text.text = "%s (edit in JSON)" % str(value)
			text.add_theme_color_override(
				"font_color", TorkTheme.TEXT_MUTED)
			row.add_child(text)
	return row


# --- Files ---

func _on_export() -> void:
	_sync_positions_from_canvas()
	var path := _path_edit.text.strip_edges()
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		_set_status("Cannot open %s for writing (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	file.store_string(model.to_json() + "\n")
	file.close()
	var result: Dictionary = model.validate()
	_set_status("Exported %d node(s) to %s%s" % [model.node_count(), path,
		"." if result["ok"] else " (warning: graph is currently invalid)."])


func _on_import() -> void:
	var path := _path_edit.text.strip_edges()
	if not FileAccess.file_exists(path):
		_set_status("No file at %s." % path)
		return
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		_set_status("Cannot open %s (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	var error: String = model.from_json(file.get_as_text())
	file.close()
	_selected_id = -1
	_rebuild_canvas()
	_set_status("Imported %d node(s) from %s." % [model.node_count(), path]
		if error.is_empty() else "Import failed: " + error)
