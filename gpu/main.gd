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
var _impostor_demo_baker = null
var _impostor_demo_bake: Dictionary = {}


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
	if _selftest:
		# Measured-cost run: cycle every GI mode so the
		# timestamp collector summarises all six tiers.
		# Phase schedule lives in _process.
		_effect.measure_gi_cost = true
		_effect.enable_gi_cascade = false
		_effect.enable_ssgi = false
	_effect.enable_postfx = true
	_effect.enable_atmosphere = true
	# MLAB optional tier demo: a translucent stack registered
	# as screen-space fragments over the frame centre. Off in
	# real projects unless the transparent set registers here
	# instead of drawing through sorted alpha.
	_effect.enable_mlab = true
	var mlab_packed := PackedByteArray()
	var mlab_count := 0
	for layer in [[6.0, 0.35, Color(1.0, 0.4, 0.2)],
			[10.0, 0.45, Color(0.2, 0.6, 1.0)],
			[16.0, 0.3, Color(0.3, 1.0, 0.5)]]:
		for y in range(150, 210):
			for x in range(270, 370):
				mlab_packed.append_array(
						_effect.pack_mlab_fragment(x, y,
								layer[0], layer[1], layer[2]))
				mlab_count += 1
	_effect.register_mlab_fragments(mlab_packed, mlab_count)
	_register_gi_mesh()
	_effect.enable_upscale_fsr = true
	if _selftest:
		# Exercise the harness instancing path end to end:
		# registered instances culled against the frame pyramid
		# every frame, read back in the self-test report.
		_effect.enable_instancing = true
		_effect.enable_indirect_draw = true
		var instancing := preload("res://tork_instancing_rd.gd")
		var draw := preload("res://tork_indirect_draw_rd.gd")
		var packed := PackedByteArray()
		var records := PackedByteArray()
		for i in 100:
			var x := -20.0 + float(i % 10) * 4.0
			var z := -20.0 + float(i / 10) * 4.0
			packed.append_array(instancing.pack_instance(
					Vector3(x - 1.0, 0.0, z - 1.0),
					Vector3(x + 1.0, 2.0, z + 1.0),
					0, draw.INDEX_COUNT, 0, 0, 1, [i, 1, 1, i]))
			records.append_array(draw.pack_record(
					Vector3(x, 1.0, z), 1.0,
					Color.from_hsv(float(i) / 100.0, 0.75, 0.95)))
		_effect.register_instances(packed, 100)
		_effect.register_draw_records(records, 100)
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
	if _selftest and _frame == 15:
		# One-record dirty update through the BufferedVRAM
		# consumer: instance 0 lifts and turns white; only its
		# 32 bytes re-upload per slot.
		var draw := preload("res://tork_indirect_draw_rd.gd")
		_effect.update_draw_record(0, draw.pack_record(
				Vector3(-20.0, 3.0, -20.0), 1.0, Color.WHITE))
	if _selftest:
		# GI mode phases, 24 frames each: warmup discard +
		# timestamp harvest lag still leaves >= 15 samples
		# per mode for the measured-cost summary.
		match _frame:
			25: # screen_space -> ssgi
				_effect.enable_ssgi = true
			49: # ssgi -> cascade
				_effect.enable_gi_cascade = true
				_effect.enable_ssgi = false
			73: # cascade -> cascade_ssgi
				_effect.enable_ssgi = true
			96:
				RenderingServer.call_on_render_thread(
						_report_gi)
			97: # cascade_ssgi -> brixel
				_effect.enable_gi_brixel = true
				_effect.enable_gi_cascade = false
				_effect.enable_ssgi = false
			121: # brixel -> brixel_ssgi
				_effect.enable_ssgi = true
			145:
				RenderingServer.call_on_render_thread(
						_report_brixel)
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
	if _impostor_demo_baker != null:
		RenderingServer.call_on_render_thread(
				_free_impostor_demo)


func _free_impostor_demo() -> void:
	if _impostor_demo_baker != null:
		_impostor_demo_baker.free_bake(_impostor_demo_bake)
		_impostor_demo_baker.shutdown()
		_impostor_demo_baker = null
		_impostor_demo_bake = {}


## Self-test (TORK_GPU_SELFTEST=1, used by the gpu-shaders CI
## lavapipe job): after the cascade+SSGI phase, read the GI
## texture back and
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
	var mlab: Dictionary = _effect.get_mlab_stats()
	print("MLAB_HARNESS fragments=%d overflow=%d dispatches=%d composites=%d" % [
			mlab["fragments"], mlab["overflow"],
			mlab["dispatches"], atmo["composites"]])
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
		var indirect: Dictionary = _effect.get_indirect_draw_stats()
		print("HARNESS_INDIRECT_DRAW draws=%d commands=%d "
				% [int(indirect.get("draws", 0)),
						int(indirect.get("last_commands", 0))]
				+ "slot_busy_skips=%d vram_uploaded=%d"
				% [int(indirect.get("slot_busy_skips", -1)),
						int(indirect.get("vram", {}).get(
								"uploaded_bytes", -1))])
		print("VRAM_INDIRECT_SELFTEST ok=%s red_px=%d magenta_px=%d "
				% [str(report.get("vram_indirect_ok", false)),
						int(report.get("indirect_red_px", -1)),
						int(report.get("indirect_magenta_px", -1))]
				+ "vram_uploaded=%d slot_busy=%d"
				% [int(report.get("vram_upload_bytes", -1)),
						int(report.get("vram_slot_busy", -1))])
		print("TERRAIN_SELFTEST ok=%s px=%d changed_px=%d "
				% [str(report.get("terrain_ok", false)),
						int(report.get("terrain_px", -1)),
						int(report.get("terrain_changed_px", -1))]
				+ "dirty_bytes=%d" % int(report.get(
						"terrain_dirty_bytes", -1)))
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
		# Chunk-D wiring (atmosphere frame composite chain +
		# MLAB GPU pass vs CPU fixture / sorted A/B) asserted
		# inside the same self-test run.
		print("CHUNK_D_SELFTEST ok=%s atmo_composite=%s mlab=%s mlab_sorted_diff=%f failures=%s" % [
				str(report["ok"]),
				str(report.get("atmo_composite_ok", false)),
				str(report.get("mlab_ok", false)),
				float(report.get("mlab_max_sorted_diff", -1.0)),
				str(report["failures"])])
		print("IMPOSTOR_SUBMIT_SELFTEST instances=%d draw_calls=%d"
				% [int(report.get(
					"impostor_submit_instances", -1)),
				int(report.get(
					"impostor_submit_draw_calls", -1))])
	# Measured GI cost: one line per mode plus the JSON
	# document the Rust calibration layer parses. Provenance
	# comes from the adapter name (lavapipe in CI), never
	# claimed as real-GPU performance.
	var cost: Dictionary = _effect.get_gi_cost_report()
	var modes: Dictionary = cost["modes"]
	for mode in ["screen_space", "ssgi", "cascade", "brixel",
			"cascade_ssgi", "brixel_ssgi"]:
		var summary: Dictionary = modes.get(mode, {})
		print("GI_COST mode=%s samples=%d median_ms=%f p95_ms=%f min_ms=%f max_ms=%f provenance=%s adapter=%s"
				% [mode, int(summary.get("samples", 0)),
				float(summary.get("median_ms", -1.0)),
				float(summary.get("p95_ms", -1.0)),
				float(summary.get("min_ms", -1.0)),
				float(summary.get("max_ms", -1.0)),
				String(cost["provenance"]),
				String(cost["adapter"])])
	print("GI_COST_JSON " + _effect.gi_cost_json())
	_queue_impostor_demo()


## Far-impostor submission demo (self-test): bake a tree
## impostor atlas on the render thread, cut a ring of far
## trees through the submission path, and add the instanced
## batch to the scene so the billboard shader draws it for
## the remaining frames. Shader/draw errors surface in the
## CI log; the cut itself is asserted in the self-test.
func _queue_impostor_demo() -> void:
	RenderingServer.call_on_render_thread(
			_build_impostor_demo)


func _build_impostor_demo() -> void:
	var rd := RenderingServer.get_rendering_device()
	if rd == null:
		return
	var baker = preload("res://tork_vat_bake_rd.gd").new()
	baker.setup(rd)
	# Cone canopy + trunk box as triangle soup.
	var positions := PackedVector3Array()
	var albedos := PackedColorArray()
	var segments := 12
	for i in segments:
		var a0 := TAU * float(i) / float(segments)
		var a1 := TAU * float(i + 1) / float(segments)
		var base0 := Vector3(cos(a0) * 2.2, 1.5, sin(a0) * 2.2)
		var base1 := Vector3(cos(a1) * 2.2, 1.5, sin(a1) * 2.2)
		positions.append_array(PackedVector3Array(
				[base0, base1, Vector3(0, 7, 0)]))
		albedos.append(Color(0.15, 0.45, 0.18))
	for quad in [[Vector3(-0.3, 0, -0.3), Vector3(0.3, 0, -0.3),
			Vector3(0.3, 1.8, -0.3), Vector3(-0.3, 1.8, -0.3)],
			[Vector3(0.3, 0, 0.3), Vector3(-0.3, 0, 0.3),
			Vector3(-0.3, 1.8, 0.3), Vector3(0.3, 1.8, 0.3)]]:
		positions.append_array(PackedVector3Array(
				[quad[0], quad[1], quad[2],
				quad[0], quad[2], quad[3]]))
		albedos.append(Color(0.35, 0.22, 0.12))
		albedos.append(Color(0.35, 0.22, 0.12))
	var bake: Dictionary = baker.bake_impostor(positions,
			PackedVector3Array(), albedos, 8, 8, 64)
	if bake.is_empty():
		baker.shutdown()
		return
	var submitter = preload(
			"res://tork_impostor_submit.gd").new()
	var objects: Array = []
	for i in 24:
		var angle := TAU * float(i) / 24.0
		var ring := 95.0 + float(i % 4) * 18.0
		objects.append({
			"id": 100 + i, "atlas_id": 1,
			"kind": "vegetation",
			"position": Vector3(cos(angle) * ring, 0,
					sin(angle) * ring),
			"scale": 1.0,
			"center": bake["center"],
			"radius_m": float(bake["radius"]),
			"geometric_error_m": 0.15,
			"cluster_error_m": 0.05,
			"has_cluster_lod": true,
			"cols": 8, "rows": 8,
			"alpha_threshold": 0.5,
		})
	var submission: Dictionary = submitter.build(objects, {
		"position": Vector3(0, 14, 22),
		"viewport_height_px": 360,
		"fov_y_rad": deg_to_rad(60.0),
	})
	var stats: Dictionary = submission.get("stats", {})
	print("IMPOSTOR_DEMO instances=%d draw_calls=%d culled=%d"
			% [int(stats.get("impostor_instances", -1)),
			int(stats.get("draw_calls", -1)),
			int(stats.get("culled", -1))])
	if not submission.get("batches", []).is_empty():
		var node := submitter.create_batch_node(
				submission["batches"][0], bake)
		if node != null:
			call_deferred("add_child", node)
	# Atlas textures stay alive for the batch node; freed
	# with the scene in _exit_tree.
	_impostor_demo_baker = baker
	_impostor_demo_bake = bake
