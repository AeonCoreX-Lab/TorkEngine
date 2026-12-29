@tool
extends VBoxContainer
## "Tork Render" dock: GI tier + measured cost, far-impostor
## LOD submission, Hillaire atmosphere, foliage,
## FSR/XeSS upscaling, SoundFont and accessibility settings,
## rendered from render_settings_model.gd's schema so desktop
## and the Android editor show the identical panel.
##
## - Quality preset buttons (Low/Medium/High/Ultra) retune
##   GI/SSGI/FSR/atmosphere/foliage together, mirroring the
##   tork_scalability ladder.
## - Every edit re-validates: XeSS without opt-in and the FSR
##   SDK path on mobile without acknowledgement are errors
##   (Save refuses), compile-time GI tiers and the LGPL
##   SoundFont path warn with what a build must do.
## - Derived numbers (render scale/size at 1080p and phone
##   resolution, LUT sizes, SSGI history) update live.
## - Save writes ProjectSettings (tork/render/...) plus
##   res://tork_render_settings.json; Load re-reads them.
##   Controls are touch-sized, wrap in flow rows and scroll,
##   so the dock fits phone width in the Android editor.

const SettingsModel := preload(
    "res://addons/tork_editor/src/render_settings_model.gd")
const TorkTheme := preload(
    "res://addons/tork_editor/src/tork_theme.gd")

const DEFAULT_PATH := "res://tork_render_settings.json"

var settings: Dictionary = {}
var _controls: Dictionary = {}
var _status: Label
var _derived_label: Label
var _building := false


func _ready() -> void:
    name = "Tork Render"
    add_theme_constant_override("separation", 6)
    add_child(TorkTheme.build_header("Tork Render Settings"))
    var intro := Label.new()
    intro.text = "GI + measured cost, far impostors, " \
        + "atmosphere, MLAB transparency, foliage, " \
        + "upscaling, SoundFont and accessibility. FSR is " \
        + "the default upscale path; XeSS and FluidSynth " \
        + "stay opt-in only."
    intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    intro.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    add_child(intro)

    var preset_row := HFlowContainer.new()
    var preset_label := Label.new()
    preset_label.text = "Quality preset:"
    preset_row.add_child(preset_label)
    for preset in ["low", "medium", "high", "ultra"]:
        var button := Button.new()
        button.text = preset.capitalize()
        button.custom_minimum_size.y = 36
        button.pressed.connect(
            _on_preset.bind(preset))
        preset_row.add_child(button)
    add_child(preset_row)

    var scroll := ScrollContainer.new()
    scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
    scroll.horizontal_scroll_mode = \
        ScrollContainer.SCROLL_MODE_DISABLED
    add_child(scroll)
    var body := VBoxContainer.new()
    body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
    body.add_theme_constant_override("separation", 4)
    scroll.add_child(body)
    for section in SettingsModel.SECTIONS:
        _build_section(body, section)

    _derived_label = Label.new()
    _derived_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    _derived_label.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    add_child(_derived_label)
    var file_row := HFlowContainer.new()
    for pair in [["Save settings", _on_save],
            ["Load settings", _on_load],
            ["Reset defaults", _on_reset]]:
        var button := Button.new()
        button.text = pair[0]
        button.custom_minimum_size.y = 36
        button.pressed.connect(pair[1])
        file_row.add_child(button)
    add_child(file_row)
    _status = Label.new()
    _status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    add_child(_status)

    settings = SettingsModel.defaults()
    settings["upscale.platform"] = _editor_platform()
    var loaded := _load_saved()
    _sync_controls()
    _refresh(loaded)


## The editor's own platform class, so the mobile FSR policy
## is judged against the device the panel is running on.
func _editor_platform() -> String:
    if OS.has_feature("android"):
        return "android"
    if OS.has_feature("ios"):
        return "other_mobile"
    return "desktop"


func _build_section(body: VBoxContainer, section: Array) -> void:
    var heading := Label.new()
    heading.text = String(section[1])
    heading.add_theme_font_size_override("font_size", 14)
    heading.add_theme_color_override("font_color",
        TorkTheme.ORANGE)
    body.add_child(heading)
    var help := Label.new()
    help.text = String(section[2])
    help.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    help.add_theme_font_size_override("font_size", 11)
    help.add_theme_color_override("font_color",
        TorkTheme.TEXT_MUTED)
    body.add_child(help)
    for entry in SettingsModel.SCHEMA:
        if entry[1] == section[0]:
            body.add_child(_build_field(entry))
    body.add_child(HSeparator.new())


func _build_field(entry: Array) -> Control:
    var key: String = entry[0]
    var row := HBoxContainer.new()
    row.add_theme_constant_override("separation", 6)
    var caption := Label.new()
    caption.text = String(entry[2])
    caption.size_flags_horizontal = Control.SIZE_EXPAND_FILL
    caption.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
    caption.tooltip_text = String(entry[9])
    row.add_child(caption)
    var control: Control
    match String(entry[3]):
        "bool":
            var check := CheckBox.new()
            check.custom_minimum_size = Vector2(48, 36)
            check.toggled.connect(
                func(on: bool) -> void: _on_edit(key, on))
            control = check
        "enum":
            var picker := OptionButton.new()
            picker.custom_minimum_size = Vector2(150, 36)
            for option in entry[8]:
                picker.add_item(String(option))
                picker.set_item_metadata(
                    picker.item_count - 1, option)
            picker.item_selected.connect(
                func(_i: int) -> void:
                    _on_edit(key,
                        picker.get_selected_metadata()))
            control = picker
        "string":
            var edit := LineEdit.new()
            edit.custom_minimum_size = Vector2(170, 36)
            edit.placeholder_text = \
                    "paste GI_COST_JSON document" \
                    if key == "gi.measured_table" \
                    else "res://audio/bank.sf2"
            edit.text_changed.connect(
                func(text: String) -> void: _on_edit(key, text))
            control = edit
        _:
            var spin := SpinBox.new()
            spin.min_value = float(entry[5])
            spin.max_value = float(entry[6])
            spin.step = float(entry[7])
            spin.custom_minimum_size = Vector2(110, 36)
            spin.value_changed.connect(
                func(value: float) -> void:
                    _on_edit(key, int(value)
                        if entry[3] == "int" else value))
            control = spin
    control.tooltip_text = String(entry[9])
    _controls[key] = control
    row.add_child(control)
    return row


func _on_edit(key: String, value: Variant) -> void:
    if _building:
        return
    settings[key] = value
    settings = SettingsModel.sanitise(settings)["settings"]
    _refresh("Edited " + key + " (unsaved).")


func _sync_controls() -> void:
    _building = true
    for entry in SettingsModel.SCHEMA:
        var key: String = entry[0]
        var control: Control = _controls[key]
        match String(entry[3]):
            "bool":
                (control as CheckBox).button_pressed = \
                    bool(settings[key])
            "enum":
                var picker := control as OptionButton
                for i in picker.item_count:
                    if String(picker.get_item_metadata(i)) \
                            == String(settings[key]):
                        picker.selected = i
            "string":
                (control as LineEdit).text = String(settings[key])
            _:
                (control as SpinBox).value = float(settings[key])
    _building = false


func _refresh(message: String) -> void:
    var result: Dictionary = SettingsModel.validate(settings)
    var derived: Dictionary = SettingsModel.derived(settings)
    _derived_label.text = "Effective upscale: %s, render " \
        % derived["effective_upscale_path"] \
        + "scale %.3f (%.0f%% of pixels), 1080p -> %s, " \
        % [derived["render_scale"],
            float(derived["pixel_fraction"]) * 100.0,
            str(derived["render_size_1080p"])] \
        + "phone 1080x2400 -> %s. Atmosphere LUTs %s, " \
        % [str(derived["render_size_phone"]),
            derived["atmosphere_luts"]] \
        + "composite %s. MLAB buffers ~%.0f MB at 1080p, " \
        % [derived["atmosphere_composite"],
            float(derived["mlab_buffer_mb_1080p"])] \
        + "fragment cap %d. " % int(derived["mlab_fragment_cap"]) \
        + "SSGI history ~%.1f frames, trace %s. " \
        % [derived["ssgi_history_frames"],
            str(derived["ssgi_trace_1080p"])] \
        + "Game speed x%.2f, DRS budget %.2f ms. " \
        % [derived["game_speed_scale"],
            derived["drs_budget_ms"]] \
        + "GI planning %.2f ms at 1080p (selected tier), " \
        % derived["gi_selected_planning_ms"] \
        + "measured modes %d (%s). " \
        % [derived["gi_measured_modes"],
            derived["gi_measured_provenance"]] \
        + "Far atlas %s (%.1f MB uncompressed), " \
        % [str(derived["far_atlas_size"]),
            derived["far_atlas_mb"]] \
        + "instance cap %.0f KB." \
        % derived["far_instance_cap_kb"]
    var notes: Array[String] = []
    for error in result["errors"]:
        notes.append("Error: " + String(error))
    for warning in result["warnings"]:
        notes.append("Note: " + String(warning))
    _status.text = message + ("" if notes.is_empty()
        else "\n" + "\n".join(notes))
    _status.add_theme_color_override("font_color",
        TorkTheme.ORANGE if not result["errors"].is_empty()
        else TorkTheme.TEXT_MUTED)


func _on_preset(preset: String) -> void:
    settings = SettingsModel.apply_quality_preset(
        settings, preset)
    _sync_controls()
    _refresh("%s preset applied (unsaved). Save to keep it." \
        % preset.capitalize())


func save_settings(path: String = DEFAULT_PATH) -> String:
    var result: Dictionary = SettingsModel.validate(settings)
    if not bool(result["ok"]):
        return "; ".join(result["errors"])
    SettingsModel.save_to_project_settings(settings)
    var file := FileAccess.open(path, FileAccess.WRITE)
    if file == null:
        return "cannot open %s for writing (error %d)" \
            % [path, FileAccess.get_open_error()]
    file.store_string(SettingsModel.to_json(settings))
    file.close()
    return ""


func _load_saved() -> String:
    if FileAccess.file_exists(DEFAULT_PATH):
        var parsed: Dictionary = SettingsModel.from_json(
            FileAccess.get_file_as_string(DEFAULT_PATH))
        if bool(parsed.get("ok", false)):
            settings = parsed["settings"]
            return "Loaded " + DEFAULT_PATH + "."
        return "Saved settings unreadable (" \
            + String(parsed.get("error", "")) \
            + "); showing defaults."
    var from_project: Dictionary = \
        SettingsModel.load_from_project_settings()
    if bool(from_project.get("found", false)):
        settings = from_project["settings"]
        return "Loaded project settings (tork/render/...)."
    return "Defaults shown; nothing saved yet."


func _on_save() -> void:
    var err := save_settings()
    _refresh("Saved to project settings + " + DEFAULT_PATH + "."
        if err == "" else "Save refused: " + err)


func _on_load() -> void:
    var message := _load_saved()
    _sync_controls()
    _refresh(message)


func _on_reset() -> void:
    settings = SettingsModel.defaults()
    settings["upscale.platform"] = _editor_platform()
    _sync_controls()
    _refresh("Defaults restored (unsaved).")
