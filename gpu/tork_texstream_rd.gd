class_name TorkTexStreamRd
extends RefCounted
## Texture mip streaming on Godot's RenderingDevice — the GPU
## half of modules/tork_texstream (desired-mip model, residency
## policy and request priority there, mirrored here; real
## upload, eviction and resolve/feedback dispatch here).
##
## Residency model: one RID per resident mip level, plus a
## full-size resolved texture per registered texture that
## materials bind once. `texstream_resolve.glsl` upscales the
## finest resident mip into the resolved texture whenever
## residency improves, so a material never rebinds and never
## samples a half-uploaded chain. The coarsest mip (anchor) is
## uploaded at registration and never evicted, so a texture is
## always drawable; pinned textures are never evicted at all.
##
## The caller owns IO: `loader` is a Callable(id, level) ->
## PackedByteArray returning that mip's texel data in the
## registered format (RGBA8 in the wiring tests; any RD format
## the caller can produce). Requests are drained under per-call
## upload item/byte budgets, coarsest-missing first, priority by
## screen coverage then distance — the Rust manager's order.
##
## Mip feedback: `dispatch_feedback` reduces a UV-derivative
## texture (RGBA32F: dFdx.xy, dFdy.xy in texels, written by a
## material prepass) to a 16-bin desired-mip histogram on the
## GPU; `read_feedback` returns it and `feedback_desired_level`
## turns it into an observation level for `update`.
##
## Honest limits: resolve target is RGBA8 (HDR/albedo-normal
## streaming needs a format-parameterised resolve shader —
## queued, not faked). Uploads are synchronous texture_create
## on the calling thread; a production loader would stage
## through a transfer queue. Eviction frees RIDs immediately —
## call `update` between frames, not mid-frame.

const RESOLVE_SHADER := "texstream_resolve.glsl"
const FEEDBACK_SHADER := "texstream_feedback.glsl"

var _rd: RenderingDevice
var _shader_dir: String = "res://shaders"
var _budget_bytes: int = 256 * 1024 * 1024
var _loader: Callable
var _base_distance_m: float = 8.0
var _bias: int = 0
var _min_level: int = 0
# id -> {width,height,format,bytes_per_texel,world_size_m,pinned,
#        levels, resident: {level: RID}, resolved: RID,
#        desired: int, last_used: int, coverage: float,
#        distance: float}
var _textures: Dictionary = {}
var _tick: int = 0
var _resolve_pipeline: RID
var _resolve_shader: RID
var _feedback_pipeline: RID
var _feedback_shader: RID
var _stats := {
	"uploads": 0, "upload_bytes": 0, "evictions": 0,
	"evicted_bytes": 0, "resolves": 0, "feedback_dispatches": 0,
	"load_failures": 0,
}


func setup(rd: RenderingDevice, loader: Callable,
		budget_bytes: int = 256 * 1024 * 1024,
		shader_dir: String = "res://shaders") -> void:
	_rd = rd
	_loader = loader
	_budget_bytes = budget_bytes
	_shader_dir = shader_dir


func set_policy(base_distance_m: float, bias: int, min_level: int) -> void:
	_base_distance_m = maxf(base_distance_m, 0.01)
	_bias = bias
	_min_level = maxi(min_level, 0)


static func chain_levels(width: int, height: int) -> int:
	var levels := 1
	var size := maxi(width, height)
	while size > 1:
		size /= 2
		levels += 1
	return levels


static func mip_dimensions(width: int, height: int, level: int) -> Vector2i:
	return Vector2i(maxi(width >> level, 1), maxi(height >> level, 1))


func _mip_bytes(tex: Dictionary, level: int) -> int:
	var dims := mip_dimensions(tex["width"], tex["height"], level)
	return dims.x * dims.y * int(tex["bytes_per_texel"])


## Register a texture and upload its anchor (coarsest) mip +
## resolved target immediately, so it is drawable this frame.
## Returns false (and registers nothing) if the anchor load
## fails — a texture that cannot show its coarsest mip must not
## enter the registry half-alive.
func register(id: int, width: int, height: int,
		format: RenderingDevice.DataFormat = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM,
		bytes_per_texel: int = 4, world_size_m: float = 0.0,
		pinned: bool = false) -> bool:
	if _textures.has(id) or width <= 0 or height <= 0:
		push_error("TorkTexStream: bad/duplicate registration %d" % id)
		return false
	var levels := chain_levels(width, height)
	var tex := {
		"width": width, "height": height, "format": format,
		"bytes_per_texel": bytes_per_texel,
		"world_size_m": world_size_m, "pinned": pinned,
		"levels": levels, "resident": {}, "resolved": RID(),
		"desired": levels - 1, "last_used": 0,
		"coverage": 0.0, "distance": 1e30,
	}
	_textures[id] = tex
	if not _upload_level(id, levels - 1):
		_textures.erase(id)
		return false
	tex["resolved"] = TorkRdCommon.make_texture(_rd, width, height,
			RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM)
	if not tex["resolved"].is_valid():
		_unregister_now(id)
		return false
	_resolve(id)
	return true


func unregister(id: int) -> void:
	if _textures.has(id):
		_unregister_now(id)


func _unregister_now(id: int) -> void:
	var tex: Dictionary = _textures[id]
	for rid in tex["resident"].values():
		TorkRdCommon.free_rid(_rd, rid)
	TorkRdCommon.free_rid(_rd, tex["resolved"])
	_textures.erase(id)


func _upload_level(id: int, level: int) -> bool:
	var tex: Dictionary = _textures[id]
	if tex["resident"].has(level):
		return true
	var data: PackedByteArray = _loader.call(id, level)
	var dims := mip_dimensions(tex["width"], tex["height"], level)
	var expected := _mip_bytes(tex, level)
	if data.size() != expected:
		_stats["load_failures"] += 1
		push_error("TorkTexStream: loader gave %d bytes for texture %d "
				% [data.size(), id] + "level %d, expected %d"
				% [level, expected])
		return false
	var rid := TorkRdCommon.make_texture(_rd, dims.x, dims.y,
			tex["format"], data)
	if not rid.is_valid():
		_stats["load_failures"] += 1
		return false
	tex["resident"][level] = rid
	_stats["uploads"] += 1
	_stats["upload_bytes"] += expected
	return true


## Desired mip: identical model to tork_texstream::mip
## (distance doubling past a world-size-scaled base, coverage
## log2(1/sqrt(c)), finer wins, bias, clamped).
func desired_level(id: int, distance_m: float, coverage: float = -1.0) -> int:
	var tex: Dictionary = _textures[id]
	var world_scale: float = tex["world_size_m"] \
			if tex["world_size_m"] > 0.0 else 1.0
	var base := maxf(_base_distance_m * world_scale, 0.01)
	var by_distance := int(floor(log(maxf(distance_m, 0.0) / base) / log(2.0))) \
			if distance_m > base else 0
	var raw := by_distance
	if coverage > 0.0:
		var by_coverage := int(floor(log(1.0 / sqrt(clampf(coverage, 1e-6, 1.0))) / log(2.0)))
		raw = mini(raw, by_coverage)
	return clampi(raw + _bias, _min_level,
			maxi(int(tex["levels"]) - 1, _min_level))


func best_resident_level(id: int) -> int:
	var tex: Dictionary = _textures[id]
	var best := int(tex["levels"]) - 1
	for level in tex["resident"]:
		best = mini(best, int(level))
	return best


func is_resident(id: int, level: int) -> bool:
	return _textures.has(id) and _textures[id]["resident"].has(level)


## The full-size texture materials bind. Content sharpens as
## finer mips stream in; the RID never changes.
func resolved_texture(id: int) -> RID:
	if _textures.has(id):
		return _textures[id]["resolved"]
	return RID()


func resident_bytes() -> int:
	var total := 0
	for tex in _textures.values():
		for level in tex["resident"]:
			total += _mip_bytes(tex, int(level))
		total += int(tex["width"]) * int(tex["height"]) * 4 # resolved
	return total


## One streaming step: record observations, upload missing mips
## (coarsest-first per texture, coverage priority across
## textures) under the budgets, resolve improved textures, then
## enforce the VRAM budget. Observations:
## [{id, distance, coverage}] (coverage optional, -1 = unknown).
## Returns a report dictionary.
func update(observations: Array, max_uploads: int = 4,
		max_upload_bytes: int = 8 * 1024 * 1024) -> Dictionary:
	_tick += 1
	var requests: Array = []
	for obs in observations:
		var id := int(obs["id"])
		if not _textures.has(id):
			continue
		var tex: Dictionary = _textures[id]
		tex["distance"] = float(obs.get("distance", 1e30))
		tex["coverage"] = float(obs.get("coverage", -1.0))
		tex["desired"] = desired_level(id, tex["distance"], tex["coverage"])
		tex["last_used"] = _tick
		for level in range(int(tex["levels"]) - 1, int(tex["desired"]) - 1, -1):
			if not tex["resident"].has(level):
				requests.append({
					"id": id, "level": level,
					"coverage": tex["coverage"],
					"distance": tex["distance"],
					"bytes": _mip_bytes(tex, level),
				})
	# Coverage first (what fills the screen), then nearer, then
	# coarser level (a texture improves stepwise, never jumps).
	requests.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		if a["coverage"] != b["coverage"]:
			return a["coverage"] > b["coverage"]
		if a["distance"] != b["distance"]:
			return a["distance"] < b["distance"]
		return a["level"] > b["level"])
	var uploaded := 0
	var uploaded_bytes := 0
	var improved: Dictionary = {}
	for req in requests:
		if uploaded >= max_uploads:
			break
		if uploaded > 0 and uploaded_bytes + int(req["bytes"]) > max_upload_bytes:
			continue
		if _upload_level(int(req["id"]), int(req["level"])):
			uploaded += 1
			uploaded_bytes += int(req["bytes"])
			improved[int(req["id"])] = true
	for id in improved:
		_resolve(int(id))
	var evicted := _enforce_budget()
	return {
		"uploaded": uploaded, "uploaded_bytes": uploaded_bytes,
		"queued": requests.size() - uploaded, "evicted": evicted,
		"resident_bytes": resident_bytes(),
	}


func _enforce_budget() -> int:
	var evicted := 0
	while resident_bytes() > _budget_bytes:
		# LRU victim: finer than desired first, then least
		# recently used, then finest. Anchors and pinned exempt.
		var victim_id := -1
		var victim_level := -1
		var victim_score := Vector3(1e30, 1e30, 1e30)
		for id in _textures:
			var tex: Dictionary = _textures[id]
			if tex["pinned"]:
				continue
			for level in tex["resident"]:
				if int(level) == int(tex["levels"]) - 1:
					continue # anchor
				var finer := 0.0 if int(level) < int(tex["desired"]) else 1.0
				var score := Vector3(finer, float(tex["last_used"]),
						-float(level))
				if score < victim_score:
					victim_score = score
					victim_id = int(id)
					victim_level = int(level)
		if victim_id < 0:
			break # un-evictable overage: reported via stats
		var tex: Dictionary = _textures[victim_id]
		TorkRdCommon.free_rid(_rd, tex["resident"][victim_level])
		tex["resident"].erase(victim_level)
		_stats["evictions"] += 1
		_stats["evicted_bytes"] += _mip_bytes(tex, victim_level)
		evicted += 1
		_resolve(victim_id)
	return evicted


func set_budget(bytes: int) -> int:
	_budget_bytes = bytes
	return _enforce_budget()


func _ensure_resolve_pipeline() -> bool:
	if _resolve_pipeline.is_valid():
		return true
	_resolve_shader = TorkRdCommon.compile_compute(_rd,
			_shader_dir.path_join(RESOLVE_SHADER))
	if not _resolve_shader.is_valid():
		return false
	_resolve_pipeline = _rd.compute_pipeline_create(_resolve_shader)
	return _resolve_pipeline.is_valid()


func _resolve(id: int) -> void:
	var tex: Dictionary = _textures[id]
	if not tex["resolved"].is_valid() or not _ensure_resolve_pipeline():
		return
	var best := best_resident_level(id)
	var src: RID = tex["resident"][best]
	var dims := mip_dimensions(tex["width"], tex["height"], best)
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE, src),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_IMAGE,
				tex["resolved"]),
	], _resolve_shader, 0)
	if not uniform_set.is_valid():
		return
	var push := PackedFloat32Array([
		float(dims.x), float(dims.y),
		float(tex["width"]), float(tex["height"]),
	]).to_byte_array()
	TorkRdCommon.dispatch(_rd, _resolve_pipeline, uniform_set,
			TorkRdCommon.groups_for(
					Vector3i(tex["width"], tex["height"], 1),
					Vector3i(8, 8, 1)), push)
	_rd.free_rid(uniform_set)
	_stats["resolves"] += 1


## Reduce a UV-derivative texture to a desired-mip histogram.
## Returns the histogram buffer RID (16 uints); read it with
## read_feedback, free it via free_feedback. The buffer is
## zeroed here, so one dispatch = one frame's demand.
func dispatch_feedback(derivative_texture: RID, size: Vector2i,
		max_level: int) -> RID:
	if not _feedback_pipeline.is_valid():
		_feedback_shader = TorkRdCommon.compile_compute(_rd,
				_shader_dir.path_join(FEEDBACK_SHADER))
		if not _feedback_shader.is_valid():
			return RID()
		_feedback_pipeline = _rd.compute_pipeline_create(_feedback_shader)
		if not _feedback_pipeline.is_valid():
			return RID()
	# Zero-initialised: storage buffers are not cleared by
	# creation, and atomicAdd into garbage is garbage out.
	var zeroes := PackedByteArray()
	zeroes.resize(16 * 4)
	var histogram := _rd.storage_buffer_create(16 * 4, zeroes)
	if not histogram.is_valid():
		return RID()
	var uniform_set := _rd.uniform_set_create([
		TorkRdCommon.uniform(0, RenderingDevice.UNIFORM_TYPE_TEXTURE,
				derivative_texture),
		TorkRdCommon.uniform(1, RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER,
				histogram),
	], _feedback_shader, 0)
	if not uniform_set.is_valid():
		_rd.free_rid(histogram)
		return RID()
	var push := PackedFloat32Array([
		float(size.x), float(size.y),
		float(clampi(max_level, 0, 15)), 0.001,
	]).to_byte_array()
	TorkRdCommon.dispatch(_rd, _feedback_pipeline, uniform_set,
			TorkRdCommon.groups_for(Vector3i(size.x, size.y, 1),
					Vector3i(8, 8, 1)), push, true)
	_rd.free_rid(uniform_set)
	_stats["feedback_dispatches"] += 1
	return histogram


func read_feedback(histogram: RID) -> PackedInt32Array:
	var data := _rd.buffer_get_data(histogram)
	var bins := PackedInt32Array()
	bins.resize(16)
	for i in 16:
		bins[i] = data.decode_u32(i * 4)
	return bins


func free_feedback(histogram: RID) -> void:
	TorkRdCommon.free_rid(_rd, histogram)


## Finest level whose bin holds at least `fraction` of all
## feedback pixels — the observation level for update(). -1
## when the histogram is empty.
static func feedback_desired_level(bins: PackedInt32Array,
		fraction: float = 0.01) -> int:
	var total := 0
	for count in bins:
		total += count
	if total == 0:
		return -1
	var threshold := maxi(int(float(total) * fraction), 1)
	for level in bins.size():
		if bins[level] >= threshold:
			return level
	return bins.size() - 1


func stats() -> Dictionary:
	var out := _stats.duplicate()
	out["textures"] = _textures.size()
	out["resident_bytes"] = resident_bytes()
	out["budget_bytes"] = _budget_bytes
	out["over_budget_bytes"] = maxi(resident_bytes() - _budget_bytes, 0)
	return out


func shutdown() -> void:
	for id in _textures.keys():
		_unregister_now(int(id))
	TorkRdCommon.free_rid(_rd, _resolve_pipeline)
	TorkRdCommon.free_rid(_rd, _resolve_shader)
	TorkRdCommon.free_rid(_rd, _feedback_pipeline)
	TorkRdCommon.free_rid(_rd, _feedback_shader)
	_resolve_pipeline = RID()
	_feedback_pipeline = RID()
