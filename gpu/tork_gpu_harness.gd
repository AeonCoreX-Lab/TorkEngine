class_name TorkGpuHarness
extends CompositorEffect
## TorkEngine GPU wiring harness: executes a pass list on Godot's
## RenderingDevice (the engine's one renderer).
##
## The pass list mirrors the `tork_gpu` Rust frame graph
## (modules/tork_gpu): each step is a compute dispatch with
## workgroup counts from ceiling division, and steps that read
## what an earlier step wrote carry `barrier_before`, which becomes
## `compute_list_add_barrier` — exactly the barrier steps
## `CompiledGraph` emits. Wired here:
##
##   hiz_downsample   (tork_hiz)      depth -> Hi-Z pyramid, level
##                                    by level, barrier per level
##   foliage_bend     (tork_foliage)  persistent bend-field update
##   particle_integrate (tork_particle) reads the bend field, so a
##                                    barrier precedes it
##
## The remaining standard-frame passes (ocean FFT, deform, GI,
## postfx, FSR upscale) have descriptors in the Rust preset; their
## shaders join this list as they land. FSR is the default upscale
## backend; XeSS is opt-in only and never configured here.
##
## Honest limit: this harness is CPU-reviewed and its shaders
## compile to SPIR-V, but it has not dispatched on a real GPU yet
## (the development VM has none). Device verification is queued;
## see README.md.

## Directory holding the .glsl compute shaders (Godot #[compute]
## import marker convention, as in examples/fsr_compositor).
@export var shader_dir: String = "res://shaders"
@export var enable_hiz: bool = true
@export var enable_foliage: bool = true
@export var enable_particles: bool = true

@export_group("Foliage bend field")
@export var foliage_grid: Vector2i = Vector2i(128, 128)
@export var foliage_origin: Vector2 = Vector2(-64.0, -64.0)
@export var foliage_cell_size: float = 1.0
@export var foliage_spring_k: float = 18.0
@export var foliage_damping: float = 2.5
@export var foliage_max_displacement: float = 1.5
## Up to 8 interactors: (world x, world z, radius, strength).
@export var interactors: PackedVector4Array = PackedVector4Array(
		[Vector4(0.0, 0.0, 3.0, 25.0)])

@export_group("Particles")
@export var particle_count: int = 262144
@export var particle_gravity: float = -3.0
@export var particle_drag: float = 0.4
@export var particle_sway: float = 2.0
@export var emitter_radius: float = 6.0
@export var emitter_y: float = 0.5

var _rd: RenderingDevice
var _pipelines: Dictionary = {} # pass name -> pipeline RID
var _shaders: Dictionary = {} # pass name -> shader RID

var _bend_buffer: RID
var _interactor_buffer: RID
var _foliage_uniform_set: RID
var _particle_buffer: RID
var _particle_uniform_set: RID

var _hiz_textures: Array[RID] = []
var _hiz_sizes: Array[Vector2i] = []
var _hiz_uniform_sets: Array[RID] = []
var _hiz_source_size: Vector2i = Vector2i.ZERO
var _cached_depth: RID

var _time: float = 0.0
var _last_ticks_msec: int = 0


func _init() -> void:
	# After opaque geometry: depth is final, transparents still to come.
	effect_callback_type = EFFECT_CALLBACK_TYPE_POST_OPAQUE
	access_resolved_depth = true


func _notification(what: int) -> void:
	if what == NOTIFICATION_PREDELETE and _rd != null:
		_free_all()


func _free_rid(rid: RID) -> void:
	if rid.is_valid():
		_rd.free_rid(rid)


func _free_all() -> void:
	for rid in _hiz_uniform_sets:
		_free_rid(rid)
	for rid in _hiz_textures:
		_free_rid(rid)
	_hiz_uniform_sets.clear()
	_hiz_textures.clear()
	_hiz_sizes.clear()
	_free_rid(_foliage_uniform_set)
	_free_rid(_particle_uniform_set)
	_free_rid(_bend_buffer)
	_free_rid(_interactor_buffer)
	_free_rid(_particle_buffer)
	for rid in _pipelines.values():
		_free_rid(rid)
	for rid in _shaders.values():
		_free_rid(rid)
	_pipelines.clear()
	_shaders.clear()


## Hi-Z pyramid level texture (level 0 = half resolution), for
## occlusion tests / debug views. Invalid until the first frame.
func get_hiz_texture(level: int) -> RID:
	if level >= 0 and level < _hiz_textures.size():
		return _hiz_textures[level]
	return RID()


func get_hiz_level_count() -> int:
	return _hiz_textures.size()


## Persistent particle storage buffer (32 bytes per particle:
## pos_life vec4 + vel_size vec4), for render-side instancing.
func get_particle_buffer() -> RID:
	return _particle_buffer


## Persistent foliage bend buffer (16 bytes per cell:
## displacement xz + velocity xz), for foliage vertex shaders.
func get_bend_buffer() -> RID:
	return _bend_buffer


func _compile_compute(path: String) -> RID:
	var source_text := FileAccess.get_file_as_string(path)
	if source_text.is_empty():
		push_error("TorkGpu: cannot read shader %s" % path)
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
		push_error("TorkGpu: shader %s failed to compile: %s" % [path, error])
		return RID()
	return _rd.shader_create_from_spirv(spirv)


func _ensure_pipeline(pass_name: String, shader_file: String) -> bool:
	if _pipelines.has(pass_name):
		return true
	var shader := _compile_compute(shader_dir.path_join(shader_file))
	if not shader.is_valid():
		return false
	var pipeline := _rd.compute_pipeline_create(shader)
	if not pipeline.is_valid():
		_rd.free_rid(shader)
		return false
	_shaders[pass_name] = shader
	_pipelines[pass_name] = pipeline
	return true


func _uniform(binding: int, type: RenderingDevice.UniformType, rid: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.binding = binding
	uniform.uniform_type = type
	uniform.add_id(rid)
	return uniform


func _ensure_simulation_buffers() -> bool:
	var cells := foliage_grid.x * foliage_grid.y
	if (enable_foliage or enable_particles) and not _bend_buffer.is_valid():
		# Zero-filled: displacement and velocity start at rest.
		_bend_buffer = _rd.storage_buffer_create(cells * 16)
		_interactor_buffer = _rd.uniform_buffer_create(8 * 16)
		if not _bend_buffer.is_valid() or not _interactor_buffer.is_valid():
			return false
	if enable_foliage and not _foliage_uniform_set.is_valid():
		if not _ensure_pipeline("foliage_bend", "foliage_bend.glsl"):
			return false
		_foliage_uniform_set = _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _bend_buffer),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, _interactor_buffer),
		], _shaders["foliage_bend"], 0)
		if not _foliage_uniform_set.is_valid():
			return false
	if enable_particles and not _particle_buffer.is_valid():
		# Zero-filled: life = 0, so every particle respawns frame one.
		_particle_buffer = _rd.storage_buffer_create(particle_count * 32)
		if not _particle_buffer.is_valid():
			return false
	if enable_particles and not _particle_uniform_set.is_valid():
		if not _ensure_pipeline("particle_integrate", "particle_integrate.glsl"):
			return false
		_particle_uniform_set = _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _particle_buffer),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, _bend_buffer),
		], _shaders["particle_integrate"], 0)
		if not _particle_uniform_set.is_valid():
			return false
	return true


## (Re)build the Hi-Z pyramid textures and uniform sets when the
## render size or the depth buffer RID changes.
func _ensure_hiz(depth: RID, internal_size: Vector2i) -> bool:
	if not _ensure_pipeline("hiz_downsample", "hiz_downsample.glsl"):
		return false
	if internal_size == _hiz_source_size and depth == _cached_depth \
			and not _hiz_uniform_sets.is_empty():
		return true
	for rid in _hiz_uniform_sets:
		_free_rid(rid)
	_hiz_uniform_sets.clear()
	if internal_size != _hiz_source_size:
		for rid in _hiz_textures:
			_free_rid(rid)
		_hiz_textures.clear()
		_hiz_sizes.clear()
		var size := Vector2i(maxi(internal_size.x / 2, 1), maxi(internal_size.y / 2, 1))
		while true:
			var format := RDTextureFormat.new()
			format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
			format.width = size.x
			format.height = size.y
			format.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT \
					| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
			var texture := _rd.texture_create(format, RDTextureView.new())
			if not texture.is_valid():
				return false
			_hiz_textures.append(texture)
			_hiz_sizes.append(size)
			if size == Vector2i.ONE:
				break
			size = Vector2i(maxi(size.x / 2, 1), maxi(size.y / 2, 1))
		_hiz_source_size = internal_size
	for level in _hiz_textures.size():
		var src := depth if level == 0 else _hiz_textures[level - 1]
		var uniform_set := _rd.uniform_set_create([
			_uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, src),
			_uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE, _hiz_textures[level]),
		], _shaders["hiz_downsample"], 0)
		if not uniform_set.is_valid():
			return false
		_hiz_uniform_sets.append(uniform_set)
	_cached_depth = depth
	return true


## Ceiling-division workgroup count, mirroring
## tork_gpu::dispatch_groups.
func _groups(extent: Vector3i, workgroup: Vector3i) -> Vector3i:
	return Vector3i(
			int(ceil(float(extent.x) / float(workgroup.x))),
			int(ceil(float(extent.y) / float(workgroup.y))),
			int(ceil(float(extent.z) / float(workgroup.z))))


func _step(pass_name: String, uniform_set: RID, push: PackedByteArray,
		groups: Vector3i, barrier_before: bool) -> Dictionary:
	return {
		"name": pass_name,
		"pipeline": _pipelines[pass_name],
		"uniform_set": uniform_set,
		"push": push,
		"groups": groups,
		"barrier_before": barrier_before,
	}


## Build this frame's pass list in tork_gpu schedule order.
func _build_pass_list(depth: RID, internal_size: Vector2i, dt: float) -> Array:
	var steps: Array = []
	if enable_hiz and _ensure_hiz(depth, internal_size):
		for level in _hiz_textures.size():
			var src_size := internal_size if level == 0 else _hiz_sizes[level - 1]
			var dst_size := _hiz_sizes[level]
			# Level 0 converts Godot reverse-Z depth to the tork_hiz
			# convention; later levels read the pyramid as-is.
			var push := PackedFloat32Array([
				float(src_size.x), float(src_size.y),
				float(dst_size.x), float(dst_size.y),
				1.0 if level == 0 else 0.0, 0.0,
			]).to_byte_array()
			steps.append(_step("hiz_downsample", _hiz_uniform_sets[level], push,
					_groups(Vector3i(dst_size.x, dst_size.y, 1), Vector3i(8, 8, 1)),
					level > 0))
	if enable_foliage:
		var cells := foliage_grid.x * foliage_grid.y
		var push := PackedFloat32Array([
			dt, float(cells), float(foliage_grid.x),
			foliage_origin.x, foliage_origin.y, foliage_cell_size,
			foliage_spring_k, foliage_damping,
			float(mini(interactors.size(), 8)), foliage_max_displacement,
		]).to_byte_array()
		steps.append(_step("foliage_bend", _foliage_uniform_set, push,
				_groups(Vector3i(cells, 1, 1), Vector3i(64, 1, 1)), false))
	if enable_particles:
		var push := PackedFloat32Array([
			dt, float(particle_count), particle_gravity, particle_drag, _time,
			float(foliage_grid.x), float(foliage_grid.y),
			foliage_origin.x, foliage_origin.y, foliage_cell_size,
			particle_sway, emitter_radius, emitter_y,
		]).to_byte_array()
		# Reads the bend buffer foliage_bend just wrote: barrier,
		# as the frame graph schedules it.
		steps.append(_step("particle_integrate", _particle_uniform_set, push,
				_groups(Vector3i(particle_count, 1, 1), Vector3i(64, 1, 1)),
				enable_foliage))
	return steps


func _upload_interactors() -> void:
	if not _interactor_buffer.is_valid():
		return
	var data := PackedFloat32Array()
	data.resize(8 * 4)
	for i in mini(interactors.size(), 8):
		var item := interactors[i]
		data[i * 4 + 0] = item.x
		data[i * 4 + 1] = item.y
		data[i * 4 + 2] = item.z
		data[i * 4 + 3] = item.w
	_rd.buffer_update(_interactor_buffer, 0, data.size() * 4, data.to_byte_array())


func _render_callback(callback_type: int, render_data: RenderData) -> void:
	if callback_type != EFFECT_CALLBACK_TYPE_POST_OPAQUE:
		return
	_rd = RenderingServer.get_rendering_device()
	if _rd == null:
		return # Compatibility renderer: no RenderingDevice, no passes.
	var buffers := render_data.get_render_scene_buffers() as RenderSceneBuffersRD
	if buffers == null:
		return
	var internal_size := buffers.get_internal_size()
	if internal_size.x == 0 or internal_size.y == 0:
		return
	var depth := buffers.get_depth_texture()
	if enable_hiz and not depth.is_valid():
		return
	if not _ensure_simulation_buffers():
		return

	var now := Time.get_ticks_msec()
	var dt := 1.0 / 60.0
	if _last_ticks_msec > 0:
		dt = clampf(float(now - _last_ticks_msec) / 1000.0, 1.0 / 240.0, 1.0 / 20.0)
	_last_ticks_msec = now
	_time += dt

	_upload_interactors()
	var steps := _build_pass_list(depth, internal_size, dt)
	if steps.is_empty():
		return

	# Execute the pass list: one compute list, barriers exactly
	# where the frame graph put barrier steps.
	var compute_list := _rd.compute_list_begin()
	for step in steps:
		if step["barrier_before"]:
			_rd.compute_list_add_barrier(compute_list)
		_rd.compute_list_bind_compute_pipeline(compute_list, step["pipeline"])
		_rd.compute_list_bind_uniform_set(compute_list, step["uniform_set"], 0)
		var push: PackedByteArray = step["push"]
		_rd.compute_list_set_push_constant(compute_list, push, push.size())
		var groups: Vector3i = step["groups"]
		_rd.compute_list_dispatch(compute_list, groups.x, groups.y, groups.z)
	_rd.compute_list_end()
