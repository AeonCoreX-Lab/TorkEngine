@tool
extends VBoxContainer
## "Hub" dock (Tork Hub): download-on-demand view over the project
## tork.lock and the offline module cache.
##
## Honest scope: this dock reads the lockfile and the cache
## directory and shows what is cached, what would be downloaded,
## and what needs no download. It also browses the decentralised
## Tork Store index (docs/asset-store.md) next to a link to the
## Godot Asset Library. Installing is done by the hub tooling,
## which verifies every pack against the lockfile SHA-256 pin
## before caching it (modules/tork_hub, docs/module-hub.md).

const HubModel := preload("res://addons/tork_editor/src/hub_model.gd")
const Registry := preload("res://addons/tork_editor/src/module_registry.gd")
const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

const LOCKFILE_PATH := "res://tork.lock"
const CACHE_SETTING := "tork/hub_cache_path"
const STORE_INDEX_SETTING := "tork/store_index_url"
const STORE_INDEX_URL := "https://raw.githubusercontent.com/AeonCoreX-Lab/tork-store/main/index.json"
const STORE_WEB_URL := "https://aeoncorex-lab.github.io/tork-store/"
const GODOT_ASSET_LIBRARY_URL := "https://godotengine.org/asset-library/asset"

var _status: Label
var _list: ItemList
var _store_status: Label
var _store_list: ItemList
var _http: HTTPRequest


func _init() -> void:
	name = "Hub"


func _ready() -> void:
	add_theme_constant_override("separation", 6)
	add_child(TorkTheme.build_header("Tork Module Hub"))

	# Store first: on a phone the dock is one narrow column, so
	# the Tork Store catalogue (and the Godot Asset Library link
	# beside it) must be visible without scrolling past the
	# lockfile plan. The index loads automatically; Browse is a
	# retry/refresh, not a gate.
	var store_title := Label.new()
	store_title.text = "Tork Store (decentralised index)"
	add_child(store_title)

	_store_status = Label.new()
	_store_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_store_status.text = "Browse plugins, assets and modules published " \
			+ "from their authors' own repositories."
	add_child(_store_status)

	_store_list = ItemList.new()
	_store_list.custom_minimum_size.y = 140
	_store_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_store_list)

	var store_buttons := HFlowContainer.new()
	store_buttons.add_theme_constant_override("h_separation", 6)
	store_buttons.add_theme_constant_override("v_separation", 6)
	add_child(store_buttons)

	var browse := Button.new()
	browse.text = "Browse Tork Store"
	browse.custom_minimum_size.y = 36
	browse.pressed.connect(_browse_store)
	store_buttons.add_child(browse)

	var store_web := Button.new()
	store_web.text = "Tork Store Website"
	store_web.custom_minimum_size.y = 36
	store_web.pressed.connect(func() -> void: OS.shell_open(STORE_WEB_URL))
	store_buttons.add_child(store_web)

	var godot_lib := Button.new()
	godot_lib.text = "Godot Asset Library"
	godot_lib.custom_minimum_size.y = 36
	godot_lib.pressed.connect(
			func() -> void: OS.shell_open(GODOT_ASSET_LIBRARY_URL))
	store_buttons.add_child(godot_lib)

	var registry_line := Label.new()
	registry_line.text = Registry.summary_text() + ". " \
		+ "Only enabled modules are downloaded; export ships " \
		+ "enabled modules only."
	registry_line.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	registry_line.add_theme_color_override("font_color",
		TorkTheme.TEXT_MUTED)
	add_child(registry_line)

	_status = Label.new()
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	add_child(_status)

	_list = ItemList.new()
	_list.custom_minimum_size.y = 80
	_list.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_list)

	var refresh := Button.new()
	refresh.text = "Refresh"
	refresh.custom_minimum_size.y = 36
	refresh.pressed.connect(refresh_plan)
	add_child(refresh)

	_http = HTTPRequest.new()
	_http.request_completed.connect(_on_store_index_loaded)
	add_child(_http)

	refresh_plan()
	_browse_store()


func _browse_store() -> void:
	var url := String(ProjectSettings.get_setting(
			STORE_INDEX_SETTING, STORE_INDEX_URL))
	_store_status.text = "Loading store index..."
	var err := _http.request(url)
	if err != OK:
		_store_status.text = "Could not start index request (error %d). " % err \
				+ "Check the network or open the store website."


func _on_store_index_loaded(result: int, response_code: int,
		_headers: PackedStringArray, body: PackedByteArray) -> void:
	_store_list.clear()
	if result != HTTPRequest.RESULT_SUCCESS or response_code != 200:
		_store_status.text = "Store index unavailable (HTTP %d). " % response_code \
				+ "The index is a public git repository; a project can " \
				+ "point tork/store_index_url at its own mirror."
		return
	var parsed := HubModel.parse_store_index(body.get_string_from_utf8())
	if not parsed.ok:
		_store_status.text = "Store index error: " + String(parsed.error)
		return
	_store_status.text = "%d package(s) in the index. Installing runs " \
			% parsed.packages.size() \
			+ "through the Module Hub with checksum verification."
	for pkg in parsed.packages:
		# Badge before kind/licence: ItemList rows ellipsise on a
		# phone-width dock, and the trust badge must stay visible.
		var label := "%s %s" % [pkg.title, pkg.version]
		if pkg.signed:
			label += " · signed"
		if not String(pkg.publisher).is_empty():
			label += " · by " + String(pkg.publisher)
		label += " [%s, %s]" % [pkg.kind, pkg.licence]
		if pkg.never_default:
			label += " — opt-in only"
		_store_list.add_item(label)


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
