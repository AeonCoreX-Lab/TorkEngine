class_name TorkIndirectDrawRd
extends RefCounted
## Indirect-buffer demo draw on Godot's RenderingDevice — the
## scene-draw consumer of the GPU instancing chain
## (`tork_instancing_rd.gd` cull -> compaction -> indirect
## commands) fed by the BufferedVRAM consumer
## (`tork_vram_rd.gd` instance records).
##
## One indexed cube mesh, drawn with a single
## `draw_list_draw_indirect` over the compacted command buffer:
## no CPU readback of the visible count, zeroed tail commands
## draw nothing. The vertex shader recovers each instance via
## `visible_ids[gl_InstanceIndex]` (the compact shader stamps
## `first_instance` with the compacted slot) and fetches its
## 32-byte record — centre+half-extent, colour — from the
## BufferedVRAM slot buffer bound for this frame. That is the
## full data path: ECS-style records -> dirty-range upload ->
## GPU cull -> indirect draw, with the CPU touching none of the
## per-instance work after registration.
##
## Two targets:
## - `draw_to_scene(...)`: the harness post-opaque path — draws
##   into the scene colour/depth textures with reverse-Z depth
##   (Godot Forward+ raw depth 1 = near), so indirect cubes
##   occlude and are occluded by scene geometry correctly.
## - `draw_offscreen(...)` + `readback_pixels()`: own
##   RGBA8 + D32 target for the lavapipe self-test, where pixel
##   counts assert visible instances really rasterised and
##   culled/disabled ones did not.
##
## Shader source is embedded (vertex/fragment): the gpu/shaders
## folder is compute-only by convention and CI compiles every
## file there as compute, so graphics stages live here.
##
## Honest limits: one mesh/material, flat per-instance colour,
## no lighting/shadows — this is the indirect-draw wiring proof
## and demo path, not the production material system. Lavapipe
## pixel assertions prove rasterisation wiring, not real-GPU
## visual quality or frame cost.

## Instance record stride: vec4 centre.xyz + half-extent,
## vec4 colour.rgba (std430, matches the vertex shader struct).
const RECORD_BYTES := 32
const INDEX_COUNT := 36

const VERTEX_SHADER := """
#version 450

layout(location = 0) in vec3 position;

struct InstanceRecord {
	vec4 centre_half;
	vec4 colour;
};
layout(set = 0, binding = 0, std430) readonly buffer Records {
	InstanceRecord records[];
} rec;
layout(set = 0, binding = 1, std430) readonly buffer VisibleIds {
	uint visible_ids[];
} vis;

layout(push_constant, std430) uniform PushConstants {
	mat4 view_proj;
	vec4 params; // x: 1 = reverse-Z target (scene), 0 = standard
} pc;

layout(location = 0) out vec4 v_colour;

void main() {
	uint id = vis.visible_ids[gl_InstanceIndex];
	InstanceRecord r = rec.records[id];
	vec3 world = r.centre_half.xyz + position * r.centre_half.w;
	vec4 clip = pc.view_proj * vec4(world, 1.0);
	if (pc.params.x > 0.5) {
		// Standard [0,1] clip depth -> Godot reverse-Z
		// (raw 1 = near): depth' = 1 - depth.
		clip.z = clip.w - clip.z;
	}
	gl_Position = clip;
	v_colour = r.colour;
}
"""

const FRAGMENT_SHADER := """
#version 450

layout(location = 0) in vec4 v_colour;
layout(location = 0) out vec4 colour;

void main() {
	colour = v_colour;
}
"""

var _rd: RenderingDevice
var _shader: RID
var _vertex_buffer: RID
var _index_buffer: RID
var _vertex_array: RID
var _index_array: RID
var _vertex_format: int = -1
# framebuffer_format id -> render pipeline RID
var _pipelines: Dictionary = {}
# "vram_rid|visible_rid|vram_gen|inst_gen" -> uniform set RID.
# Generations invalidate entries whose buffers were recreated
# (RID ids can be reused after a free); stale sets are freed at
# shutdown, bounded by realloc count.
var _uniform_sets: Dictionary = {}

var _offscreen_size := Vector2i.ZERO
var _offscreen_color: RID
var _offscreen_depth: RID
var _offscreen_framebuffer: RID

var _draws: int = 0
var _last_draw_count: int = 0


## One 32-byte instance record for the BufferedVRAM mirror.
static func pack_record(centre: Vector3, half_extent: float,
		colour: Color) -> PackedByteArray:
	var out := PackedByteArray()
	out.resize(RECORD_BYTES)
	out.encode_float(0, centre.x)
	out.encode_float(4, centre.y)
	out.encode_float(8, centre.z)
	out.encode_float(12, half_extent)
	out.encode_float(16, colour.r)
	out.encode_float(20, colour.g)
	out.encode_float(24, colour.b)
	out.encode_float(28, colour.a)
	return out


func setup(rd: RenderingDevice) -> bool:
	if rd == null:
		push_error("TorkIndirectDraw: setup with null device")
		return false
	shutdown()
	_rd = rd
	var source := RDShaderSource.new()
	source.language = RenderingDevice.SHADER_LANGUAGE_GLSL
	source.source_vertex = VERTEX_SHADER
	source.source_fragment = FRAGMENT_SHADER
	var spirv := rd.shader_compile_spirv_from_source(source)
	for stage in [RenderingDevice.SHADER_STAGE_VERTEX,
			RenderingDevice.SHADER_STAGE_FRAGMENT]:
		var error := spirv.get_stage_compile_error(stage)
		if not error.is_empty():
			push_error("TorkIndirectDraw: shader stage %d: %s"
					% [stage, error])
			_rd = null
			return false
	_shader = rd.shader_create_from_spirv(spirv)
	# Unit cube corners; the record's half-extent scales them.
	var corners := PackedVector3Array([
		Vector3(-1, -1, -1), Vector3(1, -1, -1),
		Vector3(1, 1, -1), Vector3(-1, 1, -1),
		Vector3(-1, -1, 1), Vector3(1, -1, 1),
		Vector3(1, 1, 1), Vector3(-1, 1, 1),
	])
	_vertex_buffer = rd.vertex_buffer_create(
			corners.size() * 12, corners.to_byte_array())
	var indices := PackedInt32Array([
		0, 1, 2, 0, 2, 3, # back
		5, 4, 7, 5, 7, 6, # front
		4, 0, 3, 4, 3, 7, # left
		1, 5, 6, 1, 6, 2, # right
		3, 2, 6, 3, 6, 7, # top
		4, 5, 1, 4, 1, 0, # bottom
	])
	_index_buffer = rd.index_buffer_create(indices.size(),
			RenderingDevice.INDEX_BUFFER_FORMAT_UINT32,
			indices.to_byte_array())
	var attr := RDVertexAttribute.new()
	attr.binding = 0
	attr.location = 0
	attr.offset = 0
	attr.format = RenderingDevice.DATA_FORMAT_R32G32B32_SFLOAT
	attr.stride = 12
	attr.frequency = RenderingDevice.VERTEX_FREQUENCY_VERTEX
	_vertex_format = rd.vertex_format_create([attr])
	_vertex_array = rd.vertex_array_create(corners.size(),
			_vertex_format, [_vertex_buffer])
	_index_array = rd.index_array_create(_index_buffer, 0,
			indices.size())
	if not (_shader.is_valid() and _vertex_array.is_valid()
			and _index_array.is_valid()):
		push_error("TorkIndirectDraw: mesh/shader creation failed")
		shutdown()
		return false
	return true


func draws() -> int:
	return _draws


func last_draw_count() -> int:
	return _last_draw_count


func _pipeline(framebuffer_format: int, reverse_z: bool) -> RID:
	var key := "%d|%d" % [framebuffer_format, 1 if reverse_z else 0]
	if _pipelines.has(key):
		return _pipelines[key]
	var raster := RDPipelineRasterizationState.new()
	# Demo cubes are closed solids; culling off keeps winding
	# convention out of the wiring proof (depth still resolves
	# visibility). Production materials set their own state.
	raster.cull_mode = RenderingDevice.POLYGON_CULL_DISABLED
	var multisample := RDPipelineMultisampleState.new()
	multisample.sample_count = RenderingDevice.TEXTURE_SAMPLES_1
	var depth := RDPipelineDepthStencilState.new()
	depth.enable_depth_test = true
	depth.enable_depth_write = true
	depth.depth_compare_operator = \
			RenderingDevice.COMPARE_OP_GREATER if reverse_z \
			else RenderingDevice.COMPARE_OP_LESS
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
		_pipelines[key] = pipeline
	return pipeline


func _uniform_set(vram_buffer: RID, visible_ids: RID,
		vram_generation: int, instancing_generation: int) -> RID:
	var key := "%d|%d|%d|%d" % [vram_buffer.get_id(),
			visible_ids.get_id(), vram_generation,
			instancing_generation]
	if _uniform_sets.has(key):
		return _uniform_sets[key]
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0,
				RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				vram_buffer),
		TorkRdCommon.uniform(1,
				RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				visible_ids),
	], _shader, 0)
	if uniform_set.is_valid():
		_uniform_sets[key] = uniform_set
	return uniform_set




## Record the indirect draw into an existing framebuffer.
## `instancing` is a TorkInstancingRd whose cull already ran;
## `vram_buffer` is the BufferedVRAM slot committed this frame.
func _draw(framebuffer: RID, framebuffer_format: int,
		instancing, vram_buffer: RID, vram_generation: int,
		view_proj: PackedFloat32Array, reverse_z: bool,
		clear: bool, clear_colour: Color) -> bool:
	if _rd == null or not framebuffer.is_valid() \
			or not vram_buffer.is_valid() \
			or view_proj.size() != 16:
		push_error("TorkIndirectDraw: draw with invalid inputs")
		return false
	var pipeline := _pipeline(framebuffer_format, reverse_z)
	var uniform_set := _uniform_set(vram_buffer,
			instancing.visible_id_buffer(), vram_generation,
			instancing.buffer_generation())
	if not (pipeline.is_valid() and uniform_set.is_valid()):
		push_error("TorkIndirectDraw: pipeline/uniform set failed")
		return false
	var flags := RenderingDevice.DRAW_CLEAR_COLOR_0 \
			| RenderingDevice.DRAW_CLEAR_DEPTH if clear \
			else RenderingDevice.DRAW_DEFAULT_ALL
	var draw_list := _rd.draw_list_begin(framebuffer, flags,
			[clear_colour], 0.0 if reverse_z else 1.0)
	_rd.draw_list_bind_render_pipeline(draw_list, pipeline)
	_rd.draw_list_bind_uniform_set(draw_list, uniform_set, 0)
	_rd.draw_list_bind_vertex_array(draw_list, _vertex_array)
	_rd.draw_list_bind_index_array(draw_list, _index_array)
	var push := PackedFloat32Array()
	push.append_array(view_proj)
	push.append_array(PackedFloat32Array([
		1.0 if reverse_z else 0.0, 0.0, 0.0, 0.0]))
	var push_bytes := push.to_byte_array()
	_rd.draw_list_set_push_constant(draw_list, push_bytes,
			push_bytes.size())
	instancing.draw_indirect(draw_list, true)
	_rd.draw_list_end()
	_draws += 1
	_last_draw_count = instancing.last_draw_count()
	return true


## Harness post-opaque path: draw into the scene colour/depth
## (reverse-Z, no clear — scene geometry already rasterised).
func draw_to_scene(instancing, vram_buffer: RID,
		vram_generation: int, view_proj: PackedFloat32Array,
		color: RID, depth: RID) -> bool:
	if _rd == null or not color.is_valid() or not depth.is_valid():
		return false
	# Scene textures are renderer-owned and freed on resize /
	# shutdown, which auto-frees framebuffers wrapping them;
	# caching one here would double-free at teardown. Create
	# per draw and free after recording (destruction defers
	# until the recorded work completes).
	var framebuffer := _rd.framebuffer_create([color, depth])
	if not framebuffer.is_valid():
		push_error("TorkIndirectDraw: scene framebuffer failed")
		return false
	var ok := _draw(framebuffer,
			_rd.framebuffer_get_format(framebuffer),
			instancing, vram_buffer, vram_generation, view_proj,
			true, false, Color.BLACK)
	_rd.free_rid(framebuffer)
	return ok


## Self-test/demo path: draw into an own RGBA8 + D32 target
## (standard depth, cleared), read back with readback_pixels().
func draw_offscreen(instancing, vram_buffer: RID,
		vram_generation: int, view_proj: PackedFloat32Array,
		size: Vector2i = Vector2i(256, 256),
		clear_colour: Color = Color(0.05, 0.05, 0.08, 1.0)) -> bool:
	if _rd == null or size.x <= 0 or size.y <= 0:
		return false
	if size != _offscreen_size or not _offscreen_color.is_valid():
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
			push_error("TorkIndirectDraw: offscreen target failed")
			return false
		_offscreen_framebuffer = _rd.framebuffer_create(
				[_offscreen_color, _offscreen_depth])
		if not _offscreen_framebuffer.is_valid():
			push_error("TorkIndirectDraw: offscreen framebuffer failed")
			return false
	return _draw(_offscreen_framebuffer,
			_rd.framebuffer_get_format(_offscreen_framebuffer),
			instancing, vram_buffer, vram_generation, view_proj,
			false, true, clear_colour)


func _make_target(size: Vector2i, format: RenderingDevice.DataFormat,
		usage: int) -> RID:
	var fmt := RDTextureFormat.new()
	fmt.format = format
	fmt.width = size.x
	fmt.height = size.y
	fmt.usage_bits = usage \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT \
			| RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT
	return _rd.texture_create(fmt, RDTextureView.new())


## Synchronous RGBA8 readback of the offscreen target (stalls;
## tests/debug only).
func readback_pixels() -> PackedByteArray:
	if _rd == null or not _offscreen_color.is_valid():
		return PackedByteArray()
	return _rd.texture_get_data(_offscreen_color, 0)


func offscreen_size() -> Vector2i:
	return _offscreen_size


## Count pixels within `tolerance` (per channel, 0-255) of a
## colour — the self-test's rasterisation assertion.
static func count_colour(pixels: PackedByteArray, colour: Color,
		tolerance: int = 24) -> int:
	var target := [int(colour.r * 255.0), int(colour.g * 255.0),
			int(colour.b * 255.0)]
	var count := 0
	var i := 0
	while i + 3 < pixels.size():
		if absi(pixels[i] - target[0]) <= tolerance \
				and absi(pixels[i + 1] - target[1]) <= tolerance \
				and absi(pixels[i + 2] - target[2]) <= tolerance:
			count += 1
		i += 4
	return count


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


## Free everything. Call before freeing the BufferedVRAM /
## instancing buffers the cached uniform sets reference:
## freeing a buffer auto-frees its uniform sets, and freeing
## them again here would be an invalid-RID error.
func shutdown() -> void:
	if _rd == null:
		return
	_free_offscreen()
	for rid in _uniform_sets.values():
		TorkRdCommon.free_rid(_rd, rid)
	_uniform_sets.clear()
	for rid in _pipelines.values():
		TorkRdCommon.free_rid(_rd, rid)
	_pipelines.clear()
	for rid in [_vertex_array, _index_array, _vertex_buffer,
			_index_buffer, _shader]:
		TorkRdCommon.free_rid(_rd, rid)
	_vertex_array = RID()
	_index_array = RID()
	_vertex_buffer = RID()
	_index_buffer = RID()
	_shader = RID()
	_rd = null
