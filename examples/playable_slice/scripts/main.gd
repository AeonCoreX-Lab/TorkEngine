extends Node3D
## TorkEngine playable slice: a small, complete, playable 3D game loop
## (move, collide, collect, win) used as a production-readiness harness.
##
## GDScript here is game/harness glue only. Engine logic stays in Rust
## modules (TorkEngine project rule); this scene proves the engine can
## host a real game loop, it is not engine code.
##
## Headless self-test: run with `--headless` (or pass `--self-test`
## after `--`). The test drives the player through the same physics
## path as live input, steers deterministically to every collectible,
## asserts movement, collection, win state, camera follow and wall
## collision, prints PLAYABLE_SLICE_OK and quits 0 (1 on failure).

const PlayerScript := preload("res://scripts/player.gd")
const CollectibleScript := preload("res://scripts/collectible.gd")
const HudScript := preload("res://scripts/hud.gd")
const CameraRigScript := preload("res://scripts/camera_rig.gd")

const ARENA_HALF := 12.0
const COLLECTIBLE_POSITIONS: Array[Vector3] = [
	Vector3(0.0, 1.0, 2.0),
	Vector3(-3.0, 1.0, -2.0),
	Vector3(3.0, 1.0, -3.0),
	Vector3(-4.0, 1.0, -7.0),
	Vector3(4.0, 1.0, -8.0),
]

var _player: CharacterBody3D
var _camera: Camera3D
var _hud: CanvasLayer
var _collectibles: Array[Area3D] = []
var _collected := 0
var _won := false


func _ready() -> void:
	_build_environment()
	_build_arena()
	_build_player_and_camera()
	_build_collectibles()
	_build_hud()
	_hud.set_counter(_collected, _collectibles.size())
	if _is_self_test():
		_run_self_test()


func _is_self_test() -> bool:
	if DisplayServer.get_name() == "headless":
		return true
	return "--self-test" in OS.get_cmdline_user_args()


# --- World construction -------------------------------------------------

func _material(color: Color) -> StandardMaterial3D:
	var material := StandardMaterial3D.new()
	material.albedo_color = color
	material.roughness = 0.9
	return material


func _add_box(parent: Node3D, box_name: String, size: Vector3,
		position: Vector3, color: Color) -> StaticBody3D:
	var body := StaticBody3D.new()
	body.name = box_name
	body.position = position
	var shape := CollisionShape3D.new()
	var box_shape := BoxShape3D.new()
	box_shape.size = size
	shape.shape = box_shape
	body.add_child(shape)
	var mesh_instance := MeshInstance3D.new()
	var mesh := BoxMesh.new()
	mesh.size = size
	mesh_instance.mesh = mesh
	mesh_instance.material_override = _material(color)
	body.add_child(mesh_instance)
	parent.add_child(body)
	return body


func _build_environment() -> void:
	var sun := DirectionalLight3D.new()
	sun.name = "Sun"
	sun.rotation_degrees = Vector3(-50.0, -35.0, 0.0)
	sun.shadow_enabled = true
	add_child(sun)

	var world_environment := WorldEnvironment.new()
	var environment := Environment.new()
	environment.background_mode = Environment.BG_COLOR
	environment.background_color = Color(0.35, 0.55, 0.75)
	environment.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	environment.ambient_light_color = Color(0.7, 0.8, 0.95)
	environment.ambient_light_energy = 0.6
	world_environment.environment = environment
	add_child(world_environment)


func _build_arena() -> void:
	# Ground slab with collision; top surface at y = 0.
	_add_box(self, "Ground", Vector3(ARENA_HALF * 2.0, 1.0, ARENA_HALF * 2.0),
		Vector3(0.0, -0.5, 0.0), Color(0.3, 0.65, 0.35))
	# Perimeter walls (inner faces at +/- ARENA_HALF).
	var wall_color := Color(0.55, 0.5, 0.45)
	var span := ARENA_HALF * 2.0 + 2.0
	_add_box(self, "WallNorth", Vector3(span, 2.0, 1.0),
		Vector3(0.0, 1.0, -ARENA_HALF - 0.5), wall_color)
	_add_box(self, "WallSouth", Vector3(span, 2.0, 1.0),
		Vector3(0.0, 1.0, ARENA_HALF + 0.5), wall_color)
	_add_box(self, "WallWest", Vector3(1.0, 2.0, span),
		Vector3(-ARENA_HALF - 0.5, 1.0, 0.0), wall_color)
	_add_box(self, "WallEast", Vector3(1.0, 2.0, span),
		Vector3(ARENA_HALF + 0.5, 1.0, 0.0), wall_color)
	# Obstacles to steer around / jump against.
	_add_box(self, "ObstacleA", Vector3(2.0, 1.0, 2.0),
		Vector3(2.0, 0.5, 0.0), Color(0.8, 0.45, 0.25))
	_add_box(self, "ObstacleB", Vector3(2.0, 1.5, 2.0),
		Vector3(-3.0, 0.75, -5.0), Color(0.65, 0.35, 0.6))
	_add_box(self, "ObstacleC", Vector3(3.0, 1.0, 1.5),
		Vector3(5.0, 0.5, 4.0), Color(0.35, 0.55, 0.7))
	_add_box(self, "ObstacleD", Vector3(1.5, 2.0, 1.5),
		Vector3(-6.0, 1.0, 5.0), Color(0.75, 0.65, 0.3))


func _build_player_and_camera() -> void:
	_player = PlayerScript.new()
	_player.position = Vector3(0.0, 0.2, 8.0)
	add_child(_player)

	_camera = CameraRigScript.new()
	_camera.target = _player
	add_child(_camera)
	_camera.snap_to_target()
	_camera.current = true


func _build_collectibles() -> void:
	for collectible_position in COLLECTIBLE_POSITIONS:
		var collectible: Area3D = CollectibleScript.new()
		collectible.position = collectible_position
		collectible.collected.connect(_on_collectible_collected)
		add_child(collectible)
		_collectibles.append(collectible)


func _build_hud() -> void:
	_hud = HudScript.new()
	add_child(_hud)
	_hud.touch_direction_changed.connect(
		func(direction: Vector3) -> void: _player.touch_direction = direction)
	_hud.touch_jump_changed.connect(
		func(pressed: bool) -> void: _player.scripted_jump = pressed)


func _on_collectible_collected(collectible: Area3D) -> void:
	_collectibles.erase(collectible)
	_collected += 1
	_hud.set_counter(_collected, _collected + _collectibles.size())
	if _collectibles.is_empty() and not _won:
		_won = true
		_hud.show_win()


# --- Deterministic headless self-test -----------------------------------

func _fail(message: String) -> void:
	printerr("PLAYABLE_SLICE_FAIL: " + message)
	get_tree().quit(1)


func _run_self_test() -> void:
	# Let the player settle onto the ground.
	for i in 10:
		await get_tree().physics_frame
	var start_position := _player.global_position
	var camera_start := _camera.global_position
	if not _player.is_on_floor():
		_fail("player did not land on the ground")
		return

	# Steer deterministically to the nearest remaining collectible,
	# through the real CharacterBody3D/Jolt physics path.
	var frames := 0
	var max_frames := 1200
	while not _won and frames < max_frames:
		var target: Area3D = null
		var best_distance := INF
		for collectible in _collectibles:
			var distance := _player.global_position.distance_to(collectible.global_position)
			if distance < best_distance:
				best_distance = distance
				target = collectible
		if target == null:
			break
		var to_target := target.global_position - _player.global_position
		to_target.y = 0.0
		_player.scripted_direction = to_target.normalized()
		await get_tree().physics_frame
		frames += 1
	_player.scripted_direction = Vector3.ZERO

	var moved := start_position.distance_to(_player.global_position)
	if moved < 5.0:
		_fail("player barely moved (%.2f m in %d frames)" % [moved, frames])
		return
	if _collected != COLLECTIBLE_POSITIONS.size():
		_fail("collected %d of %d orbs in %d frames"
			% [_collected, COLLECTIBLE_POSITIONS.size(), frames])
		return
	if not _won:
		_fail("win state not reached")
		return
	if camera_start.distance_to(_camera.global_position) < 1.0:
		_fail("camera did not follow the player")
		return

	# Wall collision: run at the north wall; the wall must stop us.
	_player.global_position = Vector3(0.0, 0.2, -9.0)
	_player.velocity = Vector3.ZERO
	_player.scripted_direction = Vector3.FORWARD
	for i in 90:
		await get_tree().physics_frame
	_player.scripted_direction = Vector3.ZERO
	if _player.global_position.z < -ARENA_HALF + 0.2:
		_fail("player passed through the north wall (z=%.2f)"
			% _player.global_position.z)
		return
	if _player.global_position.z > -10.0:
		_fail("player did not reach the north wall (z=%.2f)"
			% _player.global_position.z)
		return

	print("PLAYABLE_SLICE_OK collected=%d/%d moved=%.2fm frames=%d wall_z=%.2f"
		% [_collected, COLLECTIBLE_POSITIONS.size(), moved, frames,
			_player.global_position.z])
	get_tree().quit(0)
