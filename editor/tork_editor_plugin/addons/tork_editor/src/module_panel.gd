@tool
extends VBoxContainer
## "Tork Modules" dock: two-tier module toggles backed by
## res://tork_modules.cfg (see module_config.gd / module_registry.gd
## and docs/module-toggles.md).
##
## - Runtime modules: live checkboxes. Toggling saves the config
##   immediately; no rebuild. The game/export reads the same file.
## - Compile-time modules: shown locked (disabled checkbox) with
##   their build feature flag and a "needs rebuild" note. Their
##   on/off value in the config records the build selection; this
##   panel deliberately does not change it, mirroring
##   ModuleSet::set_runtime returning NeedsRebuild in Rust.
##   daslang Scripting is the one compile-time default-on
##   (2026-12-26) and is badged as such; GDScript (built into
##   the Godot foundation, always on alongside daslang) and
##   Jolt (default physics) are shown read-only above the
##   registry -- they are not ticks and never enter the config.
##   NVIDIA FleX / PBF and Intel XeSS are badged
##   "never a default".

const Registry := preload("res://addons/tork_editor/src/module_registry.gd")
const ModuleConfig := preload("res://addons/tork_editor/src/module_config.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

var _enabled: Dictionary = {}
var _preserved: Array = []
var _building := false
var _status: Label
var _summary: Label
var _search: LineEdit
var _only_enabled: CheckBox
var _list: VBoxContainer


func _ready() -> void:
	name = "Tork Modules"
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("TorkEngine Modules"))

	var intro := Label.new()
	intro.text = "Runtime ticks save to tork_modules.cfg, no rebuild. " \
		+ "Compile-time backends are locked here: change the build " \
		+ "feature flag and rebuild. daslang defaults on; " \
		+ "GDScript stays on alongside it. Export ships enabled " \
		+ "modules only."
	intro.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	intro.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(intro)

	_search = LineEdit.new()
	_search.placeholder_text = "Filter modules..."
	_search.clear_button_enabled = true
	_search.text_changed.connect(func(_t: String) -> void: _rebuild_list())
	add_child(_search)

	_only_enabled = CheckBox.new()
	_only_enabled.text = "Only enabled"
	_only_enabled.toggled.connect(func(_on: bool) -> void: _rebuild_list())
	add_child(_only_enabled)

	_summary = Label.new()
	_summary.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_summary.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
	add_child(_summary)

	var buttons := HFlowContainer.new()
	var reload_button := Button.new()
	reload_button.text = "Reload from disk"
	reload_button.pressed.connect(reload)
	buttons.add_child(reload_button)
	var defaults_button := Button.new()
	defaults_button.text = "Reset runtime to defaults"
	defaults_button.pressed.connect(_reset_runtime_defaults)
	buttons.add_child(defaults_button)
	add_child(buttons)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)

	var scroll := ScrollContainer.new()
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	add_child(scroll)
	_list = VBoxContainer.new()
	_list.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_list.add_theme_constant_override("separation", 2)
	scroll.add_child(_list)

	reload()


func reload() -> void:
	var cfg := ModuleConfig.load_config()
	_enabled = cfg["enabled"]
	_preserved = cfg["preserved"]
	if str(cfg["error"]) != "":
		_set_status("Error: " + str(cfg["error"]), true)
	elif not bool(cfg["exists"]):
		_set_status("No tork_modules.cfg yet; showing registry defaults. "
			+ "Toggling a runtime module creates the file.", false)
	else:
		var notes: Array[String] = []
		if not (cfg["unknown"] as Array).is_empty():
			notes.append("unknown modules in file (kept as comments on save): "
				+ ", ".join(cfg["unknown"]))
		if not (cfg["bad_lines"] as Array).is_empty():
			notes.append("%d malformed line(s) (kept as comments on save)"
				% (cfg["bad_lines"] as Array).size())
		_set_status("Loaded res://tork_modules.cfg."
			+ ("" if notes.is_empty() else " Warning: " + "; ".join(notes)),
			not notes.is_empty())
	_rebuild_list()


func _set_status(text: String, is_warning: bool) -> void:
	_status.text = text
	_status.add_theme_color_override("font_color",
		TorkTheme.ORANGE if is_warning else TorkTheme.TEXT_MUTED)


func _matches(module_name: String) -> bool:
	var query := _search.text.strip_edges().to_lower()
	if not query.is_empty() and not module_name.to_lower().contains(query):
		return false
	if _only_enabled != null and _only_enabled.button_pressed \
			and not bool(_enabled.get(module_name, false)):
		return false
	return true


func _refresh_summary() -> void:
	var runtime_on := 0
	var compile_on := 0
	for entry in Registry.MODULES:
		if bool(_enabled.get(entry[0], entry[2])):
			if entry[1] == Registry.TIER_RUNTIME:
				runtime_on += 1
			else:
				compile_on += 1
	_summary.text = "%d modules: %d runtime (%d on), " % [
		Registry.MODULES.size(),
		Registry.count_by_tier(Registry.TIER_RUNTIME), runtime_on] \
		+ "%d compile-time (%d on, daslang default on). " % [
			Registry.count_by_tier(Registry.TIER_COMPILE_TIME),
			compile_on] \
		+ "GDScript on (built-in), physics: Jolt (default)."


func _rebuild_list() -> void:
	_building = true
	for child in _list.get_children():
		_list.remove_child(child)
		child.queue_free()
	_add_built_ins()
	_add_section("Runtime — editor tick, no rebuild", Registry.TIER_RUNTIME)
	_add_section("Compile-time — locked, needs rebuild", Registry.TIER_COMPILE_TIME)
	_building = false
	_refresh_summary()


## Read-only scripting/physics defaults (not registry ticks).
func _add_built_ins() -> void:
	var heading := Label.new()
	heading.text = "Built-in — always on, not a tick"
	heading.add_theme_font_size_override("font_size", 13)
	heading.add_theme_color_override("font_color", TorkTheme.ORANGE)
	_list.add_child(heading)
	for entry in Registry.BUILT_INS:
		var row := VBoxContainer.new()
		var check := CheckBox.new()
		check.text = String(entry[0])
		check.button_pressed = true
		check.disabled = true
		check.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		check.tooltip_text = String(entry[1])
		row.add_child(check)
		var note := Label.new()
		note.text = String(entry[1])
		note.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		note.add_theme_font_size_override("font_size", 12)
		note.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		row.add_child(note)
		_list.add_child(row)
	_list.add_child(HSeparator.new())


func _add_section(title: String, tier: String) -> void:
	var heading := Label.new()
	heading.text = title
	heading.add_theme_font_size_override("font_size", 13)
	heading.add_theme_color_override("font_color", TorkTheme.ORANGE)
	_list.add_child(heading)
	var shown := 0
	for entry in Registry.MODULES:
		if entry[1] != tier or not _matches(entry[0]):
			continue
		shown += 1
		_list.add_child(_module_row(entry))
	if shown == 0:
		var empty := Label.new()
		empty.text = "  (no modules match the filter)"
		empty.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		_list.add_child(empty)
	_list.add_child(HSeparator.new())


func _module_row(entry: Array) -> Control:
	var module_name := String(entry[0])
	var tier := String(entry[1])
	var row := HBoxContainer.new()
	var check := CheckBox.new()
	check.text = module_name
	check.button_pressed = bool(_enabled.get(module_name, entry[2]))
	check.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	check.clip_text = true
	row.add_child(check)
	var badge := Label.new()
	badge.text = Registry.default_badge(module_name)
	badge.add_theme_font_size_override("font_size", 11)
	badge.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	badge.custom_minimum_size = Vector2(64, 0)
	badge.add_theme_color_override("font_color",
		TorkTheme.ORANGE if module_name == "daslang Scripting"
		else TorkTheme.TEXT_MUTED)
	row.add_child(badge)
	if tier == Registry.TIER_RUNTIME:
		check.tooltip_text = "Runtime module: tick saves to tork_modules.cfg, no rebuild."
		check.toggled.connect(_on_runtime_toggled.bind(module_name))
	else:
		# Locked: the value records the build selection only.
		check.disabled = true
		check.tooltip_text = "Compile-time backend. Off = not built at all. " \
			+ "Change feature flag '%s' and rebuild to change this." \
			% Registry.feature_name(module_name)
		if module_name == "daslang Scripting":
			check.tooltip_text += " Defaults ON (2026-12-26); " \
				+ "GDScript stays on alongside it."
		var lock := Label.new()
		lock.text = "locked · --features %s · needs rebuild" \
			% Registry.feature_name(module_name)
		lock.add_theme_color_override("font_color", TorkTheme.TEXT_MUTED)
		lock.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		lock.custom_minimum_size = Vector2(110, 0)
		lock.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		lock.add_theme_font_size_override("font_size", 11)
		row.add_child(lock)
	return row


func _on_runtime_toggled(on: bool, module_name: String) -> void:
	if _building:
		return
	_enabled[module_name] = on
	_save("%s %s" % [module_name, "on" if on else "off"])


func _reset_runtime_defaults() -> void:
	for entry in Registry.MODULES:
		if entry[1] == Registry.TIER_RUNTIME:
			_enabled[entry[0]] = entry[2]
	_save("runtime modules reset to defaults")
	_rebuild_list()


func _save(what: String) -> void:
	var err := ModuleConfig.save_config(_enabled, _preserved)
	if err != "":
		_set_status("Save failed: " + err, true)
	else:
		_set_status("Saved res://tork_modules.cfg (%s)." % what, false)
