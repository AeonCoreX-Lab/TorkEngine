@tool
extends VBoxContainer
## "Tork Hub" dock: download-on-demand view over the project
## tork.lock and the offline module cache.
##
## Honest scope: this dock reads the lockfile and the cache
## directory and shows what is cached, what would be downloaded,
## and what needs no download. It does not fetch anything itself;
## the hub tooling performs downloads and verifies each pack
## against the lockfile SHA-256 pin before caching it
## (modules/tork_hub, docs/module-hub.md).

const HubModel := preload("res://addons/tork_editor/src/hub_model.gd")

const LOCKFILE_PATH := "res://tork.lock"
const CACHE_SETTING := "tork/hub_cache_path"

var _status: Label
var _list: ItemList


func _init() -> void:
	name = "Tork Hub"


func _ready() -> void:
	var title := Label.new()
	title.text = "Tork Module Hub"
	add_child(title)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)

	_list = ItemList.new()
	_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_list)

	var refresh := Button.new()
	refresh.text = "Refresh"
	refresh.pressed.connect(refresh_plan)
	add_child(refresh)

	refresh_plan()


func _cache_digests() -> Dictionary:
	var digests := {}
	var cache_path := String(ProjectSettings.get_setting(
			CACHE_SETTING, "user://tork_hub_cache"))
	var artifacts := cache_path.path_join("artifacts")
	var dir := DirAccess.open(artifacts)
	if dir == null:
		return digests
	for shard in dir.get_directories():
		var sub := DirAccess.open(artifacts.path_join(shard))
		if sub == null:
			continue
		for file_name in sub.get_files():
			if file_name.length() == 64:
				digests[file_name.to_lower()] = true
	return digests


func refresh_plan() -> void:
	_list.clear()
	if not FileAccess.file_exists(LOCKFILE_PATH):
		_status.text = "No tork.lock in this project yet. Enable modules in " \
				+ "the Tork Modules panel; the hub resolver writes the lockfile " \
				+ "and only the packs you enable are downloaded."
		return
	var text := FileAccess.get_file_as_string(LOCKFILE_PATH)
	var parsed := HubModel.parse_lockfile(text)
	if not parsed.ok:
		_status.text = "tork.lock error: " + String(parsed.error)
		return
	var actions := HubModel.plan_actions(parsed.modules, _cache_digests())
	_status.text = "Engine %s, platform %s. %s" % [
			parsed.engine, parsed.platform, HubModel.summary(actions)]
	for a in actions:
		var label := "%s %s — %s" % [a.name, a.version, a.action]
		if a.action == "download" and not String(a.artifact).is_empty():
			label += " (" + String(a.artifact) + ")"
		_list.add_item(label)
