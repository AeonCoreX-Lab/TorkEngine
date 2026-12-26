class_name TorkWorld
extends RefCounted
## Bevy-inspired ECS world for TorkEngine simulation.
##
## Data-oriented storage: each component type is a sparse column
## (entity id -> value), so systems iterate only the data they touch.
## Entities are 64-bit handles: high 32 bits generation, low 32 bits id.
## A stale handle (despawned, id since reused) never resolves.

var _columns: Dictionary = {} # StringName -> {int id: Variant}
var _generations: Dictionary = {} # int id -> int generation
var _alive: Dictionary = {} # int id -> bool
var _free_ids: Array[int] = []
var _next_id: int = 1
var _systems: Array[Dictionary] = []
var _plugins: Array[StringName] = []
var _system_seq: int = 0


static func make_handle(id: int, generation: int) -> int:
	return (generation << 32) | id


static func handle_id(handle: int) -> int:
	return handle & 0xFFFFFFFF


static func handle_generation(handle: int) -> int:
	return handle >> 32


func spawn(components: Dictionary = {}) -> int:
	var id: int
	if _free_ids.is_empty():
		id = _next_id
		_next_id += 1
		_generations[id] = 1
	else:
		id = _free_ids.pop_back()
		_generations[id] = int(_generations[id]) + 1
	_alive[id] = true
	var handle := make_handle(id, int(_generations[id]))
	for name in components:
		set_component(handle, name, components[name])
	return handle


func is_alive(handle: int) -> bool:
	var id := handle_id(handle)
	return bool(_alive.get(id, false)) \
		and int(_generations.get(id, 0)) == handle_generation(handle)


func despawn(handle: int) -> bool:
	if not is_alive(handle):
		return false
	var id := handle_id(handle)
	_alive[id] = false
	for name in _columns:
		(_columns[name] as Dictionary).erase(id)
	_free_ids.append(id)
	return true


func entity_count() -> int:
	var n := 0
	for id in _alive:
		if _alive[id]:
			n += 1
	return n


func set_component(handle: int, name: StringName, value: Variant) -> bool:
	if not is_alive(handle):
		return false
	if not _columns.has(name):
		_columns[name] = {}
	(_columns[name] as Dictionary)[handle_id(handle)] = value
	return true


func get_component(handle: int, name: StringName, fallback: Variant = null) -> Variant:
	if not is_alive(handle) or not _columns.has(name):
		return fallback
	return (_columns[name] as Dictionary).get(handle_id(handle), fallback)


func has_component(handle: int, name: StringName) -> bool:
	return is_alive(handle) and _columns.has(name) \
		and (_columns[name] as Dictionary).has(handle_id(handle))


func remove_component(handle: int, name: StringName) -> bool:
	if not has_component(handle, name):
		return false
	(_columns[name] as Dictionary).erase(handle_id(handle))
	return true


## All live handles carrying every named component, sorted by entity id
## so iteration order is deterministic across runs and platforms.
func query(names: Array) -> Array[int]:
	var result: Array[int] = []
	if names.is_empty():
		for id in _alive:
			if _alive[id]:
				result.append(make_handle(id, int(_generations[id])))
	else:
		# Start from the smallest column to minimise membership checks.
		var smallest: Dictionary = {}
		var first := true
		for name in names:
			if not _columns.has(name):
				return result
			var column: Dictionary = _columns[name]
			if first or column.size() < smallest.size():
				smallest = column
				first = false
		for id in smallest:
			if not bool(_alive.get(id, false)):
				continue
			var ok := true
			for name in names:
				if not (_columns[name] as Dictionary).has(id):
					ok = false
					break
			if ok:
				result.append(make_handle(id, int(_generations[id])))
	result.sort()
	return result


## Register a system: callable(world, delta). Systems run in registration
## order within their stage; stages let games split fixed/update/render prep.
func add_system(system_name: StringName, callable: Callable, stage: StringName = &"update") -> void:
	_system_seq += 1
	_systems.append({
		"name": system_name, "stage": stage,
		"callable": callable, "seq": _system_seq,
	})


func run_schedule(stage: StringName, delta: float) -> void:
	for system in _systems:
		if system["stage"] == stage:
			(system["callable"] as Callable).call(self, delta)


func system_names(stage: StringName = &"update") -> Array[StringName]:
	var names: Array[StringName] = []
	for system in _systems:
		if system["stage"] == stage:
			names.append(system["name"])
	return names


## Bevy-style plugin: an object with build(world) that registers its own
## systems/components. Each plugin builds at most once per world.
func add_plugin(plugin: Object) -> bool:
	var plugin_name: StringName = plugin.get("plugin_name")
	if plugin_name == &"" or _plugins.has(plugin_name):
		return false
	_plugins.append(plugin_name)
	plugin.call("build", self)
	return true


func has_plugin(plugin_name: StringName) -> bool:
	return _plugins.has(plugin_name)


## Parallel iteration over handles via WorkerThreadPool. The callable
## receives (index, handle) and must be thread-safe: read/write only that
## entity's own data, no scene-tree access. Deterministic results require
## per-entity writes only (no shared accumulation order dependence).
func parallel_each(handles: Array[int], callable: Callable) -> void:
	if handles.is_empty():
		return
	var task := func(index: int) -> void:
		callable.call(index, handles[index])
	var group := WorkerThreadPool.add_group_task(task, handles.size(), -1, false, "tork_ecs.parallel_each")
	WorkerThreadPool.wait_for_group_task_completion(group)
