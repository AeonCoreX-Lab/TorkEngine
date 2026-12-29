class_name TorkGpuSelftest
extends RefCounted
## Lavapipe/CI self-test for the GPU wiring: PSO cache,
## texture streaming, VAT bake/deform, impostor bake, mip
## feedback and GPU instance culling (frustum + Hi-Z +
## indirect compaction, asserted against the tork_hiz CPU
## reference scene), each dispatched on the real RenderingDevice and
## read back with value assertions — dispatching without error
## is not proof the wiring produced the right data.
## feedback, the unified SoA particle step (collision +
## full forces + respawn) and the Hillaire atmosphere LUT
## builds + apply, each dispatched on the real
## RenderingDevice and read back with numeric assertions
## against the Rust CPU references (fixture values locked in
## modules/tork_particle/tests/gpu_parity.rs and
## modules/tork_postfx/tests/atmosphere_gpu_parity.rs) —
## dispatching without error is not proof the wiring
## produced the right data.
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
const VramRd := preload("res://tork_vram_rd.gd")
const IndirectDrawRd := preload("res://tork_indirect_draw_rd.gd")
const ImpostorSubmit := preload("res://tork_impostor_submit.gd")
const GiCost := preload("res://tork_gi_cost.gd")
const TerrainRd := preload("res://tork_terrain_rd.gd")


static func run(rd: RenderingDevice) -> Dictionary:
	var report := {"ok": true, "failures": []}
	_test_pso(rd, report)
	_test_texstream(rd, report)
	_test_vat(rd, report)
	_test_impostor(rd, report)
	_test_gi_cost(report)
	_test_instancing(rd, report)
	_test_particle_soa(rd, report)
	_test_atmosphere(rd, report)
	_test_frame_composite(rd, report)
	_test_mlab(rd, report)
	_test_vram_indirect_draw(rd, report)
	_test_terrain_upload(rd, report)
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
	# Submission: bake -> LOD cut -> instanced batches -> node.
	# Near object stays full/cluster, two far objects on two
	# atlases become impostor instances, tiny far object culls.
	var submitter = ImpostorSubmit.new()
	var objects: Array = []
	for spec in [[1, 10, Vector3(0, 0, -10)],
			[2, 10, Vector3(0, 0, -200)],
			[3, 11, Vector3(30, 0, -200)],
			[4, 11, Vector3(0, 0, -5000)]]:
		objects.append({
			"id": spec[0], "atlas_id": spec[1],
			"kind": "vegetation", "position": spec[2],
			"scale": 1.0, "center": Vector3(0, 2, 0),
			"radius_m": 2.0, "geometric_error_m": 0.05,
			"cluster_error_m": 0.01, "has_cluster_lod": true,
			"cols": 4, "rows": 4, "alpha_threshold": 0.5,
		})
	var submission: Dictionary = submitter.build(objects, {
		"position": Vector3(0, 2, 0),
		"viewport_height_px": 1080,
		"fov_y_rad": PI / 3.0,
	})
	_check(report, bool(submission["ok"]),
			"impostor submission build")
	var stats: Dictionary = submission["stats"]
	_check(report, int(stats["impostor_instances"]) == 2
			and int(stats["draw_calls"]) == 2
			and int(stats["culled"]) == 1,
			"impostor submission cut stats=%s" % str(stats))
	report["impostor_submit_instances"] = \
			int(stats["impostor_instances"])
	report["impostor_submit_draw_calls"] = \
			int(stats["draw_calls"])
	# Tile selection mirror: camera +Z of the object selects
	# the same tile the Rust contract selects for +Z.
	var tile: Dictionary = ImpostorSubmit.select_tile(
			Vector3(0, 0, 1), 4, 4)
	_check(report, int(tile["col"]) == 2
			and int(tile["row"]) == 3,
			"impostor tile mirror col=%d row=%d"
			% [tile["col"], tile["row"]])
	var node := submitter.create_batch_node(
			submission["batches"][0], bake)
	_check(report, node != null, "impostor batch node")
	if node != null:
		_check(report, node.multimesh.instance_count == 1,
				"impostor multimesh instance count")
		var transform := node.multimesh.get_instance_transform(0)
		_check(report, transform.origin.distance_to(
				Vector3(0, 2, -200)) < 0.01,
				"impostor instance origin %s"
				% str(transform.origin))
		var custom := node.multimesh.get_instance_custom_data(0)
		_check(report, absf(custom.b - custom.r - 0.25) < 0.001
				and absf(custom.a - custom.g - 0.25) < 0.001,
				"impostor instance uv rect %s" % str(custom))
		node.free()
	baker.free_bake(bake)
	baker.shutdown()


## Measured-cost collector contract: warmup discard, robust
## summary, provenance labelling, timestamp parsing. The
## harness dispatch itself is asserted from the GI_COST log
## lines in CI; this locks the arithmetic.
static func _test_gi_cost(report: Dictionary) -> void:
	var collector = GiCost.new()
	collector.warmup_per_mode = 3
	for i in 23:
		collector.record("ssgi", 1.0 + float(i % 5) * 0.1, 0.05)
	collector.record("ssgi", NAN, 0.05)
	var summary: Dictionary = collector.summary("ssgi")
	_check(report, int(summary["samples"]) == 20
			and collector.warmup_discarded == 3
			and collector.rejected_samples == 1,
			"gi cost warmup/reject samples=%s"
			% str(summary.get("samples", -1)))
	_check(report, float(summary["median_ms"]) > 1.0
			and float(summary["p95_ms"])
				>= float(summary["median_ms"]),
			"gi cost median/p95")
	report["gi_cost_median_ms"] = float(summary["median_ms"])
	_check(report, GiCost.provenance_for_adapter(
			"llvmpipe (LLVM 18)") == "lavapipe_ci"
			and GiCost.provenance_for_adapter(
				"Some Real GPU") == "real_gpu",
			"gi cost provenance labels")
	var parsed: Dictionary = GiCost.parse_timestamps(
			["Frame Begin", "tork_gi_begin", "tork_gi_end"],
			[0, 1000000, 3500000], [0, 1000, 1400])
	_check(report, absf(float(parsed["gpu_ms"]) - 2.5) < 0.001
			and absf(float(parsed["cpu_ms"]) - 0.4) < 0.001,
			"gi cost timestamp parse %s" % str(parsed))
	_check(report, GiCost.mode_name(true, true, true, true)
			== "brixel_ssgi"
			and GiCost.mode_name(true, false, false, false)
			== "screen_space",
			"gi cost mode names")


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
static func _close(report: Dictionary, actual: float, expected: float,
		tol: float, label: String) -> void:
	_check(report, absf(actual - expected) <= tol,
			"%s actual=%f expected=%f" % [label, actual, expected])


static func _buf_vec4(data: PackedByteArray, index: int) -> Vector4:
	return Vector4(data.decode_float(index * 16),
			data.decode_float(index * 16 + 4),
			data.decode_float(index * 16 + 8),
			data.decode_float(index * 16 + 12))


## 208-byte particle uniform block (descriptor::pack_uniforms)
## for the parity fixture: emitter (0,0.5,0) up, speed 2.2,
## spread 0.35, lifetime 3.5 jitter 0.4, start size 0.2,
## seed 42, capacity 4, 3 colliders, size curve constant 1,
## alpha fade-in-out.
static func _particle_uniforms(dt: float, time: float, gravity: Vector3,
		drag: float, wind: Vector3, curl_strength: float,
		attractor_on: bool, respawn: bool) -> PackedByteArray:
	return PackedFloat32Array([
		0.0, 0.5, 0.0, 0.0,
		0.0, 1.0, 0.0, 2.2,
		gravity.x, gravity.y, gravity.z, drag,
		wind.x, wind.y, wind.z, curl_strength,
		0.0, 4.0, 0.0, 2.0 if attractor_on else 0.0,
		3.5, 0.4, 0.2, 0.35,
		dt, time, 42.0, 4.0,
		0.5, 1.0 if attractor_on else 0.0, 42.0, 0.0,
		0.0, 0.33, 0.66, 1.0,
		1.0, 1.0, 1.0, 1.0,
		0.0, 0.2, 0.7, 1.0,
		0.0, 1.0, 1.0, 0.0,
		0.5, 3.0, 1.0 if respawn else 0.0, 0.0,
	]).to_byte_array()


## Unified SoA particle step vs the Rust fixture: A) force-free
## ground/sphere bounce + kill plane, B) full forces (gravity,
## drag, wind, curl, attractor) on the free particle,
## C) hash respawn of the killed slot.
static func _test_particle_soa(rd: RenderingDevice, report: Dictionary) -> void:
	var shader := TorkRdCommon.compile_compute(rd,
			"res://shaders/particle_integrate.glsl")
	_check(report, shader.is_valid(), "particle shader compile")
	if not shader.is_valid():
		return
	var pipeline := rd.compute_pipeline_create(shader)
	var pos_data := PackedFloat32Array([
		0.0, 0.11, 0.0, 0.2, 1.13, 2.0, 0.0, 0.2,
		0.3, 2.7, 1.1, 0.2, -1.85, 3.0, 0.0, 0.2])
	var vel_data := PackedFloat32Array([
		2.0, -4.0, 0.0, 0.0, -4.0, 0.0, 0.0, 0.0,
		0.5, 0.0, -0.25, 0.0, -10.0, 0.0, 0.0, 0.0])
	var meta_data := PackedFloat32Array([
		10.0, 0.0, 0.25, 0.0, 10.0, 0.0, 0.5, 0.0,
		10.0, 0.0, 0.75, 0.0, 10.0, 0.0, 0.125, 0.0])
	var collider_data := PackedFloat32Array([
		0.0, 0.0, 0.5, 0.25, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0,
		1.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
		0.0, 2.0, 0.0, 0.0, 1.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0])
	var pos_buf := rd.storage_buffer_create(64, pos_data.to_byte_array())
	var vel_buf := rd.storage_buffer_create(64, vel_data.to_byte_array())
	var meta_buf := rd.storage_buffer_create(64, meta_data.to_byte_array())
	var bend_buf := rd.storage_buffer_create(16)
	var collider_buf := rd.storage_buffer_create(144,
			collider_data.to_byte_array())
	var uniform_buf := rd.uniform_buffer_create(208)
	var uniform_set := rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, pos_buf),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, vel_buf),
		TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, meta_buf),
		TorkRdCommon.uniform(3, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, bend_buf),
		TorkRdCommon.uniform(4, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, collider_buf),
		TorkRdCommon.uniform(5, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, uniform_buf),
	], shader, 0)
	_check(report, uniform_set.is_valid(), "particle uniform set")
	var push := PackedFloat32Array([1.0, 1.0, 0.0, 0.0, 1.0, 3.0]).to_byte_array()
	var dispatch := func(uniforms: PackedByteArray) -> void:
		rd.buffer_update(uniform_buf, 0, 208, uniforms)
		TorkRdCommon.dispatch(rd, pipeline, uniform_set,
				Vector3i(1, 1, 1), push, true)
	# A) force-free collision step.
	dispatch.call(_particle_uniforms(0.01, 0.0, Vector3.ZERO, 0.0,
			Vector3.ZERO, 0.0, false, false))
	var pos := rd.buffer_get_data(pos_buf)
	var vel := rd.buffer_get_data(vel_buf)
	var meta := rd.buffer_get_data(meta_buf)
	_close(report, _buf_vec4(pos, 0).x, 0.005, 0.0002, "particle ground x")
	_close(report, _buf_vec4(pos, 0).y, 0.1, 0.0002, "particle ground y")
	_close(report, _buf_vec4(vel, 0).x, 0.5, 0.0002, "particle ground vx friction")
	_close(report, _buf_vec4(vel, 0).y, 2.0, 0.0002, "particle ground vy restitution")
	_close(report, _buf_vec4(pos, 1).x, 1.1, 0.0002, "particle sphere x")
	_close(report, _buf_vec4(vel, 1).x, 4.0, 0.0002, "particle sphere vx elastic")
	_close(report, _buf_vec4(pos, 2).x, 0.305, 0.0002, "particle free x")
	_close(report, _buf_vec4(meta, 2).y, 0.005, 0.0002, "particle alpha curve")
	_check(report, _buf_vec4(meta, 3).y == 0.0
			and _buf_vec4(vel, 3).w >= 10.0, "particle kill plane dead")
	# B) full forces.
	dispatch.call(_particle_uniforms(1.0 / 60.0, 0.0,
			Vector3(0.0, -9.8, 0.0), 0.1, Vector3(1.0, 0.0, 0.5),
			3.0, true, false))
	pos = rd.buffer_get_data(pos_buf)
	vel = rd.buffer_get_data(vel_buf)
	var b_pos := _buf_vec4(pos, 2)
	var b_vel := _buf_vec4(vel, 2)
	_close(report, b_pos.x, 0.3136194, 0.0005, "particle forces pos x")
	_close(report, b_pos.y, 2.6965263, 0.0005, "particle forces pos y")
	_close(report, b_pos.z, 1.0936271, 0.0005, "particle forces pos z")
	_close(report, b_vel.x, 0.51716375, 0.0005, "particle forces vel x")
	_close(report, b_vel.y, -0.20841946, 0.0005, "particle forces vel y")
	_close(report, b_vel.z, -0.23237064, 0.0005, "particle forces vel z")
	report["particle_b_pos"] = b_pos
	# C) respawn the killed slot.
	dispatch.call(_particle_uniforms(0.016, 1.0, Vector3.ZERO, 0.0,
			Vector3.ZERO, 0.0, false, true))
	pos = rd.buffer_get_data(pos_buf)
	vel = rd.buffer_get_data(vel_buf)
	meta = rd.buffer_get_data(meta_buf)
	var c_pos := _buf_vec4(pos, 3)
	var c_vel := _buf_vec4(vel, 3)
	var c_meta := _buf_vec4(meta, 3)
	_close(report, c_pos.x, 0.0, 0.0002, "particle respawn x")
	_close(report, c_pos.y, 0.5, 0.0002, "particle respawn y")
	_close(report, c_vel.x, -0.31750578, 0.0005, "particle respawn vx")
	_close(report, c_vel.y, 2.4215093, 0.0005, "particle respawn vy")
	_close(report, c_vel.z, -0.651888, 0.0005, "particle respawn vz")
	_close(report, c_meta.x, 4.5770626, 0.0005, "particle respawn lifetime")
	_close(report, c_meta.z, 0.814048, 0.0005, "particle respawn seed")
	for rid in [uniform_set, pos_buf, vel_buf, meta_buf, bend_buf,
			collider_buf, uniform_buf, pipeline, shader]:
		TorkRdCommon.free_rid(rd, rid)


static func _atmo_push(size: Vector2i, mode: float, forward: Vector3,
		up: Vector3) -> PackedByteArray:
	# Sun elevation 60 degrees azimuth 0, altitude 0, intensity 10.
	return PackedFloat32Array([
		float(size.x), float(size.y), mode, 0.0,
		0.0, 0.86602545, 0.5, 10.0,
		0.0, 0.0, 0.0, 0.0,
		1.0, 0.0, 0.0, 0.7673,
		up.x, up.y, up.z, 1.0,
		forward.x, forward.y, forward.z, 0.0,
	]).to_byte_array()


static func _texel_half(data: PackedByteArray, width: int,
		x: int, y: int) -> Vector3:
	var idx := (y * width + x) * 8
	return Vector3(data.decode_half(idx), data.decode_half(idx + 2),
			data.decode_half(idx + 4))


## Hillaire LUT builds (transmittance -> multi-scatter ->
## sky-view) + apply, vs the Rust fixture texels.
static func _test_atmosphere(rd: RenderingDevice, report: Dictionary) -> void:
	var shader := TorkRdCommon.compile_compute(rd,
			"res://shaders/atmosphere_sky.glsl")
	_check(report, shader.is_valid(), "atmosphere shader compile")
	if not shader.is_valid():
		return
	var pipeline := rd.compute_pipeline_create(shader)
	var half := RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT
	var dummy := TorkRdCommon.make_texture(rd, 1, 1, half)
	var trans := TorkRdCommon.make_texture(rd, 128, 32, half)
	var multi := TorkRdCommon.make_texture(rd, 16, 16, half)
	var sky := TorkRdCommon.make_texture(rd, 96, 48, half)
	var builds := [
		[0.0, Vector2i(128, 32), trans],
		[3.0, Vector2i(16, 16), multi],
		[1.0, Vector2i(96, 48), sky],
	]
	for build in builds:
		var mode: float = build[0]
		var size: Vector2i = build[1]
		var target: RID = build[2]
		var uniform_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, dummy),
			TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 1.0 else sky),
			TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, dummy),
			TorkRdCommon.uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, target),
			TorkRdCommon.uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 0.0 else trans),
			TorkRdCommon.uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 3.0 else multi),
		], shader, 0)
		_check(report, uniform_set.is_valid(),
				"atmosphere uniform set mode %f" % mode)
		TorkRdCommon.dispatch(rd, pipeline, uniform_set,
				TorkRdCommon.groups_for(Vector3i(size.x, size.y, 1),
						Vector3i(8, 8, 1)),
				_atmo_push(size, mode, Vector3(0, 0, -1), Vector3.UP), true)
		rd.free_rid(uniform_set)
	var trans_data := rd.texture_get_data(trans, 0)
	var zenith := _texel_half(trans_data, 128, 127, 0)
	_close(report, zenith.x, 0.9517961, 0.003, "atmo trans zenith r")
	_close(report, zenith.y, 0.8875572, 0.003, "atmo trans zenith g")
	_close(report, zenith.z, 0.801568, 0.003, "atmo trans zenith b")
	var horizon := _texel_half(trans_data, 128, 64, 0)
	_close(report, horizon.x, 0.25999326, 0.003, "atmo trans horizon r")
	_close(report, horizon.y, 0.045278605, 0.003, "atmo trans horizon g")
	_close(report, horizon.z, 0.0013354972, 0.002, "atmo trans horizon b")
	var below := _texel_half(trans_data, 128, 0, 0)
	_check(report, below.length() < 0.001, "atmo trans below horizon zero")
	var multi_data := rd.texture_get_data(multi, 0)
	var ms_day := _texel_half(multi_data, 16, 14, 0)
	_close(report, ms_day.x, 0.43619087, 0.005, "atmo ms day r")
	_close(report, ms_day.y, 0.4905972, 0.005, "atmo ms day g")
	_close(report, ms_day.z, 0.5930531, 0.005, "atmo ms day b")
	var sky_data := rd.texture_get_data(sky, 0)
	var sky_zenith := _texel_half(sky_data, 96, 0, 47)
	_close(report, sky_zenith.x, 0.07878821, 0.005, "atmo sky zenith r")
	_close(report, sky_zenith.y, 0.1609063, 0.005, "atmo sky zenith g")
	_close(report, sky_zenith.z, 0.35576013, 0.005, "atmo sky zenith b")
	var sky_horizon := _texel_half(sky_data, 96, 0, 24)
	_close(report, sky_horizon.x, 0.9040388, 0.01, "atmo sky horizon r")
	_close(report, sky_horizon.z, 1.1559962, 0.01, "atmo sky horizon b")
	report["atmo_sky_zenith"] = sky_zenith
	# Apply: 1x1 sky (depth 0, forward zenith) and 1x1 aerial
	# (depth 10 km, forward horizontal toward sun azimuth,
	# scene grey 0.5).
	var scene_data := PackedByteArray()
	scene_data.resize(8)
	scene_data.encode_half(0, 0.5)
	scene_data.encode_half(2, 0.5)
	scene_data.encode_half(4, 0.5)
	scene_data.encode_half(6, 1.0)
	var scene := TorkRdCommon.make_texture(rd, 1, 1, half, scene_data)
	var work := TorkRdCommon.make_texture(rd, 1, 1, half)
	var apply_cases := [
		[0.0, Vector3.UP, Vector3(0, 0, -1),
				Vector3(0.07878821, 0.1609063, 0.35576013), "sky"],
		[10.0, Vector3(0, 0, 1), Vector3.UP,
				Vector3(0.5464244, 0.59296906, 0.70367634), "aerial"],
	]
	for apply_case in apply_cases:
		var depth_data := PackedFloat32Array([apply_case[0]]).to_byte_array()
		var depth := TorkRdCommon.make_texture(rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT, depth_data)
		var uniform_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, scene),
			TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, sky),
			TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
			TorkRdCommon.uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, work),
			TorkRdCommon.uniform(4, RenderingDevice.UNIFORM_TYPE_TEXTURE, trans),
			TorkRdCommon.uniform(5, RenderingDevice.UNIFORM_TYPE_TEXTURE, multi),
		], shader, 0)
		TorkRdCommon.dispatch(rd, pipeline, uniform_set, Vector3i.ONE,
				_atmo_push(Vector2i.ONE, 2.0, apply_case[1], apply_case[2]),
				true)
		rd.free_rid(uniform_set)
		rd.free_rid(depth)
		var colour := _texel_half(rd.texture_get_data(work, 0), 1, 0, 0)
		var expected: Vector3 = apply_case[3]
		_close(report, colour.x, expected.x, 0.01,
				"atmo apply %s r" % apply_case[4])
		_close(report, colour.y, expected.y, 0.01,
				"atmo apply %s g" % apply_case[4])
		_close(report, colour.z, expected.z, 0.01,
				"atmo apply %s b" % apply_case[4])
	for rid in [dummy, trans, multi, sky, scene, work, pipeline, shader]:
		TorkRdCommon.free_rid(rd, rid)


## Atmosphere frame compositing chain: linear_depth
## conversion (reverse-Z raw -> ray km, sky sentinel,
## off-axis ray factor) feeding the apply mode, asserted
## against the Rust fixture colours. This is the exact
## dispatch sequence the harness runs per frame.
static func _test_frame_composite(rd: RenderingDevice,
		report: Dictionary) -> void:
	var failures_before: int = (report["failures"] as Array).size()
	var atmo_shader := TorkRdCommon.compile_compute(rd,
			"res://shaders/atmosphere_sky.glsl")
	var linear_shader := TorkRdCommon.compile_compute(rd,
			"res://shaders/linear_depth.glsl")
	_check(report, atmo_shader.is_valid()
			and linear_shader.is_valid(),
			"frame composite shader compile")
	if not (atmo_shader.is_valid() and linear_shader.is_valid()):
		return
	var atmo_pipeline := rd.compute_pipeline_create(atmo_shader)
	var linear_pipeline := rd.compute_pipeline_create(linear_shader)
	var half := RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT
	var dummy := TorkRdCommon.make_texture(rd, 1, 1, half)
	var trans := TorkRdCommon.make_texture(rd, 128, 32, half)
	var multi := TorkRdCommon.make_texture(rd, 16, 16, half)
	var sky := TorkRdCommon.make_texture(rd, 96, 48, half)
	for build in [[0.0, Vector2i(128, 32), trans],
			[3.0, Vector2i(16, 16), multi],
			[1.0, Vector2i(96, 48), sky]]:
		var mode: float = build[0]
		var size: Vector2i = build[1]
		var uniform_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, dummy),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 1.0 else sky),
			TorkRdCommon.uniform(2,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, dummy),
			TorkRdCommon.uniform(3,
					RenderingDevice.UNIFORM_TYPE_IMAGE, build[2]),
			TorkRdCommon.uniform(4,
					RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 0.0 else trans),
			TorkRdCommon.uniform(5,
					RenderingDevice.UNIFORM_TYPE_TEXTURE,
					dummy if mode == 3.0 else multi),
		], atmo_shader, 0)
		TorkRdCommon.dispatch(rd, atmo_pipeline, uniform_set,
				TorkRdCommon.groups_for(
						Vector3i(size.x, size.y, 1),
						Vector3i(8, 8, 1)),
				_atmo_push(size, mode, Vector3(0, 0, -1),
						Vector3.UP), true)
		rd.free_rid(uniform_set)
	# Linear-depth conversion cases (near 0.1, far 20000):
	# raw for a forward depth d is (near*far/d - near)/(far-near)
	# (atmosphere_gpu::linear_m_to_reverse_z).
	var near_m := 0.1
	var far_m := 20000.0
	var raw_of := func(depth_m: float) -> float:
		return (near_m * far_m / depth_m - near_m) / (far_m - near_m)
	var linear_cases := [
		[0.0, 0.0, "sky sentinel"],
		[raw_of.call(10000.0), 10.0, "10km centre"],
		[raw_of.call(400.0), 0.4, "400m centre"],
		[1.0, 0.0001, "near plane"],
	]
	for linear_case in linear_cases:
		var raw_tex := TorkRdCommon.make_texture(rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT,
				PackedFloat32Array([linear_case[0]]).to_byte_array())
		var linear_tex := TorkRdCommon.make_texture(rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT)
		var uniform_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, raw_tex),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_IMAGE, linear_tex),
		], linear_shader, 0)
		TorkRdCommon.dispatch(rd, linear_pipeline, uniform_set,
				Vector3i.ONE, PackedFloat32Array([
					1.0, 1.0, near_m, far_m, 0.7673, 1.0,
					0.000001, 0.0]).to_byte_array(), true)
		rd.free_rid(uniform_set)
		var got: float = rd.texture_get_data(linear_tex, 0).decode_float(0)
		_close(report, got, float(linear_case[1]),
				maxf(float(linear_case[1]) * 0.01, 0.00005),
				"linear depth %s" % linear_case[2])
		rd.free_rid(raw_tex)
		rd.free_rid(linear_tex)
	# Off-axis ray factor: 2x2, every pixel at |ndc| = 0.5,0.5,
	# forward depth 1000 m -> ray km = factor * 1.0.
	var raw_data := PackedFloat32Array()
	raw_data.resize(4)
	raw_data.fill(raw_of.call(1000.0))
	var raw2 := TorkRdCommon.make_texture(rd, 2, 2,
			RenderingDevice.DATA_FORMAT_R32_SFLOAT,
			raw_data.to_byte_array())
	var linear2 := TorkRdCommon.make_texture(rd, 2, 2,
			RenderingDevice.DATA_FORMAT_R32_SFLOAT)
	var set2 := rd.uniform_set_create([
		TorkRdCommon.uniform(0,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, raw2),
		TorkRdCommon.uniform(1,
				RenderingDevice.UNIFORM_TYPE_IMAGE, linear2),
	], linear_shader, 0)
	TorkRdCommon.dispatch(rd, linear_pipeline, set2, Vector3i.ONE,
			PackedFloat32Array([2.0, 2.0, near_m, far_m,
					0.7673, 1.0, 0.000001, 0.0]).to_byte_array(), true)
	rd.free_rid(set2)
	var factor := sqrt(1.0 + 2.0 * pow(0.5 * 0.7673, 2.0))
	_close(report,
			rd.texture_get_data(linear2, 0).decode_float(0),
			factor, 0.01, "linear depth off-axis ray factor")
	rd.free_rid(raw2)
	rd.free_rid(linear2)
	# Full chain: raw depth -> linear -> apply, scene grey 0.5.
	# Sky case composites the sky-view zenith; 10 km geometry
	# composites the aerial fixture colour.
	var scene_data := PackedByteArray()
	scene_data.resize(8)
	scene_data.encode_half(0, 0.5)
	scene_data.encode_half(2, 0.5)
	scene_data.encode_half(4, 0.5)
	scene_data.encode_half(6, 1.0)
	var scene := TorkRdCommon.make_texture(rd, 1, 1, half, scene_data)
	var work := TorkRdCommon.make_texture(rd, 1, 1, half)
	var chain_cases := [
		[0.0, Vector3.UP, Vector3(0, 0, -1),
				Vector3(0.07878821, 0.1609063, 0.35576013),
				"sky chain"],
		[raw_of.call(10000.0), Vector3(0, 0, 1), Vector3.UP,
				Vector3(0.5464244, 0.59296906, 0.70367634),
				"aerial chain"],
	]
	for chain_case in chain_cases:
		var raw_tex := TorkRdCommon.make_texture(rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT,
				PackedFloat32Array([chain_case[0]]).to_byte_array())
		var linear_tex := TorkRdCommon.make_texture(rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT)
		var linear_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, raw_tex),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_IMAGE, linear_tex),
		], linear_shader, 0)
		TorkRdCommon.dispatch(rd, linear_pipeline, linear_set,
				Vector3i.ONE, PackedFloat32Array([
					1.0, 1.0, near_m, far_m, 0.7673, 1.0,
					0.000001, 0.0]).to_byte_array(), true)
		rd.free_rid(linear_set)
		var apply_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, scene),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, sky),
			TorkRdCommon.uniform(2,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, linear_tex),
			TorkRdCommon.uniform(3,
					RenderingDevice.UNIFORM_TYPE_IMAGE, work),
			TorkRdCommon.uniform(4,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, trans),
			TorkRdCommon.uniform(5,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, multi),
		], atmo_shader, 0)
		TorkRdCommon.dispatch(rd, atmo_pipeline, apply_set,
				Vector3i.ONE,
				_atmo_push(Vector2i.ONE, 2.0, chain_case[1],
						chain_case[2]), true)
		rd.free_rid(apply_set)
		rd.free_rid(raw_tex)
		rd.free_rid(linear_tex)
		var colour := _texel_half(rd.texture_get_data(work, 0), 1, 0, 0)
		var expected: Vector3 = chain_case[3]
		_close(report, colour.x, expected.x, 0.01,
				"atmo %s r" % chain_case[4])
		_close(report, colour.y, expected.y, 0.01,
				"atmo %s g" % chain_case[4])
		_close(report, colour.z, expected.z, 0.01,
				"atmo %s b" % chain_case[4])
	# Vertical orientation: top row of a sky frame looks up
	# (darker zenith blue), bottom row looks down toward the
	# horizon/ground (brighter). Guards the ndc.y flip.
	var sky_depth := TorkRdCommon.make_texture(rd, 1, 2,
			RenderingDevice.DATA_FORMAT_R32_SFLOAT,
			PackedFloat32Array([0.0, 0.0]).to_byte_array())
	var sky_scene_data := PackedByteArray()
	sky_scene_data.resize(16)
	var sky_scene := TorkRdCommon.make_texture(rd, 1, 2, half,
			sky_scene_data)
	var sky_work := TorkRdCommon.make_texture(rd, 1, 2, half)
	var flip_set := rd.uniform_set_create([
		TorkRdCommon.uniform(0,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, sky_scene),
		TorkRdCommon.uniform(1,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, sky),
		TorkRdCommon.uniform(2,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, sky_depth),
		TorkRdCommon.uniform(3,
				RenderingDevice.UNIFORM_TYPE_IMAGE, sky_work),
		TorkRdCommon.uniform(4,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, trans),
		TorkRdCommon.uniform(5,
				RenderingDevice.UNIFORM_TYPE_TEXTURE, multi),
	], atmo_shader, 0)
	TorkRdCommon.dispatch(rd, atmo_pipeline, flip_set, Vector3i.ONE,
			_atmo_push(Vector2i(1, 2), 2.0, Vector3(0, 0, -1),
					Vector3.UP), true)
	rd.free_rid(flip_set)
	var flip_data := rd.texture_get_data(sky_work, 0)
	var top := _texel_half(flip_data, 1, 0, 0)
	var bottom := _texel_half(flip_data, 1, 0, 1)
	_check(report, top.z < bottom.z,
			"atmo sky vertical orientation top=%s bottom=%s"
				% [top, bottom])
	report["atmo_composite_ok"] = \
			(report["failures"] as Array).size() == failures_before
	for rid in [dummy, trans, multi, sky, scene, work,
			sky_depth, sky_scene, sky_work,
			atmo_pipeline, linear_pipeline,
			atmo_shader, linear_shader]:
		TorkRdCommon.free_rid(rd, rid)


## Sorted-alpha ground truth for the MLAB A/B (front-to-back).
static func _sorted_reference(fragments: Array,
		background: Vector3) -> Vector3:
	var sorted := fragments.duplicate()
	sorted.sort_custom(func(a, b): return a[0] < b[0])
	var out := Vector3.ZERO
	var transmittance := 1.0
	for f in sorted:
		out += (f[2] as Vector3) * float(f[1]) * transmittance
		transmittance *= 1.0 - float(f[1])
	return out + background * transmittance


## MLAB GPU pass vs CPU fixture + sorted-alpha A/B: pixel 0
## three layers (exact), pixel 1 empty (background), pixel 2
## single layer (exact), pixel 3 eight layers (bounded
## approximation vs the locked CPU fixture). A shuffled
## re-dispatch must composite identically (order-free).
static func _test_mlab(rd: RenderingDevice,
		report: Dictionary) -> void:
	var failures_before: int = (report["failures"] as Array).size()
	var shader := TorkRdCommon.compile_compute(rd,
			"res://shaders/mlab_oit.glsl")
	_check(report, shader.is_valid(), "mlab shader compile")
	if not shader.is_valid():
		return
	var pipeline := rd.compute_pipeline_create(shader)
	var half := RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT
	var width := 4
	var backgrounds := [
		Vector3(0.9, 0.85, 0.8), Vector3(0.2, 0.4, 0.6),
		Vector3(0.0, 0.0, 1.0), Vector3(0.6, 0.75, 0.9),
	]
	# Per-pixel fragment lists: [depth, alpha, colour].
	var eight: Array = []
	for i in 8:
		eight.append([2.0 + i * 1.7, 0.25,
				Vector3(0.1 + 0.08 * i, 0.7, 0.15)])
	var pixel_fragments := [
		[[2.0, 0.4, Vector3(1.0, 0.2, 0.1)],
			[6.0, 0.6, Vector3(0.1, 0.9, 0.3)],
			[20.0, 0.3, Vector3(0.2, 0.3, 1.0)]],
		[],
		[[5.0, 0.5, Vector3(1.0, 0.0, 0.0)]],
		eight,
	]
	var run_mlab := func(order: Array) -> Array:
		var records := PackedFloat32Array()
		for entry in order:
			var px: int = entry[0]
			var f: Array = entry[1]
			var c: Vector3 = f[2]
			records.append_array(PackedFloat32Array([
					float(px), 0.0, float(f[0]), float(f[1]),
					c.x, c.y, c.z, 0.0]))
		var count := order.size()
		var frag_buf := rd.storage_buffer_create(
				maxi(count, 1) * 32, records.to_byte_array())
		var moment_buf := rd.storage_buffer_create(width * 24)
		var accum_buf := rd.storage_buffer_create(width * 12)
		var bg_data := PackedByteArray()
		bg_data.resize(width * 8)
		for px in width:
			bg_data.encode_half(px * 8, backgrounds[px].x)
			bg_data.encode_half(px * 8 + 2, backgrounds[px].y)
			bg_data.encode_half(px * 8 + 4, backgrounds[px].z)
			bg_data.encode_half(px * 8 + 6, 1.0)
		var bg_tex := TorkRdCommon.make_texture(rd, width, 1,
				half, bg_data)
		var work := TorkRdCommon.make_texture(rd, width, 1, half)
		var uniform_set := rd.uniform_set_create([
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
					frag_buf),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
					moment_buf),
			TorkRdCommon.uniform(2,
					RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
					accum_buf),
			TorkRdCommon.uniform(3,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, bg_tex),
			TorkRdCommon.uniform(4,
					RenderingDevice.UNIFORM_TYPE_IMAGE, work),
		], shader, 0)
		for mode in 4:
			var push := PackedFloat32Array([
				float(width), 1.0, float(mode), float(count),
				0.1, 1000.0, 0.0, 0.0,
			]).to_byte_array()
			TorkRdCommon.dispatch(rd, pipeline, uniform_set,
					Vector3i.ONE, push, true)
		var data := rd.texture_get_data(work, 0)
		var colours: Array = []
		for px in width:
			colours.append(_texel_half(data, width, px, 0))
		for rid in [uniform_set, frag_buf, moment_buf,
				accum_buf, bg_tex, work]:
			TorkRdCommon.free_rid(rd, rid)
		return colours
	var order: Array = []
	for px in width:
		for f in pixel_fragments[px]:
			order.append([px, f])
	var colours: Array = run_mlab.call(order)
	var max_sorted_diff := 0.0
	for px in width:
		var expected := _sorted_reference(
				pixel_fragments[px], backgrounds[px])
		var got: Vector3 = colours[px]
		var diff := maxf(absf(got.x - expected.x),
				maxf(absf(got.y - expected.y),
						absf(got.z - expected.z)))
		max_sorted_diff = maxf(max_sorted_diff, diff)
		# Exact at <= 3 layers; the 8-layer pixel is the
		# bounded moment approximation (CPU test bound 0.06).
		var tol := 0.01 if px < 3 else 0.06
		_check(report, diff <= tol,
				"mlab pixel %d vs sorted diff=%f got=%s want=%s"
					% [px, diff, got, expected])
	# 8-layer pixel vs the locked CPU fixture (f64 quadrature
	# in frame_composite_mlab_gpu.rs; GPU f32 + fixed-point
	# tolerance 0.02).
	var fixture8 := Vector3(0.27614227, 0.6654984, 0.21661887)
	var got8: Vector3 = colours[3]
	_close(report, got8.x, fixture8.x, 0.02, "mlab 8-layer cpu r")
	_close(report, got8.y, fixture8.y, 0.02, "mlab 8-layer cpu g")
	_close(report, got8.z, fixture8.z, 0.02, "mlab 8-layer cpu b")
	# Order independence: reversed fragment order, identical
	# composite (fixed-point integer atomics are exact).
	var shuffled := order.duplicate()
	shuffled.reverse()
	var colours2: Array = run_mlab.call(shuffled)
	for px in width:
		var a: Vector3 = colours[px]
		var b: Vector3 = colours2[px]
		_check(report, a.distance_to(b) < 0.002,
				"mlab order independence pixel %d %s vs %s"
					% [px, a, b])
	report["mlab_max_sorted_diff"] = max_sorted_diff
	report["mlab_ok"] = \
			(report["failures"] as Array).size() == failures_before
	TorkRdCommon.free_rid(rd, pipeline)
	TorkRdCommon.free_rid(rd, shader)

## BufferedVRAM consumer + indirect demo draw, end to end:
## records -> per-slot dirty-range upload (fence gating, budget
## deferral, growth realloc, byte-exact readback) -> GPU cull
## compaction -> draw_list_draw_indirect into an offscreen
## target, asserted by pixel counts: visible cubes rasterise,
## disabled/frustum-culled cubes do not, and a one-record dirty
## update recolours exactly that cube with a 32-byte upload.
static func _test_vram_indirect_draw(rd: RenderingDevice,
		report: Dictionary) -> void:
	var failures_before: int = (report["failures"] as Array).size()
	var vp := PackedFloat32Array([
		1, 0, 0, 0, 0, 1, 0, 0, 0, 0, -1.1, -1, 0, 0, -1.1, 0])
	# Four cubes at z=-5: red visible, green disabled, blue
	# visible, yellow frustum-culled (x=50).
	var centres := [Vector3(-1.5, 0, -5), Vector3(-0.5, 0, -5),
			Vector3(0.5, 0, -5), Vector3(50, 0, -5)]
	var colours := [Color.RED, Color.GREEN, Color.BLUE, Color.YELLOW]
	var vram = VramRd.new()
	_check(report, vram.setup(rd, IndirectDrawRd.RECORD_BYTES, 3, 4),
			"vram setup")
	for i in 4:
		vram.push_element(IndirectDrawRd.pack_record(
				centres[i], 0.7, colours[i]))
	# Frame 0: slot 0 realloc + full 128-byte upload, readback
	# byte-exact against staging.
	var plan: Dictionary = vram.upload()
	_check(report, not plan.has("error")
			and int(plan["upload_bytes"]) == 128
			and bool(plan["realloc"])
			and (plan["copies"] as Array).size() == 1,
			"vram first upload %s" % str(plan))
	_check(report, vram.verify_slot(0), "vram slot0 readback parity")
	# Rotate through slots 1 and 2 (each accumulates the full
	# dirty range), completing fences as frames retire.
	for slot in [1, 2]:
		plan = vram.upload()
		_check(report, int(plan.get("slot", -1)) == slot
				and int(plan.get("upload_bytes", -1)) == 128,
				"vram slot%d catch-up upload" % slot)
		_check(report, vram.verify_slot(slot),
				"vram slot%d readback parity" % slot)
	# Fence gating: slot 0's fence (1) has not completed, so
	# the next plan must refuse instead of overwriting it.
	plan = vram.upload()
	_check(report, plan.get("error", "") == VramRd.ERROR_SLOT_BUSY,
			"vram slot_busy gate %s" % str(plan))
	vram.complete_fence(1)
	# One-record dirty update: blue -> magenta. Only its 32
	# bytes cross, in one copy, no realloc.
	_check(report, vram.write_element(2,
			IndirectDrawRd.pack_record(centres[2], 0.7,
					Color.MAGENTA)),
			"vram write changed")
	_check(report, not vram.write_element(2,
			IndirectDrawRd.pack_record(centres[2], 0.7,
					Color.MAGENTA)),
			"vram unchanged write dirties nothing")
	plan = vram.upload()
	_check(report, int(plan.get("upload_bytes", -1)) == 32
			and (plan.get("copies", []) as Array).size() == 1
			and not bool(plan.get("realloc", true)),
			"vram dirty-only upload %s" % str(plan))
	_check(report, vram.verify_slot(0),
			"vram slot0 parity after dirty update")
	report["vram_upload_bytes"] = int(vram.stats()["uploaded_bytes"])
	report["vram_slot_busy"] = int(
			vram.stats()["slot_busy_rejections"])

	# Budget deferral + growth on a second mirror: 8 records,
	# 96-byte budget uploads 3 elements, defers 5; pushing past
	# capacity reallocs at the next power of two.
	var budgeted = VramRd.new()
	budgeted.setup(rd, IndirectDrawRd.RECORD_BYTES, 2, 8)
	for i in 8:
		budgeted.push_element(IndirectDrawRd.pack_record(
				Vector3(i, 0, -5), 0.4, Color.WHITE))
	plan = budgeted.upload(96)
	_check(report, int(plan.get("upload_bytes", -1)) == 96
			and int(plan.get("deferred_bytes", -1)) == 160,
			"vram budget deferral %s" % str(plan))
	budgeted.complete_all()
	plan = budgeted.upload()
	_check(report, int(plan.get("deferred_bytes", -1)) == 0,
			"vram deferred remainder uploads next slot")
	budgeted.complete_all()
	budgeted.push_element(IndirectDrawRd.pack_record(
			Vector3(9, 0, -5), 0.4, Color.WHITE))
	_check(report, budgeted.capacity() == 16, "vram growth doubles")
	plan = budgeted.upload()
	_check(report, bool(plan.get("realloc", false))
			and int(plan.get("capacity_elements", -1)) == 16
			and budgeted.verify_slot(int(plan["slot"])),
			"vram growth realloc parity")
	# swap_remove keeps the buffer dense for indirect counts.
	budgeted.complete_all()
	_check(report, budgeted.swap_remove(0) and budgeted.len() == 8,
			"vram swap_remove dense")
	plan = budgeted.upload()
	budgeted.complete_all()
	plan = budgeted.upload()
	_check(report, budgeted.verify_slot(int(plan["slot"])),
			"vram swap_remove parity")
	budgeted.shutdown()

	# Cull + indirect draw: red and magenta rasterise; green
	# (disabled) and yellow (frustum-culled) and blue (recoloured
	# away) must not appear.
	var inst = InstancingRd.new()
	inst.setup(rd, "res://shaders")
	var packed := PackedByteArray()
	var flags := [0, InstancingRd.FLAG_DISABLED, 0, 0]
	for i in 4:
		var c: Vector3 = centres[i]
		packed.append_array(InstancingRd.pack_instance(
				c - Vector3.ONE * 0.7, c + Vector3.ONE * 0.7,
				flags[i], IndirectDrawRd.INDEX_COUNT, 0, 0, 1,
				[i, 1, 1, i]))
	_check(report, inst.upload_instances(packed, 4),
			"indirect instancing upload")
	_check(report, inst.cull(vp, Vector2i(256, 256), 0.0,
			InstancingRd.MODE_FRUSTUM_ONLY), "indirect cull")
	var draw = IndirectDrawRd.new()
	_check(report, draw.setup(rd), "indirect draw setup")
	_check(report, draw.draw_offscreen(inst, vram.current_buffer(),
			vram.buffer_generation(), vp, Vector2i(256, 256)),
			"indirect draw submit")
	var pixels := draw.readback_pixels()
	_check(report, pixels.size() == 256 * 256 * 4,
			"indirect readback size %d" % pixels.size())
	var red_px := IndirectDrawRd.count_colour(pixels, Color.RED)
	var magenta_px := IndirectDrawRd.count_colour(
			pixels, Color.MAGENTA)
	var green_px := IndirectDrawRd.count_colour(pixels, Color.GREEN)
	var blue_px := IndirectDrawRd.count_colour(pixels, Color.BLUE)
	var yellow_px := IndirectDrawRd.count_colour(pixels, Color.YELLOW)
	_check(report, red_px > 800, "indirect red pixels=%d" % red_px)
	_check(report, magenta_px > 800,
			"indirect magenta pixels=%d" % magenta_px)
	_check(report, green_px == 0 and blue_px == 0
			and yellow_px == 0,
			"indirect culled absent g=%d b=%d y=%d"
			% [green_px, blue_px, yellow_px])
	report["indirect_red_px"] = red_px
	report["indirect_magenta_px"] = magenta_px
	draw.shutdown()
	inst.shutdown()
	vram.shutdown()
	report["vram_indirect_ok"] = \
			(report["failures"] as Array).size() == failures_before


## Terrain GPU upload, end to end: heightfield + splat data ->
## dirty-chunk packing (48-byte interleaved vertices, aprons)
## -> RenderingDevice vertex/index buffers with byte-exact
## readback -> budgeted deferral -> one-chunk dirty re-upload
## via buffer_update -> offscreen rasterisation asserted by
## pixel counts, including a paint change recolouring pixels.
static func _test_terrain_upload(rd: RenderingDevice,
		report: Dictionary) -> void:
	var failures_before: int = (report["failures"] as Array).size()
	var size := 65
	var heights := PackedFloat32Array()
	var weights := PackedFloat32Array()
	heights.resize(size * size)
	weights.resize(size * size * 4)
	for z in size:
		for x in size:
			var d := Vector2(x - 32, z - 32).length()
			heights[z * size + x] = maxf(0.0, 8.0 - d * 0.35)
			var base := (z * size + x) * 4
			weights[base] = 1.0 # grass everywhere
	var terrain = TerrainRd.new()
	_check(report, terrain.setup(rd, 32, 2.0), "terrain rd setup")
	_check(report, terrain.set_terrain(size, size, 1.0,
			Vector2.ZERO, 4, heights, weights),
			"terrain rd set_terrain")
	_check(report, terrain.dirty_count() == 4,
			"terrain first upload all-dirty")
	# Budgeted: zero budget still uploads exactly one chunk.
	var plan: Dictionary = terrain.upload_dirty(0)
	_check(report, int(plan["chunks"]) == 1
			and int(plan["deferred_chunks"]) == 3
			and terrain.dirty_count() == 3,
			"terrain budget deferral %s" % str(plan))
	plan = terrain.upload_dirty()
	_check(report, int(plan["chunks"]) == 3
			and terrain.dirty_count() == 0
			and terrain.uploaded_chunk_count() == 4,
			"terrain full upload drains dirty")
	var full_bytes := int(terrain.stats()["uploaded_bytes"])
	_check(report, terrain.verify_chunk(Vector2i(0, 0))
			and terrain.verify_chunk(Vector2i(1, 1)),
			"terrain vertex readback byte-exact")
	# LOD packing is coarser than LOD 0.
	var lod0: Dictionary = terrain.pack_chunk(Vector2i(0, 0), 0)
	var lod1: Dictionary = terrain.pack_chunk(Vector2i(0, 0), 1)
	_check(report, int(lod1["vertex_count"])
			< int(lod0["vertex_count"])
			and (lod0["vertex_bytes"] as PackedByteArray).size()
				== int(lod0["vertex_count"]) * 48,
			"terrain LOD packing + 48B stride")
	# Camera looking at the hill from the south.
	var camera_pos := Vector3(32, 46, 92)
	var view := Transform3D(Basis.looking_at(
			(Vector3(32, 0, 32) - camera_pos).normalized()),
			camera_pos).affine_inverse()
	var proj := Projection.create_perspective(
			55.0, 1.0, 0.1, 400.0) * Projection(view)
	var view_proj := PackedFloat32Array()
	for c in 4:
		var column: Vector4 = proj[c]
		view_proj.append_array(PackedFloat32Array(
				[column.x, column.y, column.z, column.w]))
	var clear := Color(0.05, 0.05, 0.08, 1.0)
	_check(report, terrain.draw_offscreen(
			view_proj, Vector2i(256, 256), clear),
			"terrain offscreen draw submits")
	var pixels := terrain.readback_pixels()
	var terrain_px := TerrainRd.count_non_clear(pixels, clear)
	_check(report, terrain_px > 4000,
			"terrain rasterises px=%d" % terrain_px)
	report["terrain_px"] = terrain_px
	# Paint the near-left chunk rock + raise a spike: only
	# that chunk re-uploads (buffer_update, same size), and
	# the redrawn image changes.
	# Interior of chunk (0,1) only: border samples would
	# legitimately dirty the neighbouring chunks too.
	for z in range(35, 65):
		for x in range(0, 31):
			terrain.set_weights(x, z, [0.0, 0.0, 1.0, 0.0])
	terrain.set_height(16, 48, 14.0)
	_check(report, terrain.dirty_count() == 1,
			"terrain dab dirties local chunks only dirty=%d"
			% terrain.dirty_count())
	plan = terrain.upload_dirty()
	var dirty_bytes := int(plan["uploaded_bytes"])
	_check(report, dirty_bytes > 0
			and dirty_bytes < full_bytes / 2
			and int(terrain.stats()["buffer_updates"]) >= 1,
			"terrain dirty-only re-upload bytes=%d full=%d"
			% [dirty_bytes, full_bytes])
	report["terrain_dirty_bytes"] = dirty_bytes
	_check(report, terrain.verify_chunk(Vector2i(0, 1)),
			"terrain dirty chunk readback byte-exact")
	_check(report, terrain.draw_offscreen(
			view_proj, Vector2i(256, 256), clear),
			"terrain redraw after dirty upload")
	var pixels_after := terrain.readback_pixels()
	var changed := 0
	var i := 0
	while i + 3 < pixels.size():
		if absi(pixels[i] - pixels_after[i]) > 16 \
				or absi(pixels[i + 1] - pixels_after[i + 1]) > 16:
			changed += 1
		i += 4
	_check(report, changed > 200,
			"terrain paint/sculpt change visible px=%d" % changed)
	report["terrain_changed_px"] = changed
	terrain.shutdown()
	report["terrain_ok"] = \
			(report["failures"] as Array).size() == failures_before

