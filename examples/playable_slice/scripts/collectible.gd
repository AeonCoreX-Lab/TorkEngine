extends Area3D
## A collectible pickup (GDScript harness only). Emits `collected`
## once when the player body enters, then removes itself.

signal collected(collectible: Area3D)

var _taken := false
var _base_y := 0.0
var _time := 0.0


func _init() -> void:
	name = "Collectible"
	monitoring = true
	var shape := CollisionShape3D.new()
	var sphere := SphereShape3D.new()
	sphere.radius = 0.7
	shape.shape = sphere
	add_child(shape)

	var body := MeshInstance3D.new()
	body.name = "Body"
	var mesh := SphereMesh.new()
	mesh.radius = 0.35
	mesh.height = 0.7
	body.mesh = mesh
	var material := StandardMaterial3D.new()
	material.albedo_color = Color(1.0, 0.75, 0.1)
	material.emission_enabled = true
	material.emission = Color(1.0, 0.6, 0.05)
	material.emission_energy_multiplier = 0.8
	body.material_override = material
	add_child(body)

	body_entered.connect(_on_body_entered)


func _ready() -> void:
	_base_y = position.y
	# Deterministic phase from position, so motion is reproducible.
	_time = position.x * 0.7 + position.z * 1.3


func _process(delta: float) -> void:
	_time += delta
	position.y = _base_y + sin(_time * 2.5) * 0.15
	rotate_y(delta * 2.0)


func _on_body_entered(body: Node3D) -> void:
	if _taken or body.name != "Player":
		return
	_taken = true
	collected.emit(self)
	queue_free()
