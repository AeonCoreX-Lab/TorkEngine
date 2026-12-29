@tool
extends VBoxContainer
## "Tork Terrain" dock: sculpt/paint brush panel over the
## tork_terrain authoring model (see terrain_model.gd).
##
## - Modes raise/lower/smooth/flatten/paint with constant/
##   linear/smooth falloff, radius + strength sliders, paint
##   layer picker (up to 8 splat layers, weights sum to 1).
## - Press-drag on the top-down canvas dabs; one drag is one
##   undo step (stroke coalescing, like the Rust command
##   layer). Mouse and touch both work, controls wrap in flow
##   containers and the panel scrolls, so the same dock fits a
##   desktop slot and the Android editor at phone width.
## - New terrain (grid/cell/layers), undo/redo, grass scatter
##   preview (slope/paint filtered), export/import of the
##   res://tork_terrain.json interchange document.
##
## Honest limits: editor document only for now — no GPU
## upload, no Terrain3D file interop, no live 3D viewport
## brush yet. Those consume this same model/document.

const TerrainModel := preload(
    "res://addons/tork_editor/src/terrain_model.gd")
const TerrainCanvas := preload(
    "res://addons/tork_editor/src/terrain_canvas.gd")
const TorkTheme := preload(
    "res://addons/tork_editor/src/tork_theme.gd")

const DEFAULT_PATH := "res://tork_terrain.json"
const MODE_LABELS := {
    "raise": "Raise", "lower": "Lower", "smooth": "Smooth",
    "flatten": "Flatten", "paint": "Paint",
}

var model: RefCounted
var _canvas: Control
var _status: Label
var _stats_label: Label
var _mode_picker: OptionButton
var _falloff_picker: OptionButton
var _layer_picker: OptionButton
var _radius_spin: SpinBox
var _strength_spin: SpinBox
var _flatten_spin: SpinBox
var _size_spin: SpinBox
var _cell_spin: SpinBox
var _layers_spin: SpinBox
var _grass_density_spin: SpinBox
var _undo_button: Button
var _redo_button: Button
var _building := false


func _ready() -> void:
    name = "Tork Terrain"
    add_theme_constant_override("separation", 6)
    model = TerrainModel.example()
    add_child(TorkTheme.build_header("Tork Terrain"))
    var intro := Label.new()
    intro.text = "Sculpt/paint brush over the tork_terrain " \
        + "model. Drag on the map to dab; one drag is one undo " \
        + "step. Paint weights always sum to 1 and feed PCG " \
        + "masks. Export writes tork_terrain.json."
    intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    intro.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    add_child(intro)

    var scroll := ScrollContainer.new()
    scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
    scroll.horizontal_scroll_mode = \
        ScrollContainer.SCROLL_MODE_DISABLED
    add_child(scroll)
    var body := VBoxContainer.new()
    body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
    body.add_theme_constant_override("separation", 6)
    scroll.add_child(body)

    _canvas = TerrainCanvas.new()
    _canvas.model = model
    _canvas.stroke_began.connect(_on_stroke_began)
    _canvas.dab_requested.connect(_on_dab)
    _canvas.stroke_ended.connect(_on_stroke_ended)
    _canvas.hover_changed.connect(_on_hover)
    body.add_child(_canvas)

    var brush_row := HFlowContainer.new()
    brush_row.add_theme_constant_override("h_separation", 6)
    brush_row.add_theme_constant_override("v_separation", 4)
    _mode_picker = _picker(brush_row, "Mode",
        ["raise", "lower", "smooth", "flatten", "paint"])
    _falloff_picker = _picker(brush_row, "Falloff",
        ["constant", "linear", "smooth"], 2)
    _layer_picker = OptionButton.new()
    _layer_picker.custom_minimum_size.y = 36
    _layer_picker.tooltip_text = "Paint layer (paint mode)"
    brush_row.add_child(_labelled("Layer", _layer_picker))
    body.add_child(brush_row)

    _radius_spin = _spin(body, "Brush radius (m)", 8.0,
        0.5, 200.0, 0.5)
    _radius_spin.value_changed.connect(
        func(value: float) -> void:
            _canvas.brush_radius = value
            _canvas.refresh())
    _canvas.brush_radius = _radius_spin.value
    _strength_spin = _spin(body, "Strength", 1.0, 0.0, 20.0, 0.1)
    _flatten_spin = _spin(body, "Flatten target (m)", 0.0,
        -100.0, 100.0, 0.5)

    var edit_row := HFlowContainer.new()
    _undo_button = _button(edit_row, "Undo", _on_undo)
    _redo_button = _button(edit_row, "Redo", _on_redo)
    _button(edit_row, "Dab at centre", _on_centre_dab)
    _button(edit_row, "Grass preview", _on_grass_preview)
    body.add_child(edit_row)
    _grass_density_spin = _spin(body, "Grass density (/m2)",
        2.0, 0.0, 50.0, 0.5)

    body.add_child(HSeparator.new())
    var new_label := Label.new()
    new_label.text = "New terrain"
    new_label.add_theme_color_override("font_color",
        TorkTheme.ORANGE)
    body.add_child(new_label)
    _size_spin = _spin(body, "Grid samples (square)", 65,
        9, 257, 8)
    _cell_spin = _spin(body, "Cell size (m)", 1.0, 0.1, 16.0, 0.1)
    _layers_spin = _spin(body, "Paint layers", 4, 1, 8, 1)
    var file_row := HFlowContainer.new()
    _button(file_row, "New terrain", _on_new_terrain)
    _button(file_row, "Export JSON", _on_export)
    _button(file_row, "Import JSON", _on_import)
    body.add_child(file_row)

    _stats_label = Label.new()
    _stats_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    _stats_label.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    body.add_child(_stats_label)
    _status = Label.new()
    _status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    body.add_child(_status)
    _refresh_layers()
    _refresh("Starter hill loaded. Drag on the map to sculpt.")


func _labelled(text: String, control: Control) -> Control:
    var box := VBoxContainer.new()
    var label := Label.new()
    label.text = text
    label.add_theme_font_size_override("font_size", 11)
    label.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    box.add_child(label)
    box.add_child(control)
    return box


func _picker(parent: Control, label: String, values: Array,
        selected: int = 0) -> OptionButton:
    var picker := OptionButton.new()
    picker.custom_minimum_size.y = 36
    for value in values:
        picker.add_item(MODE_LABELS.get(value,
            String(value).capitalize()))
        picker.set_item_metadata(picker.item_count - 1, value)
    picker.selected = clampi(selected, 0, values.size() - 1)
    parent.add_child(_labelled(label, picker))
    return picker


func _spin(parent: Control, label: String, value: float,
        lo: float, hi: float, step: float) -> SpinBox:
    var row := HBoxContainer.new()
    var caption := Label.new()
    caption.text = label
    caption.size_flags_horizontal = Control.SIZE_EXPAND_FILL
    caption.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    row.add_child(caption)
    var spin := SpinBox.new()
    spin.min_value = lo
    spin.max_value = hi
    spin.step = step
    spin.value = value
    spin.custom_minimum_size = Vector2(96, 36)
    row.add_child(spin)
    parent.add_child(row)
    return spin


func _button(parent: Control, text: String,
        handler: Callable) -> Button:
    var button := Button.new()
    button.text = text
    button.custom_minimum_size.y = 36
    button.pressed.connect(handler)
    parent.add_child(button)
    return button


func current_mode() -> String:
    return String(_mode_picker.get_selected_metadata())


func current_falloff() -> String:
    return String(_falloff_picker.get_selected_metadata())


func current_layer() -> int:
    return clampi(_layer_picker.selected, 0, model.layers() - 1)


func _refresh_layers() -> void:
    _building = true
    var keep := _layer_picker.selected
    _layer_picker.clear()
    for i in model.layers():
        _layer_picker.add_item("%d: %s" % [i,
            model.layer_names[i]])
    _layer_picker.selected = clampi(keep, 0, model.layers() - 1)
    _building = false


func _refresh(message: String) -> void:
    _status.text = message
    var stats: Dictionary = model.stats()
    var coverage: Array = stats["layer_coverage"]
    var parts: Array[String] = []
    for i in model.layers():
        parts.append("%s %d%%" % [model.layer_names[i],
            int(round(float(coverage[i]) * 100.0))])
    _stats_label.text = "%dx%d grid, cell %.2f m. Height " \
        % [model.width, model.depth, model.cell_size] \
        + "%.2f..%.2f m (mean %.2f). Dominant paint: %s. " \
        % [stats["min_height"], stats["max_height"],
            stats["mean_height"], ", ".join(parts)] \
        + "Undo %d, redo %d." % [stats["undo_depth"],
            stats["redo_depth"]]
    _undo_button.disabled = not model.can_undo()
    _redo_button.disabled = not model.can_redo()
    _canvas.model = model
    _canvas.refresh()


func _on_stroke_began(_pos: Vector2) -> void:
    model.begin_stroke()


func _on_dab(world_pos: Vector2) -> void:
    var result: Dictionary = model.dab(world_pos,
        _radius_spin.value, _strength_spin.value,
        current_falloff(), current_mode(), current_layer(),
        _flatten_spin.value)
    if not bool(result["ok"]):
        _refresh("Brush error: " + String(result["error"]))
        return
    _canvas.refresh()


func _on_stroke_ended() -> void:
    var touched: int = model.end_stroke()
    _refresh("Stroke applied (%d samples). Undo is one step." \
        % touched if touched > 0 else "Stroke changed nothing.")


func _on_hover(world_pos: Vector2) -> void:
    if model == null:
        return
    _status.text = "Brush at (%.1f, %.1f), height %.2f m, " \
        % [world_pos.x, world_pos.y,
            model.sample_height(world_pos.x, world_pos.y)] \
        + "slope %.0f deg, mode %s." % [
            rad_to_deg(model.slope_at_world(
                world_pos.x, world_pos.y)), current_mode()]


func _on_centre_dab() -> void:
    var extent: Vector2 = model.world_extent()
    var centre: Vector2 = model.origin + extent * 0.5
    model.begin_stroke()
    _on_dab(centre)
    _on_stroke_ended()


func _on_undo() -> void:
    _refresh("Undid one stroke." if model.undo()
        else "Nothing to undo.")


func _on_redo() -> void:
    _refresh("Redid one stroke." if model.redo()
        else "Nothing to redo.")


func _on_grass_preview() -> void:
    var result: Dictionary = model.scatter_grass({
        "density": _grass_density_spin.value,
        "seed": 1,
        "paint_layer": 0,
        "min_paint_weight": 0.5,
        "max_slope": 0.6,
        "max_instances": 20000,
    })
    if not bool(result["ok"]):
        _refresh("Grass preview failed: "
            + String(result["error"]))
        return
    _canvas.grass_points = result["points"]
    _refresh("Grass preview: %d instances on layer 0 " \
        % int(result["count"]) \
        + "(slope/paint filtered, deterministic seed 1; " \
        + "preview count, not the cooked instance list).")


func _on_new_terrain() -> void:
    var size := int(_size_spin.value)
    var err: String = model.reset(size, size, _cell_spin.value,
        int(_layers_spin.value))
    if err != "":
        _refresh("New terrain failed: " + err)
        return
    _canvas.grass_points = []
    _refresh_layers()
    _refresh("New flat %dx%d terrain, %d paint layers." \
        % [size, size, model.layers()])


func export_json(path: String = DEFAULT_PATH) -> String:
    var file := FileAccess.open(path, FileAccess.WRITE)
    if file == null:
        return "cannot open %s for writing (error %d)" \
            % [path, FileAccess.get_open_error()]
    file.store_string(model.to_json())
    file.close()
    return ""


func import_json(path: String = DEFAULT_PATH) -> String:
    if not FileAccess.file_exists(path):
        return "no terrain document at " + path
    return model.from_json(FileAccess.get_file_as_string(path))


func _on_export() -> void:
    var err := export_json()
    _refresh("Exported " + DEFAULT_PATH + "." if err == ""
        else "Export failed: " + err)


func _on_import() -> void:
    var err := import_json()
    if err != "":
        _refresh("Import failed: " + err)
        return
    _canvas.grass_points = []
    _refresh_layers()
    _refresh("Imported " + DEFAULT_PATH + ".")
