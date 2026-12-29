class_name TorkInstancingRd
extends RefCounted
## GPU instancing + instance culling on Godot's RenderingDevice —
## the executor half of `tork_hiz::instance` (CPU reference,
## buffer contract and tier budgets there; compute dispatch
## here).
##
## Chain per cull: `instance_cull` (frustum AABB + Hi-Z
## occlusion, one thread per instance) -> `instance_scan`
## (prefix sum over workgroup visible counts) ->
## `instance_compact` (deterministic scatter of
## VkDrawIndexedIndirectCommands + visible instance IDs, input
## order) -> `instance_clear_tail` (zero commands past the
## visible count). The output indirect buffer can be submitted
## with `draw_list_draw_indirect` for `instance_count` commands
## with no CPU readback of the visible count; empty tail
## commands draw nothing.
##
## Instance records are 64 bytes (see pack_instance); upload
## once with upload_instances, then patch movement with
## update_instances (dirty-range coalescing, the
## tork_bridge::upload contract). The Hi-Z pyramid is either
## the harness's level textures (set_hiz_levels, bound directly
## as the cull shader's texture array — ceiling-division levels
## keep odd-sized edges conservative, which one mipmapped
## texture would not) or built here from a depth texture
## (build_hiz_from_depth, same hiz_downsample chain the
## harness runs). In a real renderer
## the pyramid is the previous frame's — one frame of latency,
## covered by the conservative bias + re-test.
##
## Tier gating mirrors tork_hiz::CullBudget: apply_tier caps
## tested instances and sampled Hi-Z levels (mobile 65,536 / 4
## levels, balanced 262,144 / 6, desktop 1,048,576 / full).
## Instances past the cap are not drawn and are reported as
## overflow in readback()/last_overflow, never silently lost.
##
## Honest limits: lavapipe readback in CI proves wiring + data
## parity with the CPU reference, not real-GPU performance.
## The scene-draw consumer is tork_indirect_draw_rd.gd (vertex
## array + pipeline + per-instance record fetch via visible_ids,
## drawn into the scene colour/depth by the harness and into an
## offscreen target by the self-test). The pyramid base size
## must match the cull viewport (the harness builds it at
## internal size).

const CULL_SHADER := "instance_cull.glsl"
const SCAN_SHADER := "instance_scan.glsl"
const COMPACT_SHADER := "instance_compact.glsl"
const CLEAR_TAIL_SHADER := "instance_clear_tail.glsl"
const HIZ_SHADER := "hiz_downsample.glsl"

const INSTANCE_BYTES := 64
const COMMAND_BYTES := 20
const PARAMS_BYTES := 192
const WORKGROUP := 256

const FLAG_DISABLED := 1
const FLAG_NO_CULL := 2
const FLAG_NO_OCCLUSION := 4

const MODE_OFF := 0
const MODE_FRUSTUM_ONLY := 1
const MODE_FRUSTUM_AND_HIZ := 2

# tork_hiz::CullBudget values.
const TIERS := {
	"mobile": [65536, 4],
	"low": [65536, 4],
	"balanced": [262144, 6],
	"medium": [262144, 6],
	"desktop": [1048576, 99],
	"all-on": [1048576, 99],
}

var _rd: RenderingDevice
var _shader_dir: String = "res://shaders"
var _pipelines: Dictionary = {} # name -> {shader, pipeline}
var _sets: Dictionary = {} # name -> {sig, set}

var _capacity: int = 0
var _generation: int = 0 # bumped when buffers are recreated
var _instance_count: int = 0
var _last_count: int = 0
var last_overflow: int = 0
var _max_instances: int = 1048576
var _max_hiz_levels: int = 99

var _instances: RID
var _params: RID
var _flags: RID
var _group_counts: RID
var _group_offsets: RID
var _indirect: RID
var _visible_ids: RID
var _visible_count: RID
var _stats: RID

var _hiz_textures: Array = [] # pyramid levels, level 0 first
var _hiz_sizes: Array = []
var _owned_level_textures: Array[RID] = []
var _dummy_hiz: RID


func setup(rd: RenderingDevice, shader_dir: String = "res://shaders") -> void:
	_rd = rd
	_shader_dir = shader_dir


## Tier budget (tork_hiz::CullBudget::for_tier_name). Unknown
## names take the desktop budget, matching harness apply_tier.
func apply_tier(tier: String) -> void:
	var budget: Array = TIERS.get(tier, TIERS["desktop"])
	_max_instances = int(budget[0])
	_max_hiz_levels = int(budget[1])


func max_instances() -> int:
	return _max_instances


func instance_count() -> int:
	return _instance_count


## Instances tested by the last cull (commands submitted by
## draw_indirect, zeroed tail included).
func last_draw_count() -> int:
	return _last_count


## Bumped whenever the buffer set is recreated (capacity grow),
## so uniform-set caches keyed on buffer RIDs can invalidate.
func buffer_generation() -> int:
	return _generation


# --- packing (byte-identical to tork_hiz::instance) ---

## One 64-byte GpuInstance record. ids = [instance_id, mesh_id,
## material_id, transform_index].
static func pack_instance(aabb_min: Vector3, aabb_max: Vector3,
		flags: int, index_count: int, first_index: int,
		vertex_offset: int, instance_count: int,
		ids: Array) -> PackedByteArray:
	var mn := Vector3(minf(aabb_min.x, aabb_max.x),
			minf(aabb_min.y, aabb_max.y), minf(aabb_min.z, aabb_max.z))
	var mx := Vector3(maxf(aabb_min.x, aabb_max.x),
			maxf(aabb_min.y, aabb_max.y), maxf(aabb_min.z, aabb_max.z))
	var half := (mx - mn) * 0.5
	var out := PackedByteArray()
	out.resize(INSTANCE_BYTES)
	out.encode_float(0, mn.x)
	out.encode_float(4, mn.y)
	out.encode_float(8, mn.z)
	out.encode_float(12, half.length())
	out.encode_float(16, mx.x)
	out.encode_float(20, mx.y)
	out.encode_float(24, mx.z)
	out.encode_u32(28, flags)
	out.encode_u32(32, index_count)
	out.encode_u32(36, first_index)
	out.encode_s32(40, vertex_offset)
	out.encode_u32(44, instance_count)
	for i in 4:
		out.encode_u32(48 + i * 4, int(ids[i]) if i < ids.size() else 0)
	return out


## Dirty-range coalescing in instance units (tork_hiz
## upload_ranges / tork_bridge::upload contract): returns
## Array[Vector2i] of (first_instance, instance_count) ranges,
## sorted and non-overlapping; ranges separated by at most
## `gap` unchanged instances merge.
static func coalesce_ranges(changed: PackedInt32Array,
		count: int, gap: int) -> Array:
	var idx: Array[int] = []
	for i in changed:
		if i >= 0 and i < count:
			idx.append(i)
	idx.sort()
	var ranges: Array = []
	for i in idx:
		if not ranges.is_empty():
			var last: Vector2i = ranges[ranges.size() - 1]
			var end := last.x + last.y
			if i < end:
				continue # duplicate / already covered
			if i <= end + gap:
				ranges[ranges.size() - 1] = Vector2i(last.x, i + 1 - last.x)
				continue
		ranges.append(Vector2i(i, 1))
	return ranges


## Six frustum planes (left, right, bottom, top, near, far) as
## PackedVector4Array from a column-major view-projection
## (16 floats), Vulkan clip space — tork_hiz::FrustumPlanes.
static func frustum_planes(view_proj: PackedFloat32Array) -> PackedVector4Array:
	var row := func(i: int) -> Vector4:
		return Vector4(view_proj[i], view_proj[4 + i],
				view_proj[8 + i], view_proj[12 + i])
	var r0: Vector4 = row.call(0)
	var r1: Vector4 = row.call(1)
	var r2: Vector4 = row.call(2)
	var r3: Vector4 = row.call(3)
	var raw := [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2]
	var planes := PackedVector4Array()
	for p in raw:
		var len := Vector3(p.x, p.y, p.z).length()
		if is_finite(len) and len > 1e-12:
			planes.append(p / len)
		else:
			planes.append(Vector4(0, 0, 0, INF))
	return planes


## The 192-byte CullParams block (tork_hiz::CullParams::pack).
static func pack_params(view_proj: PackedFloat32Array,
		viewport: Vector2i, bias: float, mode: int,
		max_hiz_level: int, count: int) -> PackedByteArray:
	var out := PackedByteArray()
	out.resize(PARAMS_BYTES)
	for i in 16:
		out.encode_float(i * 4, view_proj[i])
	var planes := frustum_planes(view_proj)
	for p in 6:
		out.encode_float(64 + p * 16, planes[p].x)
		out.encode_float(68 + p * 16, planes[p].y)
		out.encode_float(72 + p * 16, planes[p].z)
		out.encode_float(76 + p * 16, planes[p].w)
	out.encode_u32(160, count)
	out.encode_u32(164, mode)
	out.encode_u32(168, max_hiz_level)
	out.encode_float(176, float(viewport.x))
	out.encode_float(180, float(viewport.y))
	out.encode_float(184, maxf(bias, 0.0) if is_finite(bias) else 0.0)
	return out


## Column-major view-projection floats from a Godot camera
## transform + Projection, converted to the tork_hiz Mat4
## convention (NDC z in [0, 1], +y up). Godot's Projection is
## OpenGL-style (NDC z in [-1, 1]; the renderer remaps for
## Vulkan internally), so each column's z is remapped
## z' = 0.5*z + 0.5*w here — without it the near plane and
## Hi-Z depth comparison would both be wrong. The Vulkan
## framebuffer y-flip is the viewport's, not baked in.
static func view_projection(cam_transform: Transform3D,
		projection: Projection) -> PackedFloat32Array:
	var view := cam_transform.affine_inverse()
	# Projection columns are Vector4s; build the 4x4 product
	# projection * view in column-major order.
	var cols := [projection.x, projection.y, projection.z, projection.w]
	var basis := view.basis
	var origin := view.origin
	var view_cols := [
		Vector4(basis.x.x, basis.x.y, basis.x.z, 0.0),
		Vector4(basis.y.x, basis.y.y, basis.y.z, 0.0),
		Vector4(basis.z.x, basis.z.y, basis.z.z, 0.0),
		Vector4(origin.x, origin.y, origin.z, 1.0),
	]
	var out := PackedFloat32Array()
	out.resize(16)
	for c in 4:
		var v: Vector4 = view_cols[c]
		var col: Vector4 = cols[0] * v.x + cols[1] * v.y \
				+ cols[2] * v.z + cols[3] * v.w
		out[c * 4] = col.x
		out[c * 4 + 1] = col.y
		out[c * 4 + 2] = col.z * 0.5 + col.w * 0.5
		out[c * 4 + 3] = col.w
	return out


# --- buffers / upload ---

func _groups(count: int) -> int:
	return maxi((count + WORKGROUP - 1) / WORKGROUP, 1)


## Allocate (or grow) the instance + output buffers. Grow-only:
## shrinking is a shutdown + setup, so per-frame calls are free.
func set_capacity(capacity: int) -> bool:
	capacity = clampi(capacity, 1, 1048576)
	if capacity <= _capacity and _instances.is_valid():
		return true
	_free_buffers()
	_capacity = capacity
	var groups := _groups(capacity)
	_instances = _rd.storage_buffer_create(capacity * INSTANCE_BYTES)
	_params = _rd.storage_buffer_create(PARAMS_BYTES)
	_flags = _rd.storage_buffer_create(capacity * 4)
	_group_counts = _rd.storage_buffer_create(groups * 4)
	_group_offsets = _rd.storage_buffer_create(groups * 4)
	# DISPATCH_INDIRECT usage is what makes this buffer legal
	# as a draw_list_draw_indirect argument on strict drivers;
	# a plain storage buffer there is a validation error.
	_indirect = _rd.storage_buffer_create(capacity * COMMAND_BYTES,
			PackedByteArray(),
			RenderingDevice.STORAGE_BUFFER_USAGE_DISPATCH_INDIRECT)
	_visible_ids = _rd.storage_buffer_create(capacity * 4)
	_visible_count = _rd.storage_buffer_create(4)
	_stats = _rd.storage_buffer_create(16)
	return _instances.is_valid() and _indirect.is_valid()


## Full upload of `count` packed instance records (64 B each).
func upload_instances(packed: PackedByteArray, count: int) -> bool:
	if count < 0 or packed.size() < count * INSTANCE_BYTES:
		push_error("TorkInstancing: packed size %d < %d instances"
				% [packed.size(), count])
		return false
	if count > 0 and not set_capacity(count):
		return false
	if count > 0:
		_rd.buffer_update(_instances, 0, count * INSTANCE_BYTES,
				packed.slice(0, count * INSTANCE_BYTES))
	_instance_count = count
	return true


## Partial upload: `packed_all` is the caller's full record
## array; only the coalesced dirty ranges cross to the GPU.
## Past half the buffer dirty, one full upload wins (the
## tork_bridge::upload threshold rule).
func update_instances(changed: PackedInt32Array,
		packed_all: PackedByteArray, gap: int = 4) -> int:
	if _instance_count == 0 or changed.is_empty():
		return 0
	if packed_all.size() < _instance_count * INSTANCE_BYTES:
		push_error("TorkInstancing: packed_all too small for update")
		return 0
	var ranges := coalesce_ranges(changed, _instance_count, gap)
	var dirty := 0
	for r in ranges:
		dirty += (r as Vector2i).y
	if dirty * 2 >= _instance_count:
		_rd.buffer_update(_instances, 0,
				_instance_count * INSTANCE_BYTES,
				packed_all.slice(0, _instance_count * INSTANCE_BYTES))
		return _instance_count * INSTANCE_BYTES
	var bytes := 0
	for r in ranges:
		var range_v: Vector2i = r
		var offset := range_v.x * INSTANCE_BYTES
		var length := range_v.y * INSTANCE_BYTES
		_rd.buffer_update(_instances, offset, length,
				packed_all.slice(offset, offset + length))
		bytes += length
	return bytes


# --- Hi-Z pyramid ---

## Adopt pyramid level textures (e.g. the harness's
## get_hiz_texture(level) chain). Bound directly as the cull
## shader's 12-slot texture array; unused slots repeat the
## coarsest level. Level 0 may be half resolution (the harness
## builds it that way): the footprint mip choice then lands one
## level coarser than the CPU reference, which is conservative
## (max over a superset footprint), never wrong.
func set_hiz_levels(textures: Array, sizes: Array) -> bool:
	if textures.is_empty() or textures.size() != sizes.size():
		push_error("TorkInstancing: hiz levels/sizes mismatch")
		return false
	_hiz_textures = textures.duplicate()
	_hiz_sizes = sizes.duplicate()
	return true


## Build the pyramid from a depth texture with the same
## hiz_downsample chain the harness runs (level 0 converts
## Godot reverse-Z when `reverse_z`), then adopt it.
func build_hiz_from_depth(depth: RID, size: Vector2i,
		reverse_z: bool = true) -> bool:
	var entry := _pipeline("hiz_downsample", HIZ_SHADER)
	if entry.is_empty() or not depth.is_valid() \
			or size.x <= 0 or size.y <= 0:
		return false
	for rid in _owned_level_textures:
		TorkRdCommon.free_rid(_rd, rid)
	_owned_level_textures.clear()
	var sizes: Array = []
	# Level 0 is the half-resolution downsample, exactly as the
	# harness builds it (hiz_downsample reads a 2x2 footprint).
	var level_size := Vector2i(maxi((size.x + 1) / 2, 1),
			maxi((size.y + 1) / 2, 1))
	while _owned_level_textures.size() < mini(_max_hiz_levels, 12):
		var tex := TorkRdCommon.make_texture(_rd, level_size.x,
				level_size.y, RenderingDevice.DATA_FORMAT_R32_SFLOAT)
		if not tex.is_valid():
			return false
		_owned_level_textures.append(tex)
		sizes.append(level_size)
		if level_size == Vector2i.ONE:
			break
		level_size = Vector2i(maxi((level_size.x + 1) / 2, 1),
				maxi((level_size.y + 1) / 2, 1))
	for level in _owned_level_textures.size():
		var src: RID = depth if level == 0 \
				else _owned_level_textures[level - 1]
		var src_size: Vector2i = size if level == 0 else sizes[level - 1]
		var dst_size: Vector2i = sizes[level]
		var uniforms := [
			TorkRdCommon.uniform(0,
					RenderingDevice.UNIFORM_TYPE_TEXTURE, src),
			TorkRdCommon.uniform(1,
					RenderingDevice.UNIFORM_TYPE_IMAGE,
					_owned_level_textures[level]),
		]
		var uniform_set := _cached_set("hiz_level_%d" % level,
				entry["shader"], uniforms)
		var push := PackedFloat32Array([
			float(src_size.x), float(src_size.y),
			float(dst_size.x), float(dst_size.y),
			1.0 if (reverse_z and level == 0) else 0.0, 0.0,
		]).to_byte_array()
		var groups := TorkRdCommon.groups_for(
				Vector3i(dst_size.x, dst_size.y, 1), Vector3i(8, 8, 1))
		TorkRdCommon.dispatch(_rd, entry["pipeline"], uniform_set,
				groups, push, level > 0)
	return set_hiz_levels(_owned_level_textures, sizes)


func _dummy() -> RID:
	if not _dummy_hiz.is_valid():
		# Far depth everywhere: occludes nothing.
		var data := PackedFloat32Array([1.0]).to_byte_array()
		_dummy_hiz = TorkRdCommon.make_texture(_rd, 1, 1,
				RenderingDevice.DATA_FORMAT_R32_SFLOAT, data)
	return _dummy_hiz


# --- cull dispatch ---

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


func _cached_set(name: String, shader: RID, uniforms: Array) -> RID:
	var sig := name
	for u in uniforms:
		sig += "|" + str((u as RDUniform).get_ids())
	if _sets.has(name) and _sets[name]["sig"] == sig:
		return _sets[name]["set"]
	if _sets.has(name):
		TorkRdCommon.free_rid(_rd, _sets[name]["set"])
	var uniform_set := _rd.uniform_set_create(uniforms, shader, 0)
	_sets[name] = {"sig": sig, "set": uniform_set}
	return uniform_set


func _storage(binding: int, rid: RID) -> RDUniform:
	return TorkRdCommon.uniform(binding,
			RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, rid)


## Run the cull chain. `view_proj` is 16 column-major floats
## (view_projection() builds one); viewport must match the
## pyramid base size. Returns false without dispatching on
## invalid input; a zero instance count is a valid no-op.
func cull(view_proj: PackedFloat32Array, viewport: Vector2i,
		bias: float = 0.0, mode: int = MODE_FRUSTUM_AND_HIZ) -> bool:
	if view_proj.size() != 16 or viewport.x <= 0 or viewport.y <= 0:
		push_error("TorkInstancing: bad view_proj/viewport for cull")
		return false
	if _instance_count == 0:
		_last_count = 0
		last_overflow = 0
		return true
	if not set_capacity(_instance_count):
		return false
	var count := mini(_instance_count, _max_instances)
	last_overflow = _instance_count - count
	_last_count = count
	# Shader binds 12 levels; sampling caps there (scan widens).
	var max_level := maxi(mini(_max_hiz_levels, 12) - 1, 0)
	if not _hiz_textures.is_empty():
		max_level = mini(max_level, _hiz_textures.size() - 1)
	_rd.buffer_update(_params, 0, PARAMS_BYTES,
			pack_params(view_proj, viewport, bias, mode,
					max_level, count))
	var zeros := PackedByteArray()
	zeros.resize(16)
	_rd.buffer_update(_stats, 0, 16, zeros)
	var hiz_uniform := RDUniform.new()
	hiz_uniform.binding = 2
	hiz_uniform.uniform_type = RenderingDevice.UNIFORM_TYPE_TEXTURE
	for slot in 12:
		if _hiz_textures.is_empty():
			hiz_uniform.add_id(_dummy())
		else:
			hiz_uniform.add_id(
					_hiz_textures[mini(slot, _hiz_textures.size() - 1)])
	var groups := Vector3i(_groups(count), 1, 1)

	var cull_entry := _pipeline("instance_cull", CULL_SHADER)
	var scan_entry := _pipeline("instance_scan", SCAN_SHADER)
	var compact_entry := _pipeline("instance_compact", COMPACT_SHADER)
	var tail_entry := _pipeline("instance_clear_tail", CLEAR_TAIL_SHADER)
	if cull_entry.is_empty() or scan_entry.is_empty() \
			or compact_entry.is_empty() or tail_entry.is_empty():
		return false

	var cull_set := _cached_set("instance_cull", cull_entry["shader"], [
		_storage(0, _params),
		_storage(1, _instances),
		hiz_uniform,
		_storage(3, _flags),
		_storage(4, _group_counts),
		_storage(5, _stats),
	])
	var scan_set := _cached_set("instance_scan", scan_entry["shader"], [
		_storage(0, _params),
		_storage(1, _group_counts),
		_storage(2, _group_offsets),
		_storage(3, _visible_count),
	])
	var compact_set := _cached_set("instance_compact",
			compact_entry["shader"], [
		_storage(0, _params),
		_storage(1, _instances),
		_storage(2, _flags),
		_storage(3, _group_offsets),
		_storage(4, _indirect),
		_storage(5, _visible_ids),
	])
	var tail_set := _cached_set("instance_clear_tail",
			tail_entry["shader"], [
		_storage(0, _params),
		_storage(1, _visible_count),
		_storage(2, _indirect),
		_storage(3, _visible_ids),
	])
	if not (cull_set.is_valid() and scan_set.is_valid()
			and compact_set.is_valid() and tail_set.is_valid()):
		push_error("TorkInstancing: uniform set creation failed")
		return false
	# One compute list, barrier between dependent passes — the
	# same shape tork_gpu's frame graph schedules.
	var compute_list := _rd.compute_list_begin()
	_rd.compute_list_bind_compute_pipeline(compute_list,
			cull_entry["pipeline"])
	_rd.compute_list_bind_uniform_set(compute_list, cull_set, 0)
	_rd.compute_list_dispatch(compute_list, groups.x, 1, 1)
	_rd.compute_list_add_barrier(compute_list)
	_rd.compute_list_bind_compute_pipeline(compute_list,
			scan_entry["pipeline"])
	_rd.compute_list_bind_uniform_set(compute_list, scan_set, 0)
	_rd.compute_list_dispatch(compute_list, 1, 1, 1)
	_rd.compute_list_add_barrier(compute_list)
	_rd.compute_list_bind_compute_pipeline(compute_list,
			compact_entry["pipeline"])
	_rd.compute_list_bind_uniform_set(compute_list, compact_set, 0)
	_rd.compute_list_dispatch(compute_list, groups.x, 1, 1)
	_rd.compute_list_add_barrier(compute_list)
	_rd.compute_list_bind_compute_pipeline(compute_list,
			tail_entry["pipeline"])
	_rd.compute_list_bind_uniform_set(compute_list, tail_set, 0)
	_rd.compute_list_dispatch(compute_list, groups.x, 1, 1)
	_rd.compute_list_end()
	return true


# --- outputs ---

## Indirect command buffer (20 B/command) for draw submission.
func indirect_buffer() -> RID:
	return _indirect


## Visible instance IDs indexed by compacted slot.
func visible_id_buffer() -> RID:
	return _visible_ids


## GPU visible-count buffer (u32); readback() reads it, the
## draw path does not need to.
func visible_count_buffer() -> RID:
	return _visible_count


## Submit the compacted commands on a caller-owned draw list.
## Draws `instance_count` commands; the zeroed tail draws
## nothing, so no count readback is needed.
func draw_indirect(draw_list: int, use_indices: bool = true) -> void:
	if _indirect.is_valid() and _last_count > 0:
		_rd.draw_list_draw_indirect(draw_list, use_indices,
				_indirect, 0, _last_count, COMMAND_BYTES)


## Synchronous readback for tests/debug (stalls; not per-frame):
## {visible_count, visible_ids, commands (PackedInt32Array,
## 5 words per command, instance_count commands incl. zeroed
## tail), stats {visible, frustum_culled, hiz_culled,
## disabled}, overflow}.
func readback() -> Dictionary:
	if not _visible_count.is_valid() or _last_count == 0:
		return {"visible_count": 0, "visible_ids": PackedInt32Array(),
				"commands": PackedInt32Array(),
				"stats": {"visible": 0, "frustum_culled": 0,
						"hiz_culled": 0, "disabled": 0},
				"overflow": last_overflow}
	var count_data := _rd.buffer_get_data(_visible_count)
	var visible := count_data.decode_u32(0)
	var ids_data := _rd.buffer_get_data(_visible_ids, 0, _last_count * 4)
	var ids := PackedInt32Array()
	for i in visible:
		ids.append(ids_data.decode_u32(i * 4))
	var cmd_data := _rd.buffer_get_data(_indirect, 0,
			_last_count * COMMAND_BYTES)
	var commands := PackedInt32Array()
	commands.resize(_last_count * 5)
	for i in _last_count * 5:
		commands[i] = cmd_data.decode_s32(i * 4)
	var stats_data := _rd.buffer_get_data(_stats)
	return {
		"visible_count": visible,
		"visible_ids": ids,
		"commands": commands,
		"stats": {
			"visible": stats_data.decode_u32(0),
			"frustum_culled": stats_data.decode_u32(4),
			"hiz_culled": stats_data.decode_u32(8),
			"disabled": stats_data.decode_u32(12),
		},
		"overflow": last_overflow,
	}


func _free_buffers() -> void:
	_generation += 1
	for name in _sets:
		TorkRdCommon.free_rid(_rd, _sets[name]["set"])
	_sets.clear()
	for rid in [_instances, _params, _flags, _group_counts,
			_group_offsets, _indirect, _visible_ids,
			_visible_count, _stats]:
		TorkRdCommon.free_rid(_rd, rid)
	_instances = RID()
	_params = RID()
	_flags = RID()
	_group_counts = RID()
	_group_offsets = RID()
	_indirect = RID()
	_visible_ids = RID()
	_visible_count = RID()
	_stats = RID()
	_capacity = 0


func shutdown() -> void:
	if _rd == null:
		return
	_free_buffers()
	for name in _pipelines:
		TorkRdCommon.free_rid(_rd, _pipelines[name]["pipeline"])
		TorkRdCommon.free_rid(_rd, _pipelines[name]["shader"])
	_pipelines.clear()
	for rid in _owned_level_textures:
		TorkRdCommon.free_rid(_rd, rid)
	_owned_level_textures.clear()
	_hiz_textures.clear()
	_hiz_sizes.clear()
	TorkRdCommon.free_rid(_rd, _dummy_hiz)
	_dummy_hiz = RID()
	_rd = null
