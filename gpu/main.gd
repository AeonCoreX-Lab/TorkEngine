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
var _frame: int = 0
var _selftest: bool = OS.has_environment("TORK_GPU_SELFTEST")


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
	_effect.enable_gi_cascade = true
	_effect.enable_ssgi = true
	_effect.enable_postfx = true
	_effect.enable_atmosphere = true
	_register_gi_mesh()
	_effect.enable_upscale_fsr = true
	if _selftest:
		# Exercise the harness instancing path end to end:
		# registered instances culled against the frame pyramid
		# every frame, read back in the self-test report.
		_effect.enable_instancing = true
		var instancing := preload("res://tork_instancing_rd.gd")
		var packed := PackedByteArray()
		for i in 100:
			var x := -20.0 + float(i % 10) * 4.0
			var z := -20.0 + float(i / 10) * 4.0
			packed.append_array(instancing.pack_instance(
					Vector3(x - 1.0, 0.0, z - 1.0),
					Vector3(x + 1.0, 2.0, z + 1.0),
					0, 36, i * 36, 0, 1, [i, 1, 1, i]))
		_effect.register_instances(packed, 100)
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
	_frame += 1
	if _selftest and _frame == 30:
		RenderingServer.call_on_render_thread(_report_gi)
	if _selftest and _frame == 31:
		# Second self-test phase: switch the world tier from
		# cascade to the two-level radiance-cache (brixel) GI
		# and let its caches converge before readback.
		_effect.enable_gi_brixel = true
		_effect.enable_gi_cascade = false
		_effect.enable_ssgi = false
	if _selftest and _frame == 55:
		RenderingServer.call_on_render_thread(_report_brixel)
	_time += delta
	# Circle the interactor through the foliage bend field.
	var pos := Vector2(cos(_time * 0.5), sin(_time * 0.5)) * 10.0
	_effect.interactors = PackedVector4Array([Vector4(pos.x, pos.y, 3.0, 25.0)])
	_interactor_marker.position = Vector3(pos.x, 0.6, pos.y)


## World-space GI geometry for the cascade path: red floor slab,
## back wall, and an emissive block — solid boxes matching the
## tork_gi bench scene, registered as triangle soup with
## per-triangle albedo/emissive.
func _register_gi_mesh() -> void:
	var positions := PackedVector3Array()
	var albedos := PackedColorArray()
	var emissives := PackedColorArray()
	_append_box(positions, albedos, emissives,
			Vector3(-8.0, -1.0, -8.0), Vector3(8.0, 0.0, 8.0),
			Color(0.8, 0.25, 0.2), Color.BLACK)
	_append_box(positions, albedos, emissives,
			Vector3(-8.0, 0.0, -8.0), Vector3(8.0, 6.0, -7.0),
			Color(0.7, 0.7, 0.75), Color.BLACK)
	_append_box(positions, albedos, emissives,
			Vector3(2.0, 2.0, -3.0), Vector3(3.5, 3.5, -1.5),
			Color.BLACK, Color(4.0, 3.6, 3.0))
	_append_box(positions, albedos, emissives,
			Vector3(-4.0, 0.0, -2.0), Vector3(-2.0, 2.5, 0.0),
			Color(0.25, 0.5, 0.8), Color.BLACK)
	_effect.set_gi_mesh(positions, albedos, emissives, true)


func _append_box(positions: PackedVector3Array, albedos: PackedColorArray,
		emissives: PackedColorArray, box_min: Vector3, box_max: Vector3,
		albedo: Color, emissive: Color) -> void:
	var c: Array[Vector3] = [
		Vector3(box_min.x, box_min.y, box_min.z),
		Vector3(box_max.x, box_min.y, box_min.z),
		Vector3(box_max.x, box_max.y, box_min.z),
		Vector3(box_min.x, box_max.y, box_min.z),
		Vector3(box_min.x, box_min.y, box_max.z),
		Vector3(box_max.x, box_min.y, box_max.z),
		Vector3(box_max.x, box_max.y, box_max.z),
		Vector3(box_min.x, box_max.y, box_max.z),
	]
	# Quads wound counter-clockwise seen from outside.
	var quads: Array = [
		[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4],
		[3, 7, 6, 2], [0, 4, 7, 3], [1, 2, 6, 5],
	]
	for quad in quads:
		for index in [quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]:
			positions.append(c[index])
		albedos.append(albedo)
		albedos.append(albedo)
		emissives.append(emissive)
		emissives.append(emissive)


func _exit_tree() -> void:
	if _effect != null:
		_effect.shutdown()


## Self-test (TORK_GPU_SELFTEST=1, used by the gpu-shaders CI
## lavapipe job): after 30 frames, read the GI texture back and
## print its statistics so CI can assert the cascade/SSGI passes
## produced light, not just dispatched without errors.
func _report_gi() -> void:
	var stats: Dictionary = _effect.get_gi_stats()
	var gi: Dictionary = _effect.debug_read_gi_texture()
	print("GI_SELFTEST triangles=%d bricks=%d levels=%d probes=%d rays=%d mean=%f max=%f nonzero=%f" % [
		stats["triangles"], stats["allocated_bricks"], stats["levels"],
		stats["probes"], stats["rays"], gi["mean"], gi["max"],
		gi["nonzero_fraction"]])
## Brixel phase of the self-test: after the tier switch, read
## the GI texture back and print statistics so CI can assert
## the two-level radiance-cache passes produced light (screen
## probes ran, caches filled), not just dispatched.
func _report_brixel() -> void:
	var stats: Dictionary = _effect.get_gi_stats()
	var gi: Dictionary = _effect.debug_read_gi_texture()
	print("BRIXEL_SELFTEST triangles=%d bricks=%d probes=%d frame=%d mean=%f max=%f nonzero=%f" % [
			stats["triangles"], stats["allocated_bricks"],
			stats["screen_probes"], stats["brixel_frame"],
			gi["mean"], gi["max"], gi["nonzero_fraction"]])
	# Foliage/Hi-Z/particle/deform passes: readback statistics so
	# CI can assert each pass produced plausible data (bend field
	# displaced by the circling interactor, particles alive after
	# respawn, Hi-Z pyramid built to a sane coarsest depth, the
	# queued deform stamp depressed + darkened the field), not
	# merely dispatched without errors.
	var sim: Dictionary = _effect.debug_read_sim_stats()
	print("SIM_SELFTEST hiz_levels=%d hiz_coarsest=%f hiz_level0_max=%f bend_max=%f bend_nonzero=%f particle_alive=%f particle_life=%f deform_min=%f deform_darken=%f particle_min_y=%f" % [
			sim["hiz_levels"], sim["hiz_coarsest"], sim["hiz_level0_max"],
			sim["bend_max_displacement"], sim["bend_nonzero_fraction"],
			sim["particle_alive_fraction"], sim["particle_mean_life"],
			sim["deform_min_height"], sim["deform_max_darken"],
			sim["particle_min_y"]])
	# Hillaire LUTs built by the harness dispatch (sun/parameter
	# change only): readback texels vs the CPU fixture.
	var atmo: Dictionary = _effect.debug_read_atmosphere_stats()
	var trans_zenith: Vector3 = atmo["trans_zenith"]
	var sky_zenith: Vector3 = atmo["sky_zenith"]
	print("ATMO_SELFTEST builds=%d trans_zenith=%f,%f,%f sky_zenith=%f,%f,%f sky_mean=%f" % [
			atmo["builds"], trans_zenith.x, trans_zenith.y, trans_zenith.z,
			sky_zenith.x, sky_zenith.y, sky_zenith.z, atmo["sky_mean"]])
	# Chunk-3 wiring (PSO cache, texture streaming, VAT/impostor
	# baking, mip feedback): dispatch + readback assertions.
	var rd := RenderingServer.get_rendering_device()
	if rd != null:
		var selftest := preload("res://tork_gpu_selftest.gd")
		var report: Dictionary = selftest.run(rd)
		print("INSTANCING_SELFTEST ok=%s visible=%d" % [
				str(report.get("instancing_ok", false)),
				int(report.get("instancing_visible", -1))])
		var harness_inst: Dictionary = _effect.debug_read_instancing()
		print("HARNESS_INSTANCING visible=%d overflow=%d stats=%s" % [
				int(harness_inst.get("visible_count", -1)),
				int(harness_inst.get("overflow", -1)),
				str(harness_inst.get("stats", {}))])
		print("CHUNK3_SELFTEST ok=%s failures=%s pso_hits=%d "
				% [str(report["ok"]), str(report["failures"]),
				int(report.get("pso_hits", 0))]
				+ "impostor_covered=%d" % int(report.get("impostor_covered", 0)))
		# Chunk-2 wiring (unified SoA particles + collision,
		# Hillaire LUT dispatch) is asserted inside the same
		# self-test run; surface it under its own line so CI
		# can fail on it independently.
		print("CHUNK2_SELFTEST ok=%s failures=%s" % [
				str(report["ok"]), str(report["failures"])])
