@tool
extends RefCounted
## Read/write tork_modules.cfg, the project file holding editor
## module ticks. Format is owned by the Rust side
## (ModuleSet::to_config / from_config in
## modules/tork_modules/src/toggle.rs):
##
##   # TorkEngine module ticks (editor-managed)
##   meshoptimizer = on
##   Terrain3D = off
##
## One "Name = on|off" line per module ("true"/"false" also parse,
## matching Rust). Differences from the Rust parser, by design for
## an editor: unknown module names and malformed lines are
## collected and reported instead of failing the whole file, and
## preserved on save as comments (so the strict Rust parser still
## accepts the file). The editor must not destroy a hand-edited
## file, and must not write one the engine rejects.

const Registry := preload("res://addons/tork_editor/src/module_registry.gd")

const DEFAULT_PATH := "res://tork_modules.cfg"
const HEADER := "# TorkEngine module ticks (editor-managed)"


## Returns {exists, enabled: {name: bool}, unknown: [names],
## bad_lines: [lines], preserved: [raw lines to keep on save],
## error: String}. Missing file is not an error: defaults apply.
static func load_config(path: String = DEFAULT_PATH) -> Dictionary:
	var result := {
		"exists": false,
		"enabled": Registry.defaults(),
		"unknown": [],
		"bad_lines": [],
		"preserved": [],
		"error": "",
	}
	if not FileAccess.file_exists(path):
		return result
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		result["error"] = "cannot open %s (error %d)" % [path, FileAccess.get_open_error()]
		return result
	result["exists"] = true
	var text := file.get_as_text()
	file.close()
	for raw_line in text.split("\n"):
		var line := raw_line.strip_edges()
		if line.is_empty() or line.begins_with("#"):
			continue
		var eq := line.find("=")
		if eq < 0:
			result["bad_lines"].append(raw_line)
			result["preserved"].append(raw_line)
			continue
		var name := line.substr(0, eq).strip_edges()
		var value := line.substr(eq + 1).strip_edges().to_lower()
		var on: Variant = null
		if value == "on" or value == "true":
			on = true
		elif value == "off" or value == "false":
			on = false
		if on == null:
			result["bad_lines"].append(raw_line)
			result["preserved"].append(raw_line)
			continue
		var entry := Registry.find(name)
		if entry.is_empty():
			result["unknown"].append(name)
			result["preserved"].append(raw_line)
			continue
		# Canonical registry spelling wins over the file's casing.
		result["enabled"][entry["name"]] = on
	return result


## Serialise exactly like ModuleSet::to_config (registry order,
## every module listed), then append preserved unknown/bad lines
## under a marker comment so nothing hand-written is lost.
static func to_text(enabled: Dictionary, preserved: Array = []) -> String:
	var lines: Array[String] = [HEADER]
	for entry in Registry.MODULES:
		var on := bool(enabled.get(entry[0], entry[2]))
		lines.append("%s = %s" % [entry[0], "on" if on else "off"])
	if not preserved.is_empty():
		lines.append("# Preserved lines the editor does not recognise (commented out):")
		for raw_line in preserved:
			lines.append("# [preserved] " + str(raw_line).strip_edges())
	return "\n".join(lines) + "\n"


## Write via a temp file + rename so a crash mid-save cannot leave
## a truncated config. Returns "" on success, else an error string.
static func save_config(enabled: Dictionary, preserved: Array = [],
		path: String = DEFAULT_PATH) -> String:
	var tmp_path := path + ".tmp"
	var file := FileAccess.open(tmp_path, FileAccess.WRITE)
	if file == null:
		return "cannot open %s for writing (error %d)" % [tmp_path, FileAccess.get_open_error()]
	file.store_string(to_text(enabled, preserved))
	file.close()
	var dir := DirAccess.open(path.get_base_dir())
	if dir == null:
		return "cannot open directory %s" % path.get_base_dir()
	var err := dir.rename(tmp_path.get_file(), path.get_file())
	if err != OK:
		return "rename %s -> %s failed (error %d)" % [tmp_path, path, err]
	return ""
