extends Node3D
## TorkEngine phone GPU test: a small playable scene (move with the
## on-screen buttons, JUMP, collect 5 orbs) rendered through the
## TorkGpuHarness CompositorEffect with every GPU compute pass on:
## Hi-Z, foliage bend, particle integrate, ocean FFT, deform, GI,
## postfx and FSR upscale. The harness script and shaders are copied
## in from gpu/ at build time by the gpu-phone-android workflow, so
## this example always tests the current engine passes.
##
## FSR shader pass is the default upscale here; the FSR SDK dispatch
## needs the branded engine build (patch 0002) and is not in the
## stock-template APK. XeSS/FleX are never defaults.

const Harness := preload("res://tork_gpu_harness.gd")
const FpsHud := preload("res://fps_hud.gd")

var _effect
var _player: CharacterBody3D
var _camera: Camera3D
var _move_dir := Vector2.ZERO
var _orbs_left := 5
var _time := 0.0
var _status: Label
var _hud
var _sun: DirectionalLight3D
var _boxes: Array[MeshInstance3D] = []
var _last_interactor_pos := Vector2(1e9, 1e9)


func _ready() -> void:
	_build_world()
	_build_player()
	_build_orbs()
	var hud = FpsHud.new()
	_hud = hud
	hud.move_input.connect(func(dir: Vector2) -> void: _move_dir = dir)
	hud.jump_pressed.connect(_jump)
	hud.tier_pressed.connect(_cycle_tier)
	hud.pass_pressed.connect(_cycle_pass)
	add_child(hud)
	_status = Label.new()
	_status.position = Vector2(16, 92)
	_status.add_theme_font_size_override("font_size", 26)
	_status.text = "Collect 5 orbs"
	var layer := CanvasLayer.new()
	layer.add_child(_status)
	add_child(layer)


func _build_world() -> void:
	_camera = Camera3D.new()
	_camera.position = Vector3(0.0, 14.0, 24.0)
	_camera.rotation_degrees = Vector3(-32.0, 0.0, 0.0)
	_camera.far = 150.0
	var environment := Environment.new()
	environment.background_mode = Environment.BG_COLOR
	environment.background_color = Color(0.35, 0.55, 0.75)
	environment.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	environment.ambient_light_color = Color(0.6, 0.65, 0.75)
	environment.tonemap_mode = Environment.TONE_MAPPER_LINEAR
	environment.glow_enabled = false
	_camera.environment = environment
	_effect = Harness.new()
	_effect.enable_hiz = true
	_effect.enable_foliage = true
	_effect.enable_particles = true
	_effect.enable_ocean = true
	_effect.enable_deform = true
	_effect.enable_gi = true
	_effect.enable_postfx = true
	_effect.enable_upscale_fsr = true
	# Mobile tier default: all passes, phone sizes (8-9 FPS at
	# desktop sizes on the budget test phone, 2026-12-27).
	_effect.apply_tier("mobile")
	_effect.queue_deform_stamp(Vector2(256, 256), 40.0, -0.2, 0.6)
	var compositor := Compositor.new()
	compositor.compositor_effects = [_effect]
	_camera.compositor = compositor
	add_child(_camera)
	var sun := DirectionalLight3D.new()
	_sun = sun
	sun.rotation_degrees = Vector3(-50.0, -30.0, 0.0)
	sun.shadow_enabled = true
	# Mobile shadow cost: one orthogonal cascade over the play
	# area instead of the default 4-split PSSM (Forward+ shadow
	# rendering was a top cost at 12-16 FPS on the test phone).
	sun.directional_shadow_mode = DirectionalLight3D.SHADOW_ORTHOGONAL
	sun.directional_shadow_max_distance = 55.0
	sun.directional_shadow_orthogonal_size = 38.0
	sun.directional_shadow_blend_splits = false
	# Mobile tier shadow atlas: 512px 16-bit instead of the
	# 4096px default; tier cycling raises it again.
	RenderingServer.directional_shadow_atlas_set_size(512, true)
	add_child(sun)
	var ground := MeshInstance3D.new()
	var plane := PlaneMesh.new()
	plane.size = Vector2(128.0, 128.0)
	ground.mesh = plane
	var ground_mat := StandardMaterial3D.new()
	ground_mat.albedo_color = Color(0.25, 0.55, 0.3)
	ground_mat.shading_mode = StandardMaterial3D.SHADING_MODE_PER_VERTEX
	ground.material_override = ground_mat
	ground.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(ground)
	var ground_body := StaticBody3D.new()
	var ground_shape := CollisionShape3D.new()
	var box := BoxShape3D.new()
	box.size = Vector3(128.0, 1.0, 128.0)
	ground_shape.shape = box
	ground_shape.position.y = -0.5
	ground_body.add_child(ground_shape)
	add_child(ground_body)
	# Boxes at varied depths so Hi-Z / GI / postfx have structure.
	for i in 24:
		var mesh_instance := MeshInstance3D.new()
		var mesh := BoxMesh.new()
		var height := 1.0 + float(i % 5)
		mesh.size = Vector3(2.0, height, 2.0)
		mesh_instance.mesh = mesh
		var mat := StandardMaterial3D.new()
		mat.albedo_color = Color.from_hsv(float(i) / 24.0, 0.55, 0.85)
		mat.shading_mode = StandardMaterial3D.SHADING_MODE_PER_VERTEX
		mesh_instance.material_override = mat
		mesh_instance.position = Vector3(
				-30.0 + float(i % 8) * 8.0, height * 0.5,
				-24.0 + float(i / 8) * 12.0)
		# Mobile tier: only the front row casts shadows (the
		# shadow pass re-renders every caster); tier cycling
		# re-enables the rest.
		if i >= 8:
			mesh_instance.cast_shadow = \
					GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		_boxes.append(mesh_instance)
		add_child(mesh_instance)
		# Collision body matching the mesh: without it the player
		# falls/runs through boxes (phone test bug 2026-12-27).
		var body := StaticBody3D.new()
		var shape := CollisionShape3D.new()
		# Named collision_box, not box: GDScript forbids redeclaring
		# a local in a nested block, and the ground body above
		# already declares `box` in this function. The duplicate
		# was a parse error, so the whole scene script failed to
		# load on the phone (blue clear-colour screen, v2).
		var collision_box := BoxShape3D.new()
		collision_box.size = mesh.size
		shape.shape = collision_box
		body.add_child(shape)
		body.position = mesh_instance.position
		add_child(body)


func _build_player() -> void:
	_player = CharacterBody3D.new()
	var shape := CollisionShape3D.new()
	var capsule := CapsuleShape3D.new()
	capsule.radius = 0.45
	capsule.height = 1.6
	shape.shape = capsule
	shape.position.y = 0.8
	_player.add_child(shape)
	var body := MeshInstance3D.new()
	var capsule_mesh := CapsuleMesh.new()
	capsule_mesh.radius = 0.45
	capsule_mesh.height = 1.6
	capsule_mesh.radial_segments = 16
	capsule_mesh.rings = 8
	body.mesh = capsule_mesh
	var mat := StandardMaterial3D.new()
	mat.albedo_color = Color(1.0, 0.55, 0.1)
	mat.shading_mode = StandardMaterial3D.SHADING_MODE_PER_VERTEX
	body.material_override = mat
	body.position.y = 0.8
	_player.add_child(body)
	_player.position = Vector3(0.0, 0.1, 10.0)
	_player.floor_snap_length = 0.4
	_player.floor_block_on_wall = true
	add_child(_player)


func _build_orbs() -> void:
	var spots := [Vector3(-12, 1, 2), Vector3(12, 1, 2), Vector3(0, 1, -8),
			Vector3(-18, 1, -14), Vector3(18, 1, -14)]
	for spot in spots:
		var area := Area3D.new()
		var shape := CollisionShape3D.new()
		var sphere := SphereShape3D.new()
		sphere.radius = 1.1
		shape.shape = sphere
		area.add_child(shape)
		var mesh_instance := MeshInstance3D.new()
		var mesh := SphereMesh.new()
		mesh.radius = 0.55
		mesh.height = 1.1
		mesh.radial_segments = 16
		mesh.rings = 8
		mesh_instance.mesh = mesh
		var mat := StandardMaterial3D.new()
		mat.albedo_color = Color(1.0, 0.85, 0.2)
		mat.emission_enabled = true
		mat.emission = Color(1.0, 0.75, 0.1)
		mat.shading_mode = StandardMaterial3D.SHADING_MODE_UNSHADED
		mesh_instance.material_override = mat
		mesh_instance.cast_shadow = \
				GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		area.add_child(mesh_instance)
		area.position = spot
		area.body_entered.connect(_on_orb_touched.bind(area))
		add_child(area)


func _on_orb_touched(body: Node3D, area: Area3D) -> void:
	if body != _player:
		return
	area.queue_free()
	_orbs_left -= 1
	_status.text = "Orbs left: %d" % _orbs_left if _orbs_left > 0 else "YOU WIN - GPU test scene complete"


func _jump() -> void:
	if _player.is_on_floor():
		_player.velocity.y = 7.5


func _physics_process(delta: float) -> void:
	var dir := _move_dir
	if Input.is_key_pressed(KEY_A):
		dir.x -= 1.0
	if Input.is_key_pressed(KEY_D):
		dir.x += 1.0
	if Input.is_key_pressed(KEY_W):
		dir.y -= 1.0
	if Input.is_key_pressed(KEY_S):
		dir.y += 1.0
	_player.velocity.x = dir.x * 8.0
	_player.velocity.z = dir.y * 8.0
	if not _player.is_on_floor():
		_player.velocity.y -= 20.0 * delta
	_player.move_and_slide()
	_camera.position = _player.position + Vector3(0.0, 14.0, 24.0)


func _process(delta: float) -> void:
	_time += delta
	# Player position drives the foliage bend field interactor.
	var pos := Vector2(_player.position.x, _player.position.z)
	if pos.distance_squared_to(_last_interactor_pos) > 0.0025:
		_last_interactor_pos = pos
		_effect.interactors = PackedVector4Array(
				[Vector4(pos.x, pos.y, 3.0, 25.0)])


var _tier_index := 0
var _pass_index := -1
const TIERS := ["mobile", "balanced", "allon"]
const PASS_FLAGS := ["enable_hiz", "enable_foliage", "enable_particles",
		"enable_ocean", "enable_deform", "enable_gi", "enable_postfx",
		"enable_upscale_fsr"]


func _cycle_tier() -> void:
	_tier_index = (_tier_index + 1) % TIERS.size()
	var tier: String = TIERS[_tier_index]
	_effect.apply_tier(tier)
	# Render scale + shadow cascades follow the tier: the two
	# biggest Forward+ costs on a budget Mali GPU. FSR 1.0
	# upscale (scaling_3d/mode=1) reconstructs the frame.
	match tier:
		"mobile":
			get_viewport().scaling_3d_scale = 0.5
			_sun.directional_shadow_mode = DirectionalLight3D.SHADOW_ORTHOGONAL
			RenderingServer.directional_shadow_atlas_set_size(512, true)
		"balanced":
			get_viewport().scaling_3d_scale = 0.65
			_sun.directional_shadow_mode = DirectionalLight3D.SHADOW_PARALLEL_2_SPLITS
			RenderingServer.directional_shadow_atlas_set_size(1024, true)
		_:
			get_viewport().scaling_3d_scale = 1.0
			_sun.directional_shadow_mode = DirectionalLight3D.SHADOW_PARALLEL_4_SPLITS
			RenderingServer.directional_shadow_atlas_set_size(4096, false)
	for i in _boxes.size():
		_boxes[i].cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_ON \
				if tier != "mobile" or i < 8 \
				else GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	_hud.set_tier(tier)
	_status.text = "Tier: %s" % tier


## Per-pass cost probe: each tap disables one more pass (restoring
## the previous), so the FPS delta shows that pass's cost.
func _cycle_pass() -> void:
	if _pass_index >= 0:
		_effect.set(PASS_FLAGS[_pass_index], true)
	_pass_index += 1
	if _pass_index >= PASS_FLAGS.size():
		_pass_index = -1
		_status.text = "All passes on (tier sizes)"
		return
	_effect.set(PASS_FLAGS[_pass_index], false)
	_status.text = "Disabled: %s - FPS delta = its cost" % PASS_FLAGS[_pass_index]
