extends Node3D
## Headless smoke: engine version + ECS core scenario (spawn, systems,
## plugin, query, despawn/stale handle, parallel iteration).

const WorldScript := preload("res://addons/tork_ecs/tork_world.gd")
const PluginScript := preload("res://addons/tork_ecs/tork_plugin.gd")
const EcsNodeScript := preload("res://addons/tork_ecs/tork_ecs_node.gd")


class HungerPlugin:
	extends PluginScript

	func _init() -> void:
		plugin_name = &"hunger"

	func build(world: Object) -> void:
		world.add_system(&"hunger", func(w: Object, delta: float) -> void:
			for handle in w.query([&"hunger"]):
				w.set_component(handle, &"hunger",
					float(w.get_component(handle, &"hunger")) + delta))


func _fail(message: String) -> void:
	push_error("ECS smoke FAILED: " + message)
	get_tree().quit(1)


func _ready() -> void:
	print("TorkEngine smoke OK: ", Engine.get_version_info()["string"])

	var world: RefCounted = WorldScript.new()
	world.add_system(&"movement", func(w: Object, delta: float) -> void:
		for handle in w.query([&"position", &"velocity"]):
			w.set_component(handle, &"position",
				(w.get_component(handle, &"position") as Vector2)
				+ (w.get_component(handle, &"velocity") as Vector2) * delta))
	if not world.add_plugin(HungerPlugin.new()):
		_fail("plugin build")
		return
	if world.add_plugin(HungerPlugin.new()):
		_fail("plugin built twice")
		return

	var handles: Array[int] = []
	for i in 1000:
		handles.append(world.spawn({
			&"position": Vector2(i, 0.0),
			&"velocity": Vector2(1.0, 2.0),
			&"hunger": 0.0,
		}))
	if world.entity_count() != 1000 or world.query([&"position"]).size() != 1000:
		_fail("spawn/query count")
		return

	for step in 10:
		world.run_schedule(&"update", 0.1)

	var first: Vector2 = world.get_component(handles[0], &"position")
	if not first.is_equal_approx(Vector2(1.0, 2.0)):
		_fail("movement result %s" % first)
		return
	if not is_equal_approx(float(world.get_component(handles[0], &"hunger")), 1.0):
		_fail("hunger plugin system")
		return

	# Parallel per-entity writes, deterministic afterwards.
	var squares: Array = []
	squares.resize(handles.size())
	world.parallel_each(handles, func(index: int, _handle: int) -> void:
		squares[index] = index * index)
	var total := 0
	for value in squares:
		total += int(value)
	if total != 332833500: # sum of squares 0..999
		_fail("parallel_each total %d" % total)
		return

	# Despawn + id reuse: the stale handle must never resolve again.
	var stale: int = handles[5]
	if not world.despawn(stale) or world.is_alive(stale):
		_fail("despawn")
		return
	var reused: int = world.spawn({&"position": Vector2.ZERO})
	if reused == stale or world.is_alive(stale) or not world.is_alive(reused):
		_fail("stale handle after id reuse")
		return
	if world.entity_count() != 1000:
		_fail("entity count after reuse")
		return

	# Bridge node owns a world and runs its schedule.
	var bridge: Node = EcsNodeScript.new()
	add_child(bridge)
	var bridged: int = bridge.spawn({&"position": Vector2.ZERO})
	if bridged == 0 or bridge.world.entity_count() != 1:
		_fail("bridge node")
		return

	print("ECS_SMOKE_OK entities=", world.entity_count(),
		" systems=", world.system_names())
	get_tree().quit()
