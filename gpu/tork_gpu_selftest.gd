class_name TorkGpuSelftest
extends RefCounted
## Lavapipe/CI self-test for the GPU wiring: PSO cache,
## texture streaming, VAT bake/deform, impostor bake, mip
## feedback and GPU instance culling (frustum + Hi-Z +
## indirect compaction, asserted against the tork_hiz CPU
## reference scene), each dispatched on the real RenderingDevice and
## read back with value assertions — dispatching without error
## is not proof the wiring produced the right data.
##
## Run on the render thread. Returns a report dictionary;
## `ok` is true only when every assertion held. This proves
## wiring + data correctness on whatever Vulkan device runs it
## (Mesa lavapipe in CI = CPU Vulkan); it is not a real-GPU
## visual or performance proof.

const PsoRd := preload("res://tork_pso_rd.gd")
const TexStreamRd := preload("res://tork_texstream_rd.gd")
const VatBakeRd := preload("res://tork_vat_bake_rd.gd")
const InstancingRd := preload("res://tork_instancing_rd.gd")


static func run(rd: RenderingDevice) -> Dictionary:
	var report := {"ok": true, "failures": []}
	_test_pso(rd, report)
	_test_texstream(rd, report)
	_test_vat(rd, report)
	_test_impostor(rd, report)
	_test_instancing(rd, report)
	report["ok"] = (report["failures"] as Array).is_empty()
	return report


static func _check(report: Dictionary, condition: bool, label: String) -> void:
	if not condition:
		report["failures"].append(label)
		push_error("TorkGpuSelftest: FAILED %s" % label)


static func _test_pso(rd: RenderingDevice, report: Dictionary) -> void:
	var pso = PsoRd.new()
	pso.setup(rd, "res://shaders")
	var desc := {"name": "vat_bake", "shader_file": "vat_bake.glsl",
			"defines": {}}
	var first: RID = pso.get_or_compile(desc)
	_check(report, first.is_valid(), "pso compile")
	var second: RID = pso.get_or_compile(desc)
	_check(report, second == first, "pso cache hit same pipeline")
	# Variant defines produce a distinct pipeline.
	var variant := {"name": "vat_bake", "shader_file": "vat_bake.glsl",
			"defines": {"TORK_VARIANT": "1"}}
	var variant_pipeline: RID = pso.get_or_compile(variant)
	_check(report, variant_pipeline.is_valid()
			and variant_pipeline != first, "pso variant distinct")
	# Pre-warm queue + budget: two queued, one slot.
	pso.enqueue_prewarm({"name": "vat_deform",
			"shader_file": "vat_deform.glsl", "defines": {}}, 0)
	pso.enqueue_prewarm({"name": "impostor_bake",
			"shader_file": "impostor_bake.glsl", "defines": {}}, 1)
	var warm: Dictionary = pso.process_prewarm(1, 10000.0)
	_check(report, int(warm["compiled"]) == 1
			and int(warm["remaining"]) == 1, "pso prewarm budget")
	# Manifest round-trip seeds a fresh cache.
	var manifest: Dictionary = pso.manifest()
	var pso2 = PsoRd.new()
	pso2.setup(rd, "res://shaders")
	var seeded: int = pso2.seed_from_manifest(manifest)
	_check(report, seeded >= 3, "pso manifest seed")
	var stats: Dictionary = pso.stats()
	report["pso_hits"] = int(stats["hits"])
	report["pso_compiles"] = int(stats["compiles"])
	pso.shutdown()
	pso2.shutdown()


static func _solid_mip(width: int, height: int, level: int,
		colour: Color) -> PackedByteArray:
	var dims := TexStreamRd.mip_dimensions(width, height, level)
	var data := PackedByteArray()
	data.resize(dims.x * dims.y * 4)
	for i in dims.x * dims.y:
		data[i * 4] = int(colour.r * 255.0)
		data[i * 4 + 1] = int(colour.g * 255.0)
		data[i * 4 + 2] = int(colour.b * 255.0)
		data[i * 4 + 3] = 255
	return data


static func _test_texstream(rd: RenderingDevice, report: Dictionary) -> void:
	# 64x64 texture: mip 0 red, coarser mips green. Anchor
	# (1x1, green) resident at registration; close observation
	# streams finer mips in; resolved texture must turn red.
	var loader := func(id: int, level: int) -> PackedByteArray:
		return _solid_mip(64, 64, level,
				Color.RED if level == 0 else Color.GREEN)
	var stream = TexStreamRd.new()
	stream.setup(rd, loader, 1024 * 1024)
	_check(report, stream.register(1, 64, 64), "texstream register")
	_check(report, stream.best_resident_level(1) == 6,
			"texstream anchor only")
	var resolved_before := rd.texture_get_data(
			stream.resolved_texture(1), 0)
	_check(report, resolved_before[1] > 200 and resolved_before[0] < 55,
			"texstream resolved green from anchor")
	var step: Dictionary = stream.update(
			[{"id": 1, "distance": 1.0, "coverage": 1.0}], 16,
			16 * 1024 * 1024)
	_check(report, int(step["uploaded"]) == 6, "texstream uploads")
	_check(report, stream.best_resident_level(1) == 0,
			"texstream mip0 resident")
	var resolved_after := rd.texture_get_data(
			stream.resolved_texture(1), 0)
	_check(report, resolved_after[0] > 200 and resolved_after[1] < 55,
			"texstream resolved red from mip0")
	# Budget squeeze evicts finer-than-desired first; anchor and
	# resolved survive, texture stays drawable.
	stream.update([{"id": 1, "distance": 10000.0, "coverage": 0.0001}])
	stream.set_budget(64 * 64 * 4 + 4096)
	_check(report, not stream.is_resident(1, 0),
			"texstream evicted mip0")
	_check(report, stream.is_resident(1, 6), "texstream anchor kept")
	report["texstream_resident_bytes"] = stream.resident_bytes()
	# Mip feedback: derivatives of 8 texels/pixel -> level 3.
	var deriv_data := PackedFloat32Array()
	deriv_data.resize(16 * 16 * 4)
	for i in 16 * 16:
		deriv_data[i * 4] = 8.0
		deriv_data[i * 4 + 3] = 8.0
	var deriv_tex := TorkRdCommon.make_texture(rd, 16, 16,
			RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT,
			deriv_data.to_byte_array())
	var histogram: RID = stream.dispatch_feedback(
			deriv_tex, Vector2i(16, 16), 6)
	_check(report, histogram.is_valid(), "feedback dispatch")
	if histogram.is_valid():
		var bins: PackedInt32Array = stream.read_feedback(histogram)
		_check(report, bins[3] == 256,
				"feedback histogram level3=%d" % bins[3])
		_check(report,
				TexStreamRd.feedback_desired_level(bins) == 3,
				"feedback desired level")
		stream.free_feedback(histogram)
	TorkRdCommon.free_rid(rd, deriv_tex)
	stream.shutdown()


static func _test_vat(rd: RenderingDevice, report: Dictionary) -> void:
	var baker = VatBakeRd.new()
	baker.setup(rd)
	# 3 vertices, 2 frames: triangle rising 1 m (matches the
	# Rust bake test fixture).
	var positions := PackedVector3Array([
		Vector3(0, 0, 0), Vector3(1, 0, 0), Vector3(0, 1, 0),
		Vector3(0, 1, 0), Vector3(1, 1, 0), Vector3(0, 2, 0),
	])
	var normals := PackedVector3Array()
	normals.resize(6)
	normals.fill(Vector3(0, 0, 1))
	var bake: Dictionary = baker.bake_vat(positions, 3, 2, normals)
	_check(report, not bake.is_empty(), "vat bake")
	if bake.is_empty():
		baker.shutdown()
		return
	# Read back frame 1 vertex 2: normalised y near the top.
	var texels := rd.texture_get_data(bake["position_texture"], 0)
	var idx := (1 * 3 + 2) * 16
	var ny := texels.decode_float(idx + 4)
	_check(report, ny > 0.95 and ny < 1.0,
			"vat texel normalised y=%f" % ny)
	_check(report, texels.decode_float(idx + 12) == 1.0,
			"vat texel validity")
	# Deform at blend 0.5: vertex 0 midway between frames.
	var buffer: RID = baker.deform(bake, 0, 1, 0.5)
	_check(report, buffer.is_valid(), "vat deform dispatch")
	if buffer.is_valid():
		var data := rd.buffer_get_data(buffer)
		var y := data.decode_float(4)
		_check(report, absf(y - 0.5) < 0.01,
				"vat deform blend y=%f" % y)
		var nz := data.decode_float(16 + 8)
		_check(report, absf(nz - 1.0) < 0.01,
				"vat deform normal z=%f" % nz)
		rd.free_rid(buffer)
	baker.free_bake(bake)
	baker.shutdown()


static func _test_impostor(rd: RenderingDevice, report: Dictionary) -> void:
	var baker = VatBakeRd.new()
	baker.setup(rd)
	# 2x2 red quad facing +z (matches the Rust bake fixture).
	var positions := PackedVector3Array([
		Vector3(-1, -1, 0), Vector3(1, -1, 0), Vector3(1, 1, 0),
		Vector3(-1, -1, 0), Vector3(1, 1, 0), Vector3(-1, 1, 0),
	])
	var normals := PackedVector3Array()
	normals.resize(6)
	normals.fill(Vector3(0, 0, 1))
	var albedos := PackedColorArray([Color.RED, Color.RED])
	var bake: Dictionary = baker.bake_impostor(
			positions, normals, albedos, 4, 4, 16)
	_check(report, not bake.is_empty(), "impostor bake")
	if bake.is_empty():
		baker.shutdown()
		return
	var atlas := rd.texture_get_data(bake["albedo_texture"], 0)
	var covered := 0
	var red_covered := 0
	for i in 64 * 64:
		if atlas[i * 4 + 3] > 0:
			covered += 1
			if atlas[i * 4] > 200:
				red_covered += 1
	_check(report, covered > 200 and covered < 64 * 64,
			"impostor coverage=%d" % covered)
	_check(report, red_covered == covered,
			"impostor albedo red where covered")
	report["impostor_covered"] = covered
	baker.free_bake(bake)
	baker.shutdown()


static func _test_instancing(rd: RenderingDevice, report: Dictionary) -> void:
	var failures_before: int = (report["failures"] as Array).size()
	# Same scene as tork_hiz tests/instance.rs
	# cull_hiz_occludes_behind_wall + frustum/disabled/no-cull:
	# wall at tork depth 0.5, camera near 1 far 11 fov 90.
	var inst = InstancingRd.new()
	inst.setup(rd, "res://shaders")
	var depth_data := PackedFloat32Array()
	depth_data.resize(64 * 64)
	depth_data.fill(0.5) # Godot reverse-Z raw; converts to 0.5
	var depth := TorkRdCommon.make_texture(rd, 64, 64,
			RenderingDevice.DATA_FORMAT_R32_SFLOAT,
			depth_data.to_byte_array())
	_check(report, inst.build_hiz_from_depth(depth, Vector2i(64, 64), true),
			"instancing hiz build")
	var vp := PackedFloat32Array([
		1, 0, 0, 0, 0, 1, 0, 0, 0, 0, -1.1, -1, 0, 0, -1.1, 0])
	var packed := PackedByteArray()
	var scene := [
		# [min, max, flags, id]
		[Vector3(-0.2, -0.2, -2.2), Vector3(0.2, 0.2, -2.0), 0, 1],
		[Vector3(-0.2, -0.2, -2.2), Vector3(0.2, 0.2, -2.0),
				InstancingRd.FLAG_NO_OCCLUSION, 2],
		[Vector3(-0.05, -0.05, -1.15), Vector3(0.05, 0.05, -1.05), 0, 3],
		[Vector3(50, -0.5, -6), Vector3(60, 0.5, -5), 0, 4],
		[Vector3(-0.5, -0.5, -6), Vector3(0.5, 0.5, -5),
				InstancingRd.FLAG_DISABLED, 5],
		[Vector3(500, 0, -6), Vector3(510, 1, -5),
				InstancingRd.FLAG_NO_CULL, 6],
	]
	for entry in scene:
		packed.append_array(InstancingRd.pack_instance(
				entry[0], entry[1], entry[2], 36, int(entry[3]) * 36,
				0, 1, [entry[3], 7, 3, entry[3]]))
	_check(report, inst.upload_instances(packed, scene.size()),
			"instancing upload")
	_check(report, inst.cull(vp, Vector2i(64, 64), 0.0,
			InstancingRd.MODE_FRUSTUM_AND_HIZ), "instancing cull dispatch")
	var out: Dictionary = inst.readback()
	_check(report, out["visible_ids"] == PackedInt32Array([2, 3, 6]),
			"instancing visible ids %s" % str(out["visible_ids"]))
	_check(report, int(out["stats"]["frustum_culled"]) == 1
			and int(out["stats"]["hiz_culled"]) == 1
			and int(out["stats"]["disabled"]) == 1,
			"instancing stats %s" % str(out["stats"]))
	var commands: PackedInt32Array = out["commands"]
	# Slot 0 = id 2: index_count 36, instance_count 1,
	# first_index 72, vertex_offset 0, first_instance 0.
	_check(report, commands.slice(0, 5)
			== PackedInt32Array([36, 1, 72, 0, 0]),
			"instancing command0 %s" % str(commands.slice(0, 5)))
	_check(report, commands[2 * 5 + 4] == 2, "instancing slot2 base")
	# Zeroed tail: slots 3..5 draw nothing.
	var tail_zero := true
	for slot in range(3, 6):
		if commands[slot * 5] != 0 or commands[slot * 5 + 1] != 0:
			tail_zero = false
	_check(report, tail_zero, "instancing tail zeroed")
	report["instancing_visible"] = int(out["visible_count"])

	# Deterministic compaction across workgroups: 1000 instances,
	# every third disabled; visible IDs must be the exact
	# ascending survivor list (scan + scatter order proof).
	var big := PackedByteArray()
	for i in 1000:
		var x := (float(i % 32) - 16.0) * 0.2
		var y := (float(i / 32) - 16.0) * 0.2
		var flags := InstancingRd.FLAG_DISABLED if i % 3 == 0 else 0
		big.append_array(InstancingRd.pack_instance(
				Vector3(x, y, -5.05), Vector3(x + 0.05, y + 0.05, -5.0),
				flags, 12, i * 12, 0, 1, [i, 1, 1, i]))
	_check(report, inst.upload_instances(big, 1000), "instancing big upload")
	_check(report, inst.cull(vp, Vector2i(64, 64), 0.0,
			InstancingRd.MODE_FRUSTUM_ONLY), "instancing big cull")
	out = inst.readback()
	var expected := PackedInt32Array()
	for i in 1000:
		if i % 3 != 0:
			expected.append(i)
	_check(report, out["visible_ids"] == expected,
			"instancing big visible order count=%d" % int(out["visible_count"]))
	_check(report, int(out["stats"]["disabled"]) == 334,
			"instancing big disabled")

	# Dirty-range update: move instance 1 out of the frustum;
	# only its 64-byte record crosses, then it culls away.
	var moved := InstancingRd.pack_instance(
			Vector3(500, 0, -5.05), Vector3(500.05, 0.05, -5.0),
			0, 12, 12, 0, 1, [1, 1, 1, 1])
	for b in 64:
		big[64 + b] = moved[b]
	var bytes: int = inst.update_instances(
			PackedInt32Array([1]), big, 4)
	_check(report, bytes == 64, "instancing dirty bytes=%d" % bytes)
	_check(report, InstancingRd.coalesce_ranges(
			PackedInt32Array([0, 5]), 100, 4)
			== [Vector2i(0, 6)], "instancing coalesce gap merge")
	inst.cull(vp, Vector2i(64, 64), 0.0, InstancingRd.MODE_FRUSTUM_ONLY)
	out = inst.readback()
	_check(report, not (out["visible_ids"] as PackedInt32Array).has(1),
			"instancing dirty move culled")

	# Tier cap: mobile tests at most 65,536; overflow is loud.
	inst.apply_tier("mobile")
	var many := PackedByteArray()
	var record := InstancingRd.pack_instance(
			Vector3(-0.1, -0.1, -5.1), Vector3(0.1, 0.1, -5.0),
			InstancingRd.FLAG_DISABLED, 12, 0, 0, 1, [0, 1, 1, 0])
	for i in 70000:
		many.append_array(record)
	_check(report, inst.upload_instances(many, 70000),
			"instancing tier upload")
	inst.cull(vp, Vector2i(64, 64), 0.0, InstancingRd.MODE_OFF)
	out = inst.readback()
	_check(report, int(out["overflow"]) == 70000 - 65536,
			"instancing tier overflow=%d" % int(out["overflow"]))
	_check(report, int(out["stats"]["disabled"]) == 65536,
			"instancing tier tested cap")
	inst.apply_tier("desktop")
	TorkRdCommon.free_rid(rd, depth)
	inst.shutdown()
	report["instancing_ok"] = \
			(report["failures"] as Array).size() == failures_before
