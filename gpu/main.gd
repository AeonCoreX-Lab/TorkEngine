extends Node3D
## Demo scene for the TorkEngine GPU wiring harness: a ground plane
## and boxes for depth, a sphere marking the foliage interactor
## circling through the bend field, and the CompositorEffect pass
## list (Hi-Z pyramid, foliage bend, particle integrate) running
## every frame on the RenderingDevice.
##
## This is a wiring demo, not a game scene: particles and bend
## displacement live in GPU buffers (see get_particle_buffer /
## get_bend_buffer on the harness) and are not drawn here yet.

const Harness := preload("res://tork_gpu_harness.gd")

# Untyped on purpose: the harness class_name registers on project
# import, and this demo must also parse before that first import.
var _effect
var _interactor_marker: MeshInstance3D
var _time: float = 0.0


func _ready() -> void:
	var camera := Camera3D.new()
	camera.position = Vector3(0.0, 14.0, 22.0)
	camera.rotation_degrees = Vector3(-32.0, 0.0, 0.0)
	var environment := Environment.new()
	environment.background_mode = Environment.BG_COLOR
	environment.background_color = Color(0.08, 0.1, 0.14)
	_effect = Harness.new()
	_effect.enable_ocean = true
	_effect.enable_deform = true
	_effect.enable_gi = true
	_effect.enable_postfx = true
	_effect.enable_upscale_fsr = true
	_effect.queue_deform_stamp(Vector2(256, 256), 40.0, -0.2, 0.6)
	var compositor := Compositor.new()
	compositor.compositor_effects = [_effect]
	camera.compositor = compositor
	camera.environment = environment
	add_child(camera)

	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-50.0, -30.0, 0.0)
	add_child(sun)

	var ground := MeshInstance3D.new()
	var plane := PlaneMesh.new()
	plane.size = Vector2(128.0, 128.0)
	ground.mesh = plane
	add_child(ground)

	# Boxes at varied depths so the Hi-Z pyramid has structure.
	for i in 24:
		var box := MeshInstance3D.new()
		var mesh := BoxMesh.new()
		var height := 1.0 + float(i % 5)
		mesh.size = Vector3(2.0, height, 2.0)
		box.mesh = mesh
		box.position = Vector3(
				-30.0 + float(i % 8) * 8.0, height * 0.5,
				-24.0 + float(i / 8) * 12.0)
		add_child(box)

	_interactor_marker = MeshInstance3D.new()
	var sphere := SphereMesh.new()
	sphere.radius = 0.6
	sphere.height = 1.2
	_interactor_marker.mesh = sphere
	add_child(_interactor_marker)


func _process(delta: float) -> void:
	_time += delta
	# Circle the interactor through the foliage bend field.
	var pos := Vector2(cos(_time * 0.5), sin(_time * 0.5)) * 10.0
	_effect.interactors = PackedVector4Array([Vector4(pos.x, pos.y, 3.0, 25.0)])
	_interactor_marker.position = Vector3(pos.x, 0.6, pos.y)
