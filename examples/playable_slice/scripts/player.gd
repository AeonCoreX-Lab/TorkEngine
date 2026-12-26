extends CharacterBody3D
## Player character for the playable slice (GDScript harness only;
## engine logic stays in Rust per the TorkEngine project rule).
##
## Movement: WASD / arrow keys, Space to jump, plus an on-screen touch
## direction fed in by the HUD. The headless self-test drives the same
## code path through `scripted_direction` instead of real input.

const SPEED := 6.0
const JUMP_VELOCITY := 6.5
const GRAVITY := 18.0

## Set by touch buttons (HUD). Horizontal, world-aligned.
var touch_direction := Vector3.ZERO
## Set by the deterministic headless self-test. When non-zero it
## overrides live input so the test exercises real physics movement.
var scripted_direction := Vector3.ZERO
var scripted_jump := false


func _init() -> void:
	name = "Player"
	var shape := CollisionShape3D.new()
	var capsule := CapsuleShape3D.new()
	capsule.radius = 0.4
	capsule.height = 1.6
	shape.shape = capsule
	shape.position.y = 0.8
	add_child(shape)

	var body := MeshInstance3D.new()
	var mesh := CapsuleMesh.new()
	mesh.radius = 0.4
	mesh.height = 1.6
	body.mesh = mesh
	body.position.y = 0.8
	var material := StandardMaterial3D.new()
	material.albedo_color = Color(0.15, 0.45, 0.95)
	body.material_override = material
	add_child(body)

	# A small "nose" so facing is readable while playing.
	var nose := MeshInstance3D.new()
	var nose_mesh := BoxMesh.new()
	nose_mesh.size = Vector3(0.25, 0.25, 0.35)
	nose.mesh = nose_mesh
	nose.position = Vector3(0.0, 1.25, -0.45)
	var nose_material := StandardMaterial3D.new()
	nose_material.albedo_color = Color(1.0, 0.85, 0.2)
	nose.material_override = nose_material
	add_child(nose)


func _read_input_direction() -> Vector3:
	if scripted_direction != Vector3.ZERO:
		return scripted_direction.normalized()
	var direction := Vector3.ZERO
	if Input.is_physical_key_pressed(KEY_W) or Input.is_physical_key_pressed(KEY_UP):
		direction.z -= 1.0
	if Input.is_physical_key_pressed(KEY_S) or Input.is_physical_key_pressed(KEY_DOWN):
		direction.z += 1.0
	if Input.is_physical_key_pressed(KEY_A) or Input.is_physical_key_pressed(KEY_LEFT):
		direction.x -= 1.0
	if Input.is_physical_key_pressed(KEY_D) or Input.is_physical_key_pressed(KEY_RIGHT):
		direction.x += 1.0
	direction += touch_direction
	if direction.length() > 1.0:
		direction = direction.normalized()
	return direction


func _physics_process(delta: float) -> void:
	var direction := _read_input_direction()
	velocity.x = direction.x * SPEED
	velocity.z = direction.z * SPEED

	if is_on_floor():
		velocity.y = -0.5
		if scripted_jump or Input.is_physical_key_pressed(KEY_SPACE):
			velocity.y = JUMP_VELOCITY
	else:
		velocity.y -= GRAVITY * delta

	if direction != Vector3.ZERO:
		# Face movement direction (yaw only).
		rotation.y = lerp_angle(rotation.y, atan2(-direction.x, -direction.z), 0.25)

	move_and_slide()
