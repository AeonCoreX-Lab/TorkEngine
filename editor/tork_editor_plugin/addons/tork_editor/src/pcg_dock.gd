@tool
extends VBoxContainer
## "Tork PCG" dock: node-list editor over a tork_pcg graph JSON
## document (schema + rules in pcg_graph_model.gd, which holds
## all logic; this file is only widgets).
##
## Add/remove nodes, connect an output into another node's next
## input slot, validate (arity, input types, cycle detection
## naming the stuck nodes), and export/import JSON. Honest
## limits: this is a list editor, not a visual node canvas, and
## it does not evaluate the graph — evaluation is tork_pcg in
## Rust, which has no JSON loader yet, so the exported file is
## the interchange document for that future loader. Node params
## are edited in the JSON file for now (defaults mirror Rust).

const PcgModel := preload("res://addons/tork_editor/src/pcg_graph_model.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const SETTING_PATH := "tork/pcg_graph_path"
const DEFAULT_PATH := "res://tork_pcg_graph.json"

var model: RefCounted = PcgModel.example()

var _list: ItemList
var _kind_picker: OptionButton
var _from_picker: OptionButton
var _to_picker: OptionButton
var _path_edit: LineEdit
var _status: Label


func _ready() -> void:
	name = "Tork PCG"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine PCG"))

	var intro := Label.new()
	intro.text = "Node-list editor for a tork_pcg graph. Connect " \
		+ "outputs into inputs, validate (cycles are named), then " \
		+ "export JSON. Params use Rust-mirroring defaults; edit " \
		+ "them in the exported JSON for now."
	intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	intro.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(intro)

	_list = ItemList.new()
	_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_list.custom_minimum_size = Vector2(0, 140)
	add_child(_list)

	var add_row := HBoxContainer.new()
	_kind_picker = OptionButton.new()
	for kind in PcgModel.kind_names():
		_kind_picker.add_item(str(kind))
	add_row.add_child(_kind_picker)
	var add_button := Button.new()
	add_button.text = "Add node"
	add_button.pressed.connect(_on_add_node)
	add_row.add_child(add_button)
	var remove_button := Button.new()
	remove_button.text = "Remove selected"
	remove_button.pressed.connect(_on_remove_node)
	add_row.add_child(remove_button)
	add_child(add_row)

	var connect_row := HBoxContainer.new()
	_from_picker = OptionButton.new()
	_to_picker = OptionButton.new()
	var connect_button := Button.new()
	connect_button.text = "Connect →"
	connect_button.pressed.connect(_on_connect)
	var disconnect_button := Button.new()
	disconnect_button.text = "Disconnect"
	disconnect_button.pressed.connect(_on_disconnect)
	connect_row.add_child(_from_picker)
	connect_row.add_child(connect_button)
	connect_row.add_child(_to_picker)
	connect_row.add_child(disconnect_button)
	add_child(connect_row)

	var validate_button := Button.new()
	validate_button.text = "Validate graph"
	validate_button.pressed.connect(_on_validate)
	add_child(validate_button)

	_path_edit = LineEdit.new()
	_path_edit.text = str(ProjectSettings.get_setting(
		SETTING_PATH, DEFAULT_PATH))
	_path_edit.placeholder_text = "res://tork_pcg_graph.json"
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
	add_child(file_row)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)
	_refresh("Starter graph loaded (NoiseField → MaskThreshold → " \
		+ "Scatter → Filter → Jitter).")


func _selected_node_id() -> int:
	var selected := _list.get_selected_items()
	if selected.is_empty() or selected[0] >= model.nodes.size():
		return -1
	return int(model.nodes[selected[0]]["id"])


func _picker_node_id(picker: OptionButton) -> int:
	if picker.selected < 0 or picker.selected >= model.nodes.size():
		return -1
	return int(model.nodes[picker.selected]["id"])


func _refresh(status: String) -> void:
	_list.clear()
	_from_picker.clear()
	_to_picker.clear()
	for node in model.nodes:
		var inputs: Array = node["inputs"]
		var input_text := "no inputs" if inputs.is_empty() \
			else "inputs %s" % str(inputs)
		var label := "#%d %s → %s (%s)" % [int(node["id"]), node["kind"],
			PcgModel.NODE_KINDS[node["kind"]]["output"], input_text]
		_list.add_item(label)
		_from_picker.add_item("#%d %s" % [int(node["id"]), node["kind"]])
		_to_picker.add_item("#%d %s" % [int(node["id"]), node["kind"]])
	_status.text = status


func _on_add_node() -> void:
	var kind := _kind_picker.get_item_text(_kind_picker.selected)
	var id: int = model.add_node(kind)
	_refresh("Added node #%d (%s) with default params." % [id, kind]
		if id >= 0 else "Unknown node kind '%s'." % kind)


func _on_remove_node() -> void:
	var id := _selected_node_id()
	if id < 0:
		_refresh("Select a node in the list first.")
		return
	model.remove_node(id)
	_refresh("Removed node #%d and its edges." % id)


func _on_connect() -> void:
	var from_id := _picker_node_id(_from_picker)
	var to_id := _picker_node_id(_to_picker)
	if from_id < 0 or to_id < 0:
		_refresh("Add at least two nodes before connecting.")
		return
	var error: String = model.connect_nodes(from_id, to_id)
	_refresh("Connected #%d → #%d." % [from_id, to_id]
		if error.is_empty() else error)


func _on_disconnect() -> void:
	var from_id := _picker_node_id(_from_picker)
	var to_id := _picker_node_id(_to_picker)
	var done: bool = model.disconnect_nodes(from_id, to_id)
	_refresh("Disconnected #%d → #%d." % [from_id, to_id] if done
		else "#%d is not an input of #%d." % [from_id, to_id])


func _on_validate() -> void:
	var result: Dictionary = model.validate()
	if result["ok"]:
		_refresh("Valid DAG. Evaluation order: %s" % str(result["order"]))
	else:
		_refresh("Invalid:\n" + "\n".join(result["errors"]))


func _on_export() -> void:
	var path := _path_edit.text.strip_edges()
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		_refresh("Cannot open %s for writing (error %d)." % [
			path, FileAccess.get_open_error()])
		return
	file.store_string(model.to_json() + "\n")
	file.close()
	var result: Dictionary = model.validate()
	_refresh("Exported %d node(s) to %s%s" % [model.node_count(), path,
		"." if result["ok"] else " (warning: graph is currently invalid)."])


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
	_refresh("Imported %d node(s) from %s." % [model.node_count(), path]
		if error.is_empty() else "Import failed: " + error)
