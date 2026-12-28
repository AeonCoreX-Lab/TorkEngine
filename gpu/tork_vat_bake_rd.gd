class_name TorkVatBakeRd
extends RefCounted
## VAT + octahedral-impostor GPU baking on Godot's
## RenderingDevice — the GPU half of modules/tork_crowdvat
## (bake plans, encode contract and CPU reference rasteriser
## there; compute dispatch here).
##
## bake_vat: skinned frames (frame-major positions, optional
## normals) -> RGBA32F position + normal VAT textures via
## vat_bake.glsl. Bounds are computed exactly as
## tork_crowdvat::bake::VatBakePlan (1% + 1 mm padding), so the
## returned clip dictionary decodes GPU texels identically to
## the CPU encoder.
##
## deform: vat_deform.glsl samples two frames and writes
## deformed position/normal vec4 pairs per vertex (x instances)
## into a storage buffer a MultiMesh/render pass consumes.
##
## bake_impostor: triangle soup -> RGBA8 albedo/coverage +
## normal/depth octahedral atlas via impostor_bake.glsl
## (per-texel orthographic raycast, face normals; the CPU
## reference interpolates corner normals — documented in
## impostor_bake.rs).
##
## Honest limits: baking is O(texels x triangles) for impostors
## and O(vertices x frames) for VAT — bake-time passes, not
## per-frame. VAT textures are RGBA32F (exact; RGBA16F/UNORM16
## storage halves bandwidth at the quantisation error
## VatBakePlan::max_quantisation_error_m computes — format
## choice is queued, not silently approximated). Draw
## submission stays the caller's.

const VAT_BAKE_SHADER := "vat_bake.glsl"
const VAT_DEFORM_SHADER := "vat_deform.glsl"
const IMPOSTOR_BAKE_SHADER := "impostor_bake.glsl"
const BOUNDS_PAD_FRACTION := 0.01
const BOUNDS_PAD_MIN_M := 0.001

var _rd: RenderingDevice
var _shader_dir: String = "res://shaders"
var _pipelines: Dictionary = {} # name -> {shader, pipeline}


func setup(rd: RenderingDevice, shader_dir: String = "res://shaders") -> void:
	_rd = rd
	_shader_dir = shader_dir


func _pipeline(name: String, shader_file: String) -> Dictionary:
	if _pipelines.has(name):
		return _pipelines[name]
	var shader := TorkRdCommon.compile_compute(_rd,
			_shader_dir.path_join(shader_file))
	if not shader.is_valid():
		return {}
	var pipeline := _rd.compute_pipeline_create(shader)
	if not pipeline.is_valid():
		TorkRdCommon.free_rid(_rd, shader)
		return {}
	_pipelines[name] = {"shader": shader, "pipeline": pipeline}
	return _pipelines[name]


static func compute_bounds(positions: PackedVector3Array) -> Array:
	var bounds_min := Vector3(INF, INF, INF)
	var bounds_max := Vector3(-INF, -INF, -INF)
	for p in positions:
		bounds_min = bounds_min.min(p)
		bounds_max = bounds_max.max(p)
	var extent := bounds_max - bounds_min
	var pad := Vector3(
			maxf(extent.x * BOUNDS_PAD_FRACTION, BOUNDS_PAD_MIN_M),
			maxf(extent.y * BOUNDS_PAD_FRACTION, BOUNDS_PAD_MIN_M),
			maxf(extent.z * BOUNDS_PAD_FRACTION, BOUNDS_PAD_MIN_M))
	return [bounds_min - pad, bounds_max + pad]


## Bake a VAT. positions/normals are frame-major
## (frame * vertex_count + vertex); normals may be empty.
## Returns {} on invalid input, else {position_texture,
## normal_texture, bounds_min, bounds_max, vertex_count,
## frame_count}. Caller owns the textures (free via free_bake).
func bake_vat(positions: PackedVector3Array, vertex_count: int,
		frame_count: int,
		normals: PackedVector3Array = PackedVector3Array()) -> Dictionary:
	if vertex_count <= 0 or frame_count <= 0 \
			or positions.size() != vertex_count * frame_count:
		push_error("TorkVatBake: positions size %d != %d vertices x %d frames"
				% [positions.size(), vertex_count, frame_count])
		return {}
	if not normals.is_empty() and normals.size() != positions.size():
		push_error("TorkVatBake: normals size mismatch")
		return {}
	for p in positions:
		if not p.is_finite():
			push_error("TorkVatBake: non-finite position")
			return {}
	var entry := _pipeline("vat_bake", VAT_BAKE_SHADER)
	if entry.is_empty():
		return {}
	var bounds := compute_bounds(positions)
	var bounds_min: Vector3 = bounds[0]
	var bounds_max: Vector3 = bounds[1]
	var packed := PackedFloat32Array()
	packed.resize((positions.size() + normals.size()) * 4)
	for i in positions.size():
		packed[i * 4] = positions[i].x
		packed[i * 4 + 1] = positions[i].y
		packed[i * 4 + 2] = positions[i].z
		packed[i * 4 + 3] = 1.0
	for i in normals.size():
		var base := positions.size() * 4 + i * 4
		packed[base] = normals[i].x
		packed[base + 1] = normals[i].y
		packed[base + 2] = normals[i].z
		packed[base + 3] = 1.0
	var frames_buffer := _rd.storage_buffer_create(
			packed.size() * 4, packed.to_byte_array())
	var position_texture := TorkRdCommon.make_texture(_rd,
			vertex_count, frame_count,
			RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT)
	var normal_texture := TorkRdCommon.make_texture(_rd,
			vertex_count, frame_count,
			RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT)
	if not (frames_buffer.is_valid() and position_texture.is_valid()
			and normal_texture.is_valid()):
		TorkRdCommon.free_rid(_rd, frames_buffer)
		TorkRdCommon.free_rid(_rd, position_texture)
		TorkRdCommon.free_rid(_rd, normal_texture)
		return {}
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				frames_buffer),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE,
				position_texture),
		TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_IMAGE,
				normal_texture),
	], entry["shader"], 0)
	var push := PackedFloat32Array([
		bounds_min.x, bounds_min.y, bounds_min.z, float(vertex_count),
		bounds_max.x, bounds_max.y, bounds_max.z, float(frame_count),
		1.0 if not normals.is_empty() else 0.0, 0.0, 0.0, 0.0,
	]).to_byte_array()
	TorkRdCommon.dispatch(_rd, entry["pipeline"], uniform_set,
			TorkRdCommon.groups_for(
					Vector3i(vertex_count, frame_count, 1),
					Vector3i(8, 8, 1)), push, true)
	_rd.free_rid(uniform_set)
	_rd.free_rid(frames_buffer)
	return {
		"position_texture": position_texture,
		"normal_texture": normal_texture,
		"bounds_min": bounds_min, "bounds_max": bounds_max,
		"vertex_count": vertex_count, "frame_count": frame_count,
	}


## Deform vertices from a baked VAT into a storage buffer
## (2 vec4 per vertex per instance: position/1, normal/0).
## Creates the buffer when `output_buffer` is invalid; returns
## it either way (invalid on failure). Frame pair/blend mirror
## tork_crowdvat::VatClip::sample.
func deform(bake: Dictionary, frame_a: int, frame_b: int, blend: float,
		instance_count: int = 1, instance_offset: Vector3 = Vector3.ZERO,
		output_buffer: RID = RID()) -> RID:
	var entry := _pipeline("vat_deform", VAT_DEFORM_SHADER)
	if entry.is_empty() or bake.is_empty():
		return RID()
	var vertex_count := int(bake["vertex_count"])
	var instances := maxi(instance_count, 1)
	if not output_buffer.is_valid():
		output_buffer = _rd.storage_buffer_create(
				vertex_count * instances * 2 * 16)
		if not output_buffer.is_valid():
			return RID()
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				bake["position_texture"]),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				bake["normal_texture"]),
		TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				output_buffer),
	], entry["shader"], 0)
	var bounds_min: Vector3 = bake["bounds_min"]
	var bounds_max: Vector3 = bake["bounds_max"]
	var push := PackedFloat32Array([
		bounds_min.x, bounds_min.y, bounds_min.z, float(vertex_count),
		bounds_max.x, bounds_max.y, bounds_max.z, clampf(blend, 0.0, 1.0),
		float(frame_a), float(frame_b), float(instances), 0.0,
		instance_offset.x, instance_offset.y, instance_offset.z, 0.0,
	]).to_byte_array()
	TorkRdCommon.dispatch(_rd, entry["pipeline"], uniform_set,
			TorkRdCommon.groups_for(Vector3i(vertex_count, 1, 1),
					Vector3i(64, 1, 1)), push, true)
	_rd.free_rid(uniform_set)
	return output_buffer


## Bake an octahedral impostor atlas. Triangles are soup:
## positions 3 per triangle, normals 3 per triangle (may be
## empty -> face normals), albedos 1 Color per triangle.
## Returns {} on invalid input, else {albedo_texture,
## normal_depth_texture, cols, rows, tile_size, center, radius}.
func bake_impostor(positions: PackedVector3Array,
		normals: PackedVector3Array, albedos: PackedColorArray,
		cols: int, rows: int, tile_size: int) -> Dictionary:
	if positions.is_empty() or positions.size() % 3 != 0 \
			or cols <= 0 or rows <= 0 or tile_size <= 0:
		push_error("TorkVatBake: impostor input must be triangle soup")
		return {}
	var triangle_count := positions.size() / 3
	if albedos.size() != triangle_count:
		push_error("TorkVatBake: one albedo per triangle required")
		return {}
	if not normals.is_empty() and normals.size() != positions.size():
		push_error("TorkVatBake: normals must be per-corner or empty")
		return {}
	var entry := _pipeline("impostor_bake", IMPOSTOR_BAKE_SHADER)
	if entry.is_empty():
		return {}
	var bounds_min := Vector3(INF, INF, INF)
	var bounds_max := Vector3(-INF, -INF, -INF)
	for p in positions:
		if not p.is_finite():
			push_error("TorkVatBake: non-finite position")
			return {}
		bounds_min = bounds_min.min(p)
		bounds_max = bounds_max.max(p)
	var center := (bounds_min + bounds_max) * 0.5
	var radius := 0.0
	for p in positions:
		radius = maxf(radius, p.distance_to(center))
	if radius <= 1e-9:
		push_error("TorkVatBake: degenerate impostor mesh")
		return {}
	var packed := PackedFloat32Array()
	packed.resize(triangle_count * 16)
	for t in triangle_count:
		var albedo := albedos[t]
		var components := [albedo.r, albedo.g, albedo.b]
		for corner in 3:
			var base := t * 16 + corner * 4
			var p := positions[t * 3 + corner]
			packed[base] = p.x
			packed[base + 1] = p.y
			packed[base + 2] = p.z
			packed[base + 3] = components[corner]
		var normal := Vector3.UP
		if not normals.is_empty():
			var sum := normals[t * 3] + normals[t * 3 + 1] + normals[t * 3 + 2]
			if sum.length() > 1e-12:
				normal = sum.normalized()
		else:
			var raw := (positions[t * 3 + 1] - positions[t * 3]).cross(
					positions[t * 3 + 2] - positions[t * 3])
			if raw.length() > 1e-12:
				normal = raw.normalized()
		packed[t * 16 + 12] = normal.x
		packed[t * 16 + 13] = normal.y
		packed[t * 16 + 14] = normal.z
		packed[t * 16 + 15] = 0.0
	var tri_buffer := _rd.storage_buffer_create(
			packed.size() * 4, packed.to_byte_array())
	var atlas_w := cols * tile_size
	var atlas_h := rows * tile_size
	var albedo_texture := TorkRdCommon.make_texture(_rd, atlas_w, atlas_h,
			RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM)
	var normal_depth_texture := TorkRdCommon.make_texture(_rd,
			atlas_w, atlas_h, RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM)
	if not (tri_buffer.is_valid() and albedo_texture.is_valid()
			and normal_depth_texture.is_valid()):
		TorkRdCommon.free_rid(_rd, tri_buffer)
		TorkRdCommon.free_rid(_rd, albedo_texture)
		TorkRdCommon.free_rid(_rd, normal_depth_texture)
		return {}
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				tri_buffer),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE,
				albedo_texture),
		TorkRdCommon.uniform(2, RenderingDevice.UNIFORM_TYPE_IMAGE,
				normal_depth_texture),
	], entry["shader"], 0)
	var push := PackedFloat32Array([
		center.x, center.y, center.z, radius,
		float(cols), float(rows), float(tile_size), float(triangle_count),
	]).to_byte_array()
	TorkRdCommon.dispatch(_rd, entry["pipeline"], uniform_set,
			TorkRdCommon.groups_for(Vector3i(atlas_w, atlas_h, 1),
					Vector3i(8, 8, 1)), push, true)
	_rd.free_rid(uniform_set)
	_rd.free_rid(tri_buffer)
	return {
		"albedo_texture": albedo_texture,
		"normal_depth_texture": normal_depth_texture,
		"cols": cols, "rows": rows, "tile_size": tile_size,
		"center": center, "radius": radius,
		"triangle_count": triangle_count,
	}


func free_bake(bake: Dictionary) -> void:
	for key in ["position_texture", "normal_texture",
			"albedo_texture", "normal_depth_texture"]:
		if bake.has(key):
			TorkRdCommon.free_rid(_rd, bake[key])


func shutdown() -> void:
	for entry in _pipelines.values():
		TorkRdCommon.free_rid(_rd, entry["pipeline"])
		TorkRdCommon.free_rid(_rd, entry["shader"])
	_pipelines.clear()
