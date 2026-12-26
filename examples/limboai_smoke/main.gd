extends Node
## Headless LimboAI smoke: proves the pinned LimboAI GDExtension
## loads in this engine build, a behavior tree ticks against a
## blackboard (SUCCESS, then FAILURE after the variable changes),
## and a hierarchical state machine transitions on an event.
## (GDScript here is test harness only; engine code is Rust,
## LimboAI itself is upstream C++.)
##
## The addon is fetched, not vendored (fetch_limboai.sh, pinned
## v1.9.0 / 65dc1ac65c48bc7f283e3891a579eccbd1b4c209). This script
## therefore never names the native LimboAI classes directly: it
## would fail to parse when the addon is absent. Everything goes
## through ClassDB / dynamic calls so the absent case can report
## LIMBOAI_SMOKE_SKIPPED with a reason instead of a parse error.
##
## Markers (grep these, not just the exit code):
##   LIMBOAI_SMOKE_OK      addon present and working, exit 0
##   LIMBOAI_SMOKE_SKIPPED addon absent, exit 0, unless the
##                         environment variable
##                         TORK_LIMBOAI_REQUIRED=1, then exit 1
##   LIMBOAI_SMOKE_FAILED  addon present but broken, exit 1

const GDEXTENSION_PATH := "res://addons/limboai/bin/limboai.gdextension"
const VERSION_PATH := "res://addons/limboai/version.txt"
const EXPECTED_VERSION := "v1.9.0"


func _skipped(reason: String) -> void:
	print("LIMBOAI_SMOKE_SKIPPED reason=", reason,
		" hint=run ./fetch_limboai.sh in examples/limboai_smoke")
	var required := OS.get_environment("TORK_LIMBOAI_REQUIRED") == "1"
	get_tree().quit(1 if required else 0)


func _failed(reason: String) -> void:
	push_error("LimboAI smoke FAILED: " + reason)
	print("LIMBOAI_SMOKE_FAILED reason=", reason)
	get_tree().quit(1)


func _ready() -> void:
	print("TorkEngine LimboAI smoke: engine ",
		Engine.get_version_info()["string"])

	if not FileAccess.file_exists(GDEXTENSION_PATH):
		_skipped("addon_not_fetched:" + GDEXTENSION_PATH + "_missing")
		return
	for cls in [&"BTPlayer", &"BehaviorTree", &"Blackboard",
			&"BTSequence", &"BTCheckVar", &"LimboHSM", &"LimboState"]:
		if not ClassDB.class_exists(cls):
			# Files are present but the native library did not
			# register: wrong platform binary, failed load, or an
			# engine build without GDExtension support. That is a
			# failure, not a skip, because the fetch step was done.
			_failed("gdextension_present_but_class_not_registered:" + String(cls))
			return

	var version := FileAccess.get_file_as_string(VERSION_PATH).strip_edges()
	if version != EXPECTED_VERSION:
		_failed("version_mismatch expected=%s got=%s" % [EXPECTED_VERSION, version])
		return

	# Blackboard round-trip.
	var blackboard: Object = ClassDB.instantiate(&"Blackboard")
	blackboard.call(&"set_var", &"counter", 41)
	if int(blackboard.call(&"get_var", &"counter", -1)) != 41:
		_failed("blackboard_round_trip_failed")
		return

	# Behavior tree: Sequence[CheckVar(counter == 41), AlwaysSucceed].
	var check: Object = ClassDB.instantiate(&"BTCheckVar")
	check.set(&"variable", &"counter")
	check.set(&"check_type", 0) # Equal
	var expected: Object = ClassDB.instantiate(&"BBVariant")
	expected.set(&"saved_value", 41)
	check.set(&"value", expected)
	var sequence: Object = ClassDB.instantiate(&"BTSequence")
	sequence.call(&"add_child", check)
	sequence.call(&"add_child", ClassDB.instantiate(&"BTAlwaysSucceed"))
	var tree: Object = ClassDB.instantiate(&"BehaviorTree")
	tree.set(&"root_task", sequence)

	var player: Object = ClassDB.instantiate(&"BTPlayer")
	player.set(&"update_mode",
		ClassDB.class_get_integer_constant(&"BTPlayer", &"MANUAL"))
	player.set(&"behavior_tree", tree)
	player.set(&"blackboard", blackboard)
	# Code-built trees have no owner/scene root; LimboAI needs the
	# hint to initialise (editor-built scenes get it from the tree).
	player.call(&"set_scene_root_hint", self)
	player.set(&"agent_node", NodePath(".."))
	add_child(player as Node)

	var success := ClassDB.class_get_integer_constant(&"BT", &"SUCCESS")
	var failure := ClassDB.class_get_integer_constant(&"BT", &"FAILURE")
	player.call(&"update", 0.016)
	var instance: Object = player.call(&"get_bt_instance")
	if instance == null:
		_failed("bt_instance_null_after_update")
		return
	var status := int(instance.call(&"get_last_status"))
	if status != success:
		_failed("bt_expected_SUCCESS_got_status=%d" % status)
		return

	# Same tree, variable changed: the check must now fail.
	blackboard.call(&"set_var", &"counter", 0)
	player.call(&"restart")
	player.call(&"update", 0.016)
	instance = player.call(&"get_bt_instance")
	status = int(instance.call(&"get_last_status"))
	if status != failure:
		_failed("bt_expected_FAILURE_got_status=%d" % status)
		return

	# Hierarchical state machine: Idle --go--> Patrol.
	var hsm: Object = ClassDB.instantiate(&"LimboHSM")
	var idle: Object = ClassDB.instantiate(&"LimboState")
	idle.set(&"name", "Idle")
	var patrol: Object = ClassDB.instantiate(&"LimboState")
	patrol.set(&"name", "Patrol")
	(hsm as Node).add_child(idle as Node)
	(hsm as Node).add_child(patrol as Node)
	add_child(hsm as Node)
	hsm.set(&"initial_state", idle)
	hsm.call(&"add_transition", idle, patrol, &"go")
	hsm.call(&"initialize", self, blackboard)
	hsm.call(&"set_active", true)
	if hsm.call(&"get_active_state") != idle:
		_failed("hsm_initial_state_not_idle")
		return
	hsm.call(&"dispatch", &"go")
	if hsm.call(&"get_active_state") != patrol:
		_failed("hsm_transition_to_patrol_failed")
		return

	print("LIMBOAI_SMOKE_OK version=", version,
		" bt_success_then_failure=true hsm_transition=Idle->Patrol")
	get_tree().quit(0)
