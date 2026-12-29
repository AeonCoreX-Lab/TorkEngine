class_name TorkTerrainRd
extends RefCounted
## Terrain GPU upload consumer on Godot's RenderingDevice —
## the executor half of `modules/tork_terrain::gpu_upload`
## (packing layout, dirty-chunk tracking and budgeted plans
## there; actual vertex/index buffers here).
##
## Semantics mirror the Rust contract exactly:
## - Interleaved 48-byte vertices: position vec3, normal vec3,
##   terrain UV vec2, splat vec4 (paint layers 0-3), little-
##   endian f32 — the attributes declared below.
## - Chunked meshes with apron skirts at LOD step `1 << lod`,
##   normals/splat from full resolution.
## - Dirty tracking is border/normal aware: a dab dirties only
##   the chunks under its footprint plus border neighbours,
##   never the whole terrain. `upload_dirty` packs and uploads
##   dirty chunks in sorted order until a byte budget is spent
##   (at least one chunk always progresses); the rest stay
##   dirty for the next frame.
## - Re-upload of a same-size chunk is a `buffer_update` into
##   the existing vertex/index buffers; a size change (LOD
##   switch) recreates them. Readback verification compares
##   GPU bytes against the packed staging bytes.
## - `draw_offscreen` rasterises every uploaded chunk with a
##   splat-blend + lambert shader into an own RGBA8 + D32
##   target so the lavapipe self-test can assert by pixel
##   counts that uploaded terrain really draws, and that a
##   dirty-chunk re-upload recolours exactly that chunk.
##
## Honest limits: lavapipe readback/pixels prove upload wiring
## and rasterisation, not real-GPU frame cost or visual
## quality. The editor's chunked ArrayMesh node
## (terrain_mesh.gd) is the in-scene path; this consumer is
## the raw RenderingDevice path for runtime/custom passes.
## Splat layers 4-7 ride the editor material's second splat
## texture; this vertex format carries layers 0-3.

const VERTEX_STRIDE_BYTES := 48

const VERTEX_SHADER := """
#version 450
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec2 uv;
layout(location = 3) in vec4 splat;
layout(push_constant, std430) uniform PushConstants {
	mat4 view_proj;
} pc;
layout(location = 0) out vec3 v_normal;
layout(location = 1) out vec4 v_splat;
void main() {
	gl_Position = pc.view_proj * vec4(position, 1.0);
	v_normal = normal;
	v_splat = splat;
}
"""

const FRAGMENT_SHADER := """
#version 450
layout(location = 0) in vec3 v_normal;
layout(location = 1) in vec4 v_splat;
layout(location = 0) out vec4 colour;
void main() {
	vec3 palette[4] = vec3[4](
		vec3(0.29, 0.49, 0.23), vec3(0.48, 0.35, 0.22),
		vec3(0.43, 0.46, 0.51), vec3(0.76, 0.63, 0.36));
	vec3 albedo = v_splat.r * palette[0] + v_splat.g * palette[1]
		+ v_splat.b * palette[2] + v_splat.a * palette[3];
	float total = max(v_splat.r + v_splat.g + v_splat.b + v_splat.a, 0.001);
	float lambert = 0.45 + 0.55 * max(dot(normalize(v_normal),
		normalize(vec3(0.4, 0.8, 0.3))), 0.0);
	colour = vec4(albedo / total * lambert, 1.0);
}
"""

var _rd: RenderingDevice
var _shader: RID
var _vertex_format: int = -1
var _pipelines: Dictionary = {}

var _width := 0
var _depth := 0
var _cell_size := 1.0
var _origin := Vector2.ZERO
var _layers := 1
var _chunk_samples := 32
var _apron_depth := 2.0
var _heights := PackedFloat32Array()
var _weights := PackedFloat32Array()
# Vector2i -> {vertex_buffer, index_buffer, vertex_array,
#   index_array, vertex_count, index_count, lod, staging}
var _chunks: Dictionary = {}
var _dirty: Dictionary = {}

var _offscreen_size := Vector2i.ZERO
var _offscreen_color: RID
var _offscreen_depth: RID
var _offscreen_framebuffer: RID

var _stats := {
	"uploads": 0, "uploaded_bytes": 0, "buffer_updates": 0,
	"buffer_recreates": 0, "draws": 0, "drawn_chunks": 0,
}


func setup(rd: RenderingDevice, chunk_samples: int = 32,
		apron_depth: float = 2.0) -> bool:
	if rd == null or chunk_samples <= 0 or apron_depth < 0.0:
		push_error("TorkTerrainRd: invalid setup")
		return false
	shutdown()
	_rd = rd
	_chunk_samples = chunk_samples
	_apron_depth = apron_depth
	var source := RDShaderSource.new()
	source.language = RenderingDevice.SHADER_LANGUAGE_GLSL
	source.source_vertex = VERTEX_SHADER
	source.source_fragment = FRAGMENT_SHADER
	var spirv := rd.shader_compile_spirv_from_source(source)
	for stage in [RenderingDevice.SHADER_STAGE_VERTEX,
			RenderingDevice.SHADER_STAGE_FRAGMENT]:
		var error := spirv.get_stage_compile_error(stage)
		if not error.is_empty():
			push_error("TorkTerrainRd: shader stage %d: %s"
					% [stage, error])
			_rd = null
			return false
	_shader = rd.shader_create_from_spirv(spirv)
	var attrs: Array = []
	var formats := [
		RenderingDevice.DATA_FORMAT_R32G32B32_SFLOAT,
		RenderingDevice.DATA_FORMAT_R32G32B32_SFLOAT,
		RenderingDevice.DATA_FORMAT_R32G32_SFLOAT,
		RenderingDevice.DATA_FORMAT_R32G32B32A32_SFLOAT,
	]
	var offsets := [0, 12, 24, 32]
	for i in 4:
		var attr := RDVertexAttribute.new()
		attr.binding = 0
		attr.location = i
		attr.offset = offsets[i]
		attr.format = formats[i]
		attr.stride = VERTEX_STRIDE_BYTES
		attr.frequency = RenderingDevice.VERTEX_FREQUENCY_VERTEX
		attrs.append(attr)
	_vertex_format = rd.vertex_format_create(attrs)
	return _shader.is_valid() and _vertex_format >= 0


## Adopt heightfield + paint data (copied). Every chunk starts
## dirty: the first upload is a full upload.
func set_terrain(width: int, depth: int, cell_size: float,
		origin: Vector2, layers: int,
		heights: PackedFloat32Array,
		weights: PackedFloat32Array) -> bool:
	if width < 2 or depth < 2 or cell_size <= 0.0 \
			or layers < 1 or layers > 8 \
			or heights.size() != width * depth \
			or weights.size() != width * depth * layers:
		push_error("TorkTerrainRd: bad terrain data %dx%d"
				% [width, depth])
		return false
	_free_chunks()
	_width = width
	_depth = depth
	_cell_size = cell_size
	_origin = origin
	_layers = layers
	_heights = heights.duplicate()
	_weights = weights.duplicate()
	_dirty.clear()
	var grid := chunk_grid()
	for cz in grid.y:
		for cx in grid.x:
			_dirty[Vector2i(cx, cz)] = true
	return true


func chunk_grid() -> Vector2i:
	if _width < 2:
		return Vector2i.ZERO
	return Vector2i(
		int(ceil(float(_width - 1) / float(_chunk_samples))),
		int(ceil(float(_depth - 1) / float(_chunk_samples))))


func dirty_count() -> int:
	return _dirty.size()


func stats() -> Dictionary:
	return _stats.duplicate()


## Mutate one height sample (brush dab already applied to the
## authoring model; this mirrors it for upload) and dirty the
## affected chunk(s), border/normal neighbours included.
func set_height(x: int, z: int, height: float) -> void:
	if x < 0 or z < 0 or x >= _width or z >= _depth:
		return
	_heights[z * _width + x] = height
	_mark_sample(x, z)


func set_weights(x: int, z: int, values: Array) -> void:
	if x < 0 or z < 0 or x >= _width or z >= _depth:
		return
	var base := (z * _width + x) * _layers
	for i in mini(values.size(), _layers):
		_weights[base + i] = float(values[i])
	_mark_sample(x, z)


## Dirty every chunk under a world-space brush footprint.
func mark_dirty_rect(center: Vector2, radius: float) -> void:
	var pad := _cell_size
	var lo := Vector2(
		(center.x - radius - pad - _origin.x) / _cell_size,
		(center.y - radius - pad - _origin.y) / _cell_size)
	var hi := Vector2(
		(center.x + radius + pad - _origin.x) / _cell_size,
		(center.y + radius + pad - _origin.y) / _cell_size)
	var x_lo := clampi(int(floor(lo.x)), 0, _width - 1)
	var z_lo := clampi(int(floor(lo.y)), 0, _depth - 1)
	var x_hi := clampi(int(ceil(hi.x)), 0, _width - 1)
	var z_hi := clampi(int(ceil(hi.y)), 0, _depth - 1)
	for sample in [Vector2i(x_lo, z_lo), Vector2i(x_hi, z_lo),
			Vector2i(x_lo, z_hi), Vector2i(x_hi, z_hi)]:
		_mark_sample(sample.x, sample.y)
	for cz in range(z_lo / _chunk_samples,
			z_hi / _chunk_samples + 1):
		for cx in range(x_lo / _chunk_samples,
				x_hi / _chunk_samples + 1):
			_dirty[Vector2i(cx, cz)] = true


func _mark_sample(sx: int, sz: int) -> void:
	var grid := chunk_grid()
	if grid == Vector2i.ZERO:
		return
	var base := Vector2i(
		mini(sx / _chunk_samples, grid.x - 1),
		mini(sz / _chunk_samples, grid.y - 1))
	var cols := [base.x]
	if sx % _chunk_samples <= 1 and base.x > 0 \
			and sx + 1 < _width:
		cols.append(base.x - 1)
	if sx % _chunk_samples + 1 >= _chunk_samples \
			and base.x + 1 < grid.x:
		cols.append(base.x + 1)
	var rows := [base.y]
	if sz % _chunk_samples <= 1 and base.y > 0 \
			and sz + 1 < _depth:
		rows.append(base.y - 1)
	if sz % _chunk_samples + 1 >= _chunk_samples \
			and base.y + 1 < grid.y:
		rows.append(base.y + 1)
	for cz in rows:
		for cx in cols:
			_dirty[Vector2i(cx, cz)] = true


func _height_at(x: int, z: int) -> float:
	return _heights[clampi(z, 0, _depth - 1) * _width
			+ clampi(x, 0, _width - 1)]


func _normal_at(x: int, z: int) -> Vector3:
	var xl := maxi(x - 1, 0)
	var xr := mini(x + 1, _width - 1)
	var zd := maxi(z - 1, 0)
	var zu := mini(z + 1, _depth - 1)
	var dx := (_height_at(xr, z) - _height_at(xl, z)) \
			/ (float(xr - xl) * _cell_size)
	var dz := (_height_at(x, zu) - _height_at(x, zd)) \
			/ (float(zu - zd) * _cell_size)
	return Vector3(-dx, 1.0, -dz).normalized()


func _axis_samples(start: int, end: int, step: int) -> Array:
	var out: Array = []
	var value := start
	while value < end:
		out.append(value)
		value += step
	out.append(end)
	return out


## Pack one chunk into interleaved vertex bytes + u32 index
## bytes (the Rust gpu_upload layout). Returns a Dictionary
## with vertex_bytes/index_bytes/counts/aabb.
func pack_chunk(coord: Vector2i, lod: int) -> Dictionary:
	var step := 1 << clampi(lod, 0, 10)
	var gx0 := coord.x * _chunk_samples
	var gz0 := coord.y * _chunk_samples
	var gx1 := mini(gx0 + _chunk_samples, _width - 1)
	var gz1 := mini(gz0 + _chunk_samples, _depth - 1)
	var cols := _axis_samples(gx0, gx1, step)
	var rows := _axis_samples(gz0, gz1, step)
	var nx := cols.size()
	var nz := rows.size()
	var floats := PackedFloat32Array()
	var indices := PackedInt32Array()
	var aabb_min := Vector3(INF, INF, INF)
	var aabb_max := Vector3(-INF, -INF, -INF)
	var push_vertex := func(gx: int, gz: int, drop: float) -> void:
		var pos := Vector3(
			_origin.x + float(gx) * _cell_size,
			_height_at(gx, gz) - drop,
			_origin.y + float(gz) * _cell_size)
		aabb_min = aabb_min.min(pos)
		aabb_max = aabb_max.max(pos)
		var normal := _normal_at(gx, gz)
		var base := (gz * _width + gx) * _layers
		var splat := [0.0, 0.0, 0.0, 0.0]
		for i in mini(_layers, 4):
			splat[i] = _weights[base + i]
		floats.append_array(PackedFloat32Array([
			pos.x, pos.y, pos.z,
			normal.x, normal.y, normal.z,
			float(gx) / float(_width - 1),
			float(gz) / float(_depth - 1),
			splat[0], splat[1], splat[2], splat[3],
		]))
	for gz in rows:
		for gx in cols:
			push_vertex.call(gx, gz, 0.0)
	for r in nz - 1:
		for c in nx - 1:
			var a := r * nx + c
			indices.append_array(
				[a, a + nx, a + 1, a + 1, a + nx, a + nx + 1])
	if _apron_depth > 0.0 and nx > 1 and nz > 1:
		var border: Array = []
		for c in nx:
			border.append([cols[c], rows[0], c])
		for r in range(1, nz):
			border.append([cols[nx - 1], rows[r],
				r * nx + nx - 1])
		for c in range(nx - 2, -1, -1):
			border.append([cols[c], rows[nz - 1],
				(nz - 1) * nx + c])
		for r in range(nz - 2, 0, -1):
			border.append([cols[0], rows[r], r * nx])
		var apron_start := floats.size() / 12
		for entry in border:
			push_vertex.call(entry[0], entry[1], _apron_depth)
		for i in border.size():
			var j := (i + 1) % border.size()
			indices.append_array([border[i][2],
				apron_start + i, border[j][2],
				border[j][2], apron_start + i,
				apron_start + j])
	return {
		"coord": coord, "lod": lod,
		"vertex_count": floats.size() / 12,
		"index_count": indices.size(),
		"vertex_bytes": floats.to_byte_array(),
		"index_bytes": indices.to_byte_array(),
		"aabb_min": aabb_min, "aabb_max": aabb_max,
	}


## Upload dirty chunks (sorted order) until `byte_budget` is
## spent; deferred chunks stay dirty. `lod_for` is a Callable
## Vector2i -> int, or null for LOD 0 everywhere. Returns
## {chunks, uploaded_bytes, deferred_chunks}.
func upload_dirty(byte_budget: int = 1 << 62,
		lod_for: Callable = Callable()) -> Dictionary:
	var result := {"chunks": 0, "uploaded_bytes": 0,
			"deferred_chunks": 0}
	if _rd == null:
		return result
	var keys := _dirty.keys()
	keys.sort_custom(func(a: Vector2i, b: Vector2i) -> bool:
		return a.y < b.y or (a.y == b.y and a.x < b.x))
	for coord in keys:
		var lod := int(lod_for.call(coord)) \
				if lod_for.is_valid() else 0
		var packed := pack_chunk(coord, lod)
		var bytes: int = packed["vertex_bytes"].size() \
				+ packed["index_bytes"].size()
		if int(result["chunks"]) > 0 \
				and int(result["uploaded_bytes"]) + bytes \
					> byte_budget:
			result["deferred_chunks"] += 1
			continue
		_upload_chunk(coord, packed)
		_dirty.erase(coord)
		result["chunks"] += 1
		result["uploaded_bytes"] += bytes
	return result


func _upload_chunk(coord: Vector2i, packed: Dictionary) -> void:
	var entry: Dictionary = _chunks.get(coord, {})
	var vertex_bytes: PackedByteArray = packed["vertex_bytes"]
	var index_bytes: PackedByteArray = packed["index_bytes"]
	var same_size := not entry.is_empty() \
			and int(entry["vertex_count"]) \
				== int(packed["vertex_count"]) \
			and int(entry["index_count"]) \
				== int(packed["index_count"])
	if same_size:
		_rd.buffer_update(entry["vertex_buffer"], 0,
				vertex_bytes.size(), vertex_bytes)
		_rd.buffer_update(entry["index_buffer"], 0,
				index_bytes.size(), index_bytes)
		_stats["buffer_updates"] += 1
	else:
		_free_chunk_entry(entry)
		var vertex_buffer := _rd.vertex_buffer_create(
				vertex_bytes.size(), vertex_bytes)
		var index_buffer := _rd.index_buffer_create(
				int(packed["index_count"]),
				RenderingDevice.INDEX_BUFFER_FORMAT_UINT32,
				index_bytes)
		entry = {
			"vertex_buffer": vertex_buffer,
			"index_buffer": index_buffer,
			"vertex_array": _rd.vertex_array_create(
				int(packed["vertex_count"]), _vertex_format,
				[vertex_buffer]),
			"index_array": _rd.index_array_create(
				index_buffer, 0, int(packed["index_count"])),
		}
		_stats["buffer_recreates"] += 1
	entry["vertex_count"] = packed["vertex_count"]
	entry["index_count"] = packed["index_count"]
	entry["lod"] = packed["lod"]
	entry["staging"] = vertex_bytes
	_chunks[coord] = entry
	_stats["uploads"] += 1
	_stats["uploaded_bytes"] += vertex_bytes.size() \
			+ index_bytes.size()


## Byte-exact readback of one chunk's vertex buffer against
## its packed staging (tests/debug; stalls).
func verify_chunk(coord: Vector2i) -> bool:
	if _rd == null or not _chunks.has(coord):
		return false
	var entry: Dictionary = _chunks[coord]
	var readback := _rd.buffer_get_data(
			entry["vertex_buffer"], 0,
			(entry["staging"] as PackedByteArray).size())
	return readback == entry["staging"]


func chunk_lod(coord: Vector2i) -> int:
	return int(_chunks.get(coord, {}).get("lod", -1))


func uploaded_chunk_count() -> int:
	return _chunks.size()


func _pipeline(framebuffer_format: int) -> RID:
	if _pipelines.has(framebuffer_format):
		return _pipelines[framebuffer_format]
	var raster := RDPipelineRasterizationState.new()
	raster.cull_mode = RenderingDevice.POLYGON_CULL_DISABLED
	var multisample := RDPipelineMultisampleState.new()
	multisample.sample_count = RenderingDevice.TEXTURE_SAMPLES_1
	var depth := RDPipelineDepthStencilState.new()
	depth.enable_depth_test = true
	depth.enable_depth_write = true
	depth.depth_compare_operator = RenderingDevice.COMPARE_OP_LESS
	var blend_attachment := RDPipelineColorBlendStateAttachment.new()
	blend_attachment.write_r = true
	blend_attachment.write_g = true
	blend_attachment.write_b = true
	blend_attachment.write_a = true
	var blend := RDPipelineColorBlendState.new()
	blend.attachments = [blend_attachment]
	var pipeline := _rd.render_pipeline_create(_shader,
			framebuffer_format, _vertex_format,
			RenderingDevice.RENDER_PRIMITIVE_TRIANGLES,
			raster, multisample, depth, blend)
	if pipeline.is_valid():
		_pipelines[framebuffer_format] = pipeline
	return pipeline


## Rasterise every uploaded chunk into an own RGBA8 + D32
## target (standard depth, cleared). `view_proj` is 16 floats
## in Godot column-major order (Projection * Transform basis
## rows flattened as in the indirect-draw self-test).
func draw_offscreen(view_proj: PackedFloat32Array,
		size: Vector2i = Vector2i(256, 256),
		clear_colour: Color = Color(0.05, 0.05, 0.08, 1.0)) -> bool:
	if _rd == null or view_proj.size() != 16 \
			or size.x <= 0 or size.y <= 0:
		return false
	if size != _offscreen_size \
			or not _offscreen_color.is_valid():
		_free_offscreen()
		_offscreen_size = size
		_offscreen_color = _make_target(size,
			RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM,
			RenderingDevice.TEXTURE_USAGE_COLOR_ATTACHMENT_BIT)
		_offscreen_depth = _make_target(size,
			RenderingDevice.DATA_FORMAT_D32_SFLOAT,
			RenderingDevice.TEXTURE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT)
		if not (_offscreen_color.is_valid()
				and _offscreen_depth.is_valid()):
			push_error("TorkTerrainRd: offscreen target failed")
			return false
		_offscreen_framebuffer = _rd.framebuffer_create(
				[_offscreen_color, _offscreen_depth])
		if not _offscreen_framebuffer.is_valid():
			return false
	var pipeline := _pipeline(
			_rd.framebuffer_get_format(_offscreen_framebuffer))
	if not pipeline.is_valid():
		return false
	var flags := RenderingDevice.DRAW_CLEAR_COLOR_0 \
			| RenderingDevice.DRAW_CLEAR_DEPTH
	var draw_list := _rd.draw_list_begin(
			_offscreen_framebuffer, flags, [clear_colour], 1.0)
	_rd.draw_list_bind_render_pipeline(draw_list, pipeline)
	var push_bytes := view_proj.to_byte_array()
	_rd.draw_list_set_push_constant(
			draw_list, push_bytes, push_bytes.size())
	var drawn := 0
	var keys := _chunks.keys()
	keys.sort_custom(func(a: Vector2i, b: Vector2i) -> bool:
		return a.y < b.y or (a.y == b.y and a.x < b.x))
	for coord in keys:
		var entry: Dictionary = _chunks[coord]
		_rd.draw_list_bind_vertex_array(
				draw_list, entry["vertex_array"])
		_rd.draw_list_bind_index_array(
				draw_list, entry["index_array"])
		_rd.draw_list_draw(draw_list, true,
				int(entry["index_count"]))
		drawn += 1
	_rd.draw_list_end()
	_stats["draws"] += 1
	_stats["drawn_chunks"] = drawn
	return drawn > 0


func _make_target(size: Vector2i,
		format: RenderingDevice.DataFormat, usage: int) -> RID:
	var fmt := RDTextureFormat.new()
	fmt.format = format
	fmt.width = size.x
	fmt.height = size.y
	fmt.usage_bits = usage \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT \
			| RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT
	return _rd.texture_create(fmt, RDTextureView.new())


func readback_pixels() -> PackedByteArray:
	if _rd == null or not _offscreen_color.is_valid():
		return PackedByteArray()
	return _rd.texture_get_data(_offscreen_color, 0)


## Pixels that differ from the clear colour (rasterisation
## assertion for the self-test).
static func count_non_clear(pixels: PackedByteArray,
		clear_colour: Color, tolerance: int = 12) -> int:
	var target := [int(clear_colour.r * 255.0),
			int(clear_colour.g * 255.0),
			int(clear_colour.b * 255.0)]
	var count := 0
	var i := 0
	while i + 3 < pixels.size():
		if absi(pixels[i] - target[0]) > tolerance \
				or absi(pixels[i + 1] - target[1]) > tolerance \
				or absi(pixels[i + 2] - target[2]) > tolerance:
			count += 1
		i += 4
	return count


func _free_chunk_entry(entry: Dictionary) -> void:
	if _rd == null or entry.is_empty():
		return
	for key in ["vertex_array", "index_array",
			"vertex_buffer", "index_buffer"]:
		TorkRdCommon.free_rid(_rd, entry.get(key, RID()))


func _free_chunks() -> void:
	for coord in _chunks:
		_free_chunk_entry(_chunks[coord])
	_chunks.clear()
	_dirty.clear()


func _free_offscreen() -> void:
	if _rd == null:
		return
	for rid in [_offscreen_framebuffer, _offscreen_color,
			_offscreen_depth]:
		TorkRdCommon.free_rid(_rd, rid)
	_offscreen_framebuffer = RID()
	_offscreen_color = RID()
	_offscreen_depth = RID()
	_offscreen_size = Vector2i.ZERO


func shutdown() -> void:
	if _rd == null:
		return
	_free_offscreen()
	_free_chunks()
	for rid in _pipelines.values():
		TorkRdCommon.free_rid(_rd, rid)
	_pipelines.clear()
	TorkRdCommon.free_rid(_rd, _shader)
	_shader = RID()
	_vertex_format = -1
	_rd = null
