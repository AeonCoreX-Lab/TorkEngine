class_name TorkFsrCompositorEffect
extends CompositorEffect
## TorkEngine FSR compositor pass (example harness).
##
## Real RenderingDevice wiring: post-transparent callback, motion
## vectors requested, resolved colour/depth access, two compute
## dispatches (reactive mask + sharpening, then blit back) with
## uniform sets rebuilt whenever Godot reallocates the buffers.
##
## The canonical pass logic (quality modes, dynamic resolution,
## jitter, parameter validation, descriptor) lives in the Rust
## crate `modules/tork_upscale`; this script mirrors only what the
## dispatch needs. GDScript here is throwaway harness code per
## TorkEngine rules — the engine implementation will be Rust.
##
## Honest limit: this does not dispatch AMD FSR 3.1. That needs
## the FidelityFX SDK Vulkan backend on a native RenderingDevice
## handle (GDExtension), which is queued. Until then the temporal
## upscale stage is Godot's built-in FSR2 viewport scaling and
## this pass does the reactive-mask + sharpening work around it.
## See README.md.

## RCAS-style sharpening strength, same 0..1 scale as
## `rendering/scaling_3d/fsr_sharpness` and tork_upscale.
@export_range(0.0, 1.0) var sharpness: float = 0.2
## Reactive-mask influence, 0..1 (tork_upscale reactive_mask_scale).
@export_range(0.0, 1.0) var reactive_scale: float = 1.0
## Camera planes for depth linearisation in the shader. Keep in
## sync with the Camera3D near/far.
@export var camera_near: float = 0.05
@export var camera_far: float = 4000.0

var _rd: RenderingDevice
var _sharpen_shader: RID
var _sharpen_pipeline: RID
var _blit_shader: RID
var _blit_pipeline: RID
var _sharpen_uniform_set: RID
var _blit_uniform_set: RID
var _cached_rids: Array[RID] = []
var _frame: int = 0


func _init() -> void:
	effect_callback_type = EFFECT_CALLBACK_TYPE_POST_TRANSPARENT
	needs_motion_vectors = true
	access_resolved_color = true
	access_resolved_depth = true


func _notification(what: int) -> void:
	if what == NOTIFICATION_PREDELETE and _rd != null:
		for rid in [_sharpen_uniform_set, _blit_uniform_set, _sharpen_pipeline,
				_blit_pipeline, _sharpen_shader, _blit_shader]:
			if rid.is_valid():
				_rd.free_rid(rid)


func _compile_compute(path: String) -> RID:
	var source_text := FileAccess.get_file_as_string(path)
	if source_text.is_empty():
		push_error("TorkFsr: cannot read shader %s" % path)
		return RID()
	# The .glsl files carry Godot's #[compute] import marker; the
	# runtime compiler wants raw GLSL.
	source_text = source_text.replace("#[compute]", "")
	var source := RDShaderSource.new()
	source.language = RenderingDevice.SHADER_LANGUAGE_GLSL
	source.source_compute = source_text
	var spirv := _rd.shader_compile_spirv_from_source(source)
	var error := spirv.get_stage_compile_error(RenderingDevice.SHADER_STAGE_COMPUTE)
	if not error.is_empty():
		push_error("TorkFsr: shader %s failed to compile: %s" % [path, error])
		return RID()
	return _rd.shader_create_from_spirv(spirv)


func _ensure_pipelines() -> bool:
	if _sharpen_pipeline.is_valid() and _blit_pipeline.is_valid():
		return true
	_sharpen_shader = _compile_compute("res://shaders/fsr_sharpen.glsl")
	_blit_shader = _compile_compute("res://shaders/fsr_blit.glsl")
	if not _sharpen_shader.is_valid() or not _blit_shader.is_valid():
		return false
	_sharpen_pipeline = _rd.compute_pipeline_create(_sharpen_shader)
	_blit_pipeline = _rd.compute_pipeline_create(_blit_shader)
	return _sharpen_pipeline.is_valid() and _blit_pipeline.is_valid()


func _uniform(binding: int, type: RenderingDevice.UniformType, rid: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.binding = binding
	uniform.uniform_type = type
	uniform.add_id(rid)
	return uniform


## Rebuild uniform sets when any buffer RID changed (resize,
## quality-mode switch, DRS adjustment). Returns false if the
## buffers are not ready this frame.
func _ensure_uniform_sets(buffers: RenderSceneBuffersRD, internal_size: Vector2i) -> bool:
	var color := buffers.get_color_texture()
	var depth := buffers.get_depth_texture()
	var velocity := buffers.get_velocity_texture()
	if not color.is_valid() or not depth.is_valid() or not velocity.is_valid():
		return false
	# Pass-owned textures, recreated by Godot when the internal
	# size changes (same context/name, discardable).
	var sharpened := buffers.create_texture(
			&"tork_fsr", &"sharpened",
			RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT,
			RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT
					| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT,
			RenderingDevice.TEXTURE_SAMPLES_1,
			internal_size, 1, 1, false, true)
	var reactive := buffers.create_texture(
			&"tork_fsr", &"reactive_mask",
			RenderingDevice.DATA_FORMAT_R8_UNORM,
			RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT
					| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT,
			RenderingDevice.TEXTURE_SAMPLES_1,
			internal_size, 1, 1, false, true)
	var rids: Array[RID] = [color, depth, velocity, sharpened, reactive]
	if rids == _cached_rids and _sharpen_uniform_set.is_valid():
		return true
	if _sharpen_uniform_set.is_valid():
		_rd.free_rid(_sharpen_uniform_set)
	if _blit_uniform_set.is_valid():
		_rd.free_rid(_blit_uniform_set)
	_sharpen_uniform_set = _rd.uniform_set_create([
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, color),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_TEXTURE, depth),
		_uniform(2, RenderingDevice.UNIFORM_TYPE_TEXTURE, velocity),
		_uniform(3, RenderingDevice.UNIFORM_TYPE_IMAGE, sharpened),
		_uniform(4, RenderingDevice.UNIFORM_TYPE_IMAGE, reactive),
	], _sharpen_shader, 0)
	_blit_uniform_set = _rd.uniform_set_create([
		_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, sharpened),
		_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, color),
	], _blit_shader, 0)
	_cached_rids = rids
	return _sharpen_uniform_set.is_valid() and _blit_uniform_set.is_valid()


func _render_callback(callback_type: int, render_data: RenderData) -> void:
	if callback_type != EFFECT_CALLBACK_TYPE_POST_TRANSPARENT:
		return
	_rd = RenderingServer.get_rendering_device()
	if _rd == null:
		return # Compatibility renderer: no RenderingDevice, no pass.
	var buffers := render_data.get_render_scene_buffers() as RenderSceneBuffersRD
	if buffers == null:
		return
	var internal_size := buffers.get_internal_size()
	var target_size := buffers.get_target_size()
	if internal_size.x == 0 or internal_size.y == 0:
		return
	if not _ensure_pipelines() or not _ensure_uniform_sets(buffers, internal_size):
		return
	_frame += 1

	# Push constants: subset of the tork_upscale descriptor layout,
	# see shaders/fsr_sharpen.glsl. Motion vectors in Godot's
	# velocity buffer are NDC-space, so scale by internal size to
	# get pixels/frame. Flags: bit1 = reverse-Z depth (Forward+).
	var push := PackedFloat32Array([
		float(internal_size.x), float(internal_size.y),
		float(target_size.x), float(target_size.y),
		clampf(sharpness, 0.0, 1.0), clampf(reactive_scale, 0.0, 1.0),
		float(internal_size.x), float(internal_size.y),
		camera_near, camera_far, 2.0,
	]).to_byte_array()

	var groups_x := int(ceil(float(internal_size.x) / 8.0))
	var groups_y := int(ceil(float(internal_size.y) / 8.0))

	var compute_list := _rd.compute_list_begin()
	_rd.compute_list_bind_compute_pipeline(compute_list, _sharpen_pipeline)
	_rd.compute_list_bind_uniform_set(compute_list, _sharpen_uniform_set, 0)
	_rd.compute_list_set_push_constant(compute_list, push, push.size())
	_rd.compute_list_dispatch(compute_list, groups_x, groups_y, 1)
	# The blit reads what the sharpening pass wrote: explicit
	# barrier between the two dispatches.
	_rd.compute_list_add_barrier(compute_list)
	_rd.compute_list_bind_compute_pipeline(compute_list, _blit_pipeline)
	_rd.compute_list_bind_uniform_set(compute_list, _blit_uniform_set, 0)
	_rd.compute_list_dispatch(compute_list, groups_x, groups_y, 1)
	_rd.compute_list_end()
