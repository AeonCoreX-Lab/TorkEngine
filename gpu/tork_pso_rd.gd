class_name TorkPsoCacheRd
extends RefCounted
## PSO cache + shader pre-warming on Godot's RenderingDevice —
## the GPU half of modules/tork_pso (identity, caching policy,
## pre-warm scheduling and manifest invalidation there; real
## pipeline creation here).
##
## A descriptor is {name, shader_file, defines}: the same
## descriptor always maps to the same key (SHA-256 of the
## canonical form), compiles at most once while resident, and
## can be pre-warmed during loading under a hard per-call budget
## of items *and* measured milliseconds, so compilation hitches
## are paid on the loading screen, not the first frame that
## needs a material. The manifest records which descriptors a
## previous run compiled, stamped with engine + video-adapter
## identity; a stamp mismatch invalidates it (driver changes
## invalidate driver caches, so yesterday's list is only a hint
## for what to pre-warm, never proof a pipeline exists).
##
## Honest limits: compute pipelines only (the harness's pass
## list is compute; graphics PSO creation belongs to Godot's
## material system and is not duplicated here). Eviction frees
## RIDs immediately — the caller must not evict a pipeline a
## queued frame still references. Compile-time measurement is
## wall-clock around shader_compile + pipeline_create, which on
## some drivers defers work to first dispatch; budgets bound
## what is measurable here.

var _rd: RenderingDevice
var _shader_dir: String = "res://shaders"
var _capacity: int = 0 # 0 = unbounded
# key -> {descriptor, shader, pipeline, last_used}
var _entries: Dictionary = {}
var _queue: Array = [] # {descriptor, priority, est_ms, seq}
var _seq: int = 0
var _tick: int = 0
var _seeded: Dictionary = {} # key -> true, from manifest
var _stats := {
	"hits": 0, "misses": 0, "compiles": 0, "compile_failures": 0,
	"evictions": 0, "prewarmed": 0, "seeded": 0,
	"total_compile_ms": 0.0,
}


func setup(rd: RenderingDevice, shader_dir: String = "res://shaders",
		capacity: int = 0) -> void:
	_rd = rd
	_shader_dir = shader_dir
	_capacity = capacity


## Canonical identity of a descriptor. Defines are sorted so
## dictionary insertion order never changes the key.
static func descriptor_key(descriptor: Dictionary) -> String:
	var defines: Dictionary = descriptor.get("defines", {})
	var names := defines.keys()
	names.sort()
	var canonical := "%s|%s" % [
		str(descriptor.get("name", "")),
		str(descriptor.get("shader_file", "")),
	]
	for name in names:
		canonical += "|%s=%s" % [name, str(defines[name])]
	var hashing := HashingContext.new()
	hashing.start(HashingContext.HASH_SHA256)
	hashing.update(canonical.to_utf8_buffer())
	return hashing.finish().hex_encode().substr(0, 16)


func _normalise(descriptor: Dictionary) -> Dictionary:
	return {
		"name": str(descriptor.get("name", "")),
		"shader_file": str(descriptor.get("shader_file", "")),
		"defines": (descriptor.get("defines", {}) as Dictionary).duplicate(),
	}


## Pipeline RID for a descriptor, compiling on first use.
## Returns invalid RID on compile failure (counted, logged).
func get_or_compile(descriptor: Dictionary) -> RID:
	var desc := _normalise(descriptor)
	var key := descriptor_key(desc)
	_tick += 1
	if _entries.has(key):
		_stats["hits"] += 1
		_entries[key]["last_used"] = _tick
		return _entries[key]["pipeline"]
	_stats["misses"] += 1
	return _compile(desc, key)


func _compile(desc: Dictionary, key: String) -> RID:
	if _rd == null:
		push_error("TorkPso: setup() not called")
		return RID()
	var started := Time.get_ticks_usec()
	var shader := TorkRdCommon.compile_compute(_rd,
			_shader_dir.path_join(desc["shader_file"]), desc["defines"])
	if not shader.is_valid():
		_stats["compile_failures"] += 1
		return RID()
	var pipeline := _rd.compute_pipeline_create(shader)
	var elapsed_ms := float(Time.get_ticks_usec() - started) / 1000.0
	if not pipeline.is_valid():
		TorkRdCommon.free_rid(_rd, shader)
		_stats["compile_failures"] += 1
		push_error("TorkPso: pipeline creation failed for %s" % desc["name"])
		return RID()
	_stats["compiles"] += 1
	_stats["total_compile_ms"] += elapsed_ms
	_tick += 1
	_entries[key] = {
		"descriptor": desc, "shader": shader,
		"pipeline": pipeline, "last_used": _tick,
		"compile_ms": elapsed_ms,
	}
	_evict_over_capacity(key)
	return pipeline


func _evict_over_capacity(protected_key: String) -> void:
	if _capacity <= 0:
		return
	while _entries.size() > _capacity:
		var lru_key := ""
		var lru_tick := 1 << 62
		for key in _entries:
			if key == protected_key:
				continue
			if _entries[key]["last_used"] < lru_tick:
				lru_tick = _entries[key]["last_used"]
				lru_key = key
		if lru_key.is_empty():
			return
		_free_entry(lru_key)
		_stats["evictions"] += 1


func _free_entry(key: String) -> void:
	var entry: Dictionary = _entries[key]
	TorkRdCommon.free_rid(_rd, entry["pipeline"])
	TorkRdCommon.free_rid(_rd, entry["shader"])
	_entries.erase(key)


func contains(descriptor: Dictionary) -> bool:
	return _entries.has(descriptor_key(_normalise(descriptor)))


func shader_rid(descriptor: Dictionary) -> RID:
	var key := descriptor_key(_normalise(descriptor))
	if _entries.has(key):
		return _entries[key]["shader"]
	return RID()


## Queue a descriptor for pre-warming. Priority 0 = critical,
## higher = later; FIFO within a priority. Re-queueing upgrades
## priority, never duplicates. Already-resident descriptors are
## skipped.
func enqueue_prewarm(descriptor: Dictionary, priority: int = 1,
		estimated_ms: float = 1.0) -> void:
	var desc := _normalise(descriptor)
	var key := descriptor_key(desc)
	if _entries.has(key):
		return
	for item in _queue:
		if item["key"] == key:
			item["priority"] = mini(item["priority"], priority)
			return
	_seq += 1
	_queue.append({
		"descriptor": desc, "key": key, "priority": priority,
		"est_ms": estimated_ms, "seq": _seq,
	})


## Compile queued descriptors until either budget is hit. Both
## limits are hard: an item whose estimate alone exceeds the
## remaining time budget is deferred (and reported), unless it
## is the only way to make progress this call (first item always
## runs, so a single expensive shader cannot starve forever).
## Returns {compiled, deferred, spent_ms, remaining}.
func process_prewarm(max_items: int, max_ms: float) -> Dictionary:
	_queue.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		if a["priority"] != b["priority"]:
			return a["priority"] < b["priority"]
		return a["seq"] < b["seq"])
	var compiled := 0
	var deferred := 0
	var started := Time.get_ticks_usec()
	var remaining: Array = []
	for item in _queue:
		var spent_ms := float(Time.get_ticks_usec() - started) / 1000.0
		if compiled >= max_items \
				or (compiled > 0 and spent_ms + item["est_ms"] > max_ms):
			remaining.append(item)
			deferred += 1
			continue
		if _compile(item["descriptor"], item["key"]).is_valid():
			compiled += 1
			_stats["prewarmed"] += 1
	_queue = remaining
	return {
		"compiled": compiled,
		"deferred": deferred,
		"spent_ms": float(Time.get_ticks_usec() - started) / 1000.0,
		"remaining": _queue.size(),
	}


## Manifest of resident descriptors, stamped with the engine
## version and video adapter. Save it after a run; seed the
## next run's pre-warm queue from it.
func manifest() -> Dictionary:
	var descriptors: Array = []
	for entry in _entries.values():
		descriptors.append(entry["descriptor"])
	return {
		"format": "tork-pso-manifest",
		"version": 1,
		"engine": Engine.get_version_info()["string"],
		"adapter": RenderingServer.get_video_adapter_name(),
		"descriptors": descriptors,
	}


## Seed the pre-warm queue from a manifest. A stamp mismatch
## (engine or adapter changed) rejects the whole manifest —
## the descriptor list may still be useful, but silently
## trusting it across a driver change is how stale-cache bugs
## ship. Returns the number seeded, or -1 on rejection.
func seed_from_manifest(data: Dictionary, priority: int = 1) -> int:
	if str(data.get("format", "")) != "tork-pso-manifest" \
			or int(data.get("version", 0)) != 1:
		push_error("TorkPso: manifest format/version not recognised")
		return -1
	if str(data.get("engine", "")) != Engine.get_version_info()["string"] \
			or str(data.get("adapter", "")) \
					!= RenderingServer.get_video_adapter_name():
		push_warning("TorkPso: manifest stamp mismatch "
				+ "(engine/adapter changed); not seeding")
		return -1
	var seeded := 0
	for descriptor in data.get("descriptors", []):
		enqueue_prewarm(descriptor, priority)
		_seeded[descriptor_key(_normalise(descriptor))] = true
		seeded += 1
	_stats["seeded"] += seeded
	return seeded


func stats() -> Dictionary:
	var out := _stats.duplicate()
	out["resident"] = _entries.size()
	out["queued"] = _queue.size()
	var lookups: int = _stats["hits"] + _stats["misses"]
	out["hit_ratio"] = float(_stats["hits"]) / float(maxi(lookups, 1))
	return out


func shutdown() -> void:
	for key in _entries.keys():
		_free_entry(key)
	_queue.clear()
