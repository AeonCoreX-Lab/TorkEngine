extends Node
## Headless Yarn Spinner smoke: proves the pinned Yarn Spinner
## for Godot (GDScript) addon loads in this engine build and runs
## a compiled dialogue end to end — line, options, chosen branch,
## completion — through the signal presenter.
## (GDScript here is test harness only; engine code is Rust, the
## addon itself is upstream GDScript under the YSPL licence.)
##
## The addon is fetched, not vendored (fetch_yarn.sh, pinned
## commit a89f451983ba4087432a3ac30548c0704c31997a, plugin
## version 3.3.2). This script therefore loads the addon scripts
## by path and calls them dynamically, so it still parses when
## the addon is absent and can report YARN_SMOKE_SKIPPED with a
## reason instead of a parse error.
##
## Compiling smoke.yarnproject happens at import time and needs
## the ysc .NET tool (the free addon bundles no compiler binary);
## if the compiled project resource is unavailable the smoke
## reports SKIPPED with that reason, not a false pass.
##
## Markers (grep these, not just the exit code):
##   YARN_SMOKE_OK      addon present, dialogue ran, exit 0
##   YARN_SMOKE_SKIPPED addon absent or project uncompiled,
##                      exit 0, unless TORK_YARN_REQUIRED=1,
##                      then exit 1
##   YARN_SMOKE_FAILED  addon present but broken, exit 1

const PLUGIN_CFG := "res://addons/yarn_spinner/plugin.cfg"
const RUNNER_SCRIPT := "res://addons/yarn_spinner/dialogue_runner.gd"
const PRESENTER_SCRIPT := "res://addons/yarn_spinner/ui/signal_presenter.gd"
const PROJECT_PATH := "res://smoke.yarnproject"
const EXPECTED_VERSION := "3.3.2"

var _lines: Array[String] = []
var _options_seen := 0
var _completed := false
var _presenter: Object


func _skipped(reason: String) -> void:
	print("YARN_SMOKE_SKIPPED reason=", reason,
		" hint=run ./fetch_yarn.sh in examples/yarn_smoke,",
		" install ysc (dotnet tool install -g",
		" YarnSpinner.Console --version 3.3.4), then re-import")
	var required := OS.get_environment("TORK_YARN_REQUIRED") == "1"
	get_tree().quit(1 if required else 0)


func _failed(reason: String) -> void:
	push_error("Yarn Spinner smoke FAILED: " + reason)
	print("YARN_SMOKE_FAILED reason=", reason)
	get_tree().quit(1)


func _on_line(line_data: Dictionary) -> void:
	_lines.append(String(line_data.get("text", "")))
	# Let the runner finish delivering the line before advancing.
	_presenter.call_deferred(&"proceed")


func _on_options(options_data: Array) -> void:
	_options_seen = options_data.size()
	_presenter.call_deferred(&"choose_option", 0)


func _on_completed() -> void:
	_completed = true


func _ready() -> void:
	print("TorkEngine Yarn Spinner smoke: engine ",
		Engine.get_version_info()["string"])

	if not FileAccess.file_exists(PLUGIN_CFG):
		_skipped("addon_not_fetched:" + PLUGIN_CFG + "_missing")
		return
	var cfg := ConfigFile.new()
	if cfg.load(PLUGIN_CFG) != OK \
			or String(cfg.get_value("plugin", "version", "")) != EXPECTED_VERSION:
		_failed("plugin_version_mismatch expected=" + EXPECTED_VERSION)
		return

	var runner_script: Script = load(RUNNER_SCRIPT)
	var presenter_script: Script = load(PRESENTER_SCRIPT)
	if runner_script == null or presenter_script == null:
		_failed("addon_scripts_failed_to_load")
		return

	var project: Resource = load(PROJECT_PATH)
	if project == null:
		# Import could not compile the .yarnproject, almost
		# always because ysc was not on PATH at import time.
		_skipped("yarnproject_not_compiled:ysc_missing_at_import")
		return

	_presenter = presenter_script.new()
	var runner: Object = runner_script.new()
	add_child(_presenter as Node)
	add_child(runner as Node)
	_presenter.connect(&"line_received", _on_line)
	_presenter.connect(&"options_received", _on_options)
	runner.connect(&"dialogue_completed", _on_completed)
	runner.set(&"yarn_project", project)
	runner.call(&"add_presenter", _presenter)
	runner.call(&"start_dialogue", "Start")

	# Dialogue is async; wait for completion with a hard timeout
	# so a stuck runner fails instead of hanging CI.
	var waited := 0.0
	while not _completed and waited < 10.0:
		await get_tree().process_frame
		waited += get_process_delta_time()
	if not _completed:
		_failed("dialogue_did_not_complete lines=%s options=%d"
			% [str(_lines), _options_seen])
		return
	if _options_seen != 2:
		_failed("expected_2_options_got=%d" % _options_seen)
		return
	for expected in ["Hello from TorkEngine.", "Tea it is.", "Done."]:
		if not _lines.has(expected):
			_failed("missing_line:%s got=%s" % [expected, str(_lines)])
			return

	print("YARN_SMOKE_OK version=", EXPECTED_VERSION,
		" lines=", _lines.size(), " options=", _options_seen,
		" branch=tea")
	get_tree().quit(0)
