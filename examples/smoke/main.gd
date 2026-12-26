extends Node3D
## Headless smoke for the Rust ECS GDExtension: spawn, systems, plugin-style
## registration, query, despawn/stale handle, resources, events, change
## detection, deferred commands, priority order, bridge node, native step.
## (GDScript here is test harness only; engine code is Rust.)


func _fail(message: String) -> void:
	push_error("ECS smoke FAILED: " + message)
	get_tree().quit(1)


func _ready() -> void:
	print("TorkEngine smoke OK: ", Engine.get_version_info()["string"])
	var world: Object = TorkWorld.new()
	world.add_system(&"movement", func(w: Object, delta: float) -> void:
		for handle in w.query([&"position", &"velocity"]):
			w.set_component(handle, &"position",
				(w.get_component(handle, &"position") as Vector2)
				+ (w.get_component(handle, &"velocity") as Vector2) * delta),
		&"update", 0)
	# Plugin-style modular registration: a unit that registers its systems.
	var hunger_plugin := func(w: Object) -> void:
		w.add_system(&"hunger", func(ww: Object, delta: float) -> void:
			for handle in ww.query([&"hunger"]):
				ww.set_component(handle, &"hunger",
					float(ww.get_component(handle, &"hunger")) + delta),
			&"update", 0)
	hunger_plugin.call(world)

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

	# Native Rust movement step.
	world.step_movement(1.0)
	first = world.get_component(handles[0], &"position")
	if not first.is_equal_approx(Vector2(2.0, 4.0)):
		_fail("native step_movement %s" % first)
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

	# Resources, events, change detection, commands, priority.
	world.set_resource(&"season", &"winter")
	if world.get_resource(&"season") != &"winter" or not world.has_resource(&"season"):
		_fail("resource")
		return
	var tick_before: int = world.current_tick()
	world.set_component(handles[0], &"hunger", 5.0)
	if not world.changed_since(&"hunger", tick_before - 1).has(handles[0]):
		_fail("change detection")
		return
	world.send_event(&"born", 42)
	if world.read_events(&"born") != [42]:
		_fail("event read")
		return
	world.queue_spawn({&"position": Vector2(9, 9)})
	world.queue_despawn(handles[1])
	world.run_schedule(&"update", 0.0)
	if world.last_applied_spawns().size() != 1 or world.is_alive(handles[1]):
		_fail("deferred commands")
		return
	if world.read_events(&"born") != [42]:
		_fail("event survives one rotation")
		return
	world.run_schedule(&"update", 0.0)
	if not world.read_events(&"born").is_empty():
		_fail("event expires after rotation")
		return
	var order: Array[StringName] = []
	world.add_system(&"late", func(_w: Object, _d: float) -> void: order.append(&"late"), &"order", 10)
	world.add_system(&"early", func(_w: Object, _d: float) -> void: order.append(&"early"), &"order", -10)
	world.run_schedule(&"order", 0.0)
	if order != [&"early", &"late"]:
		_fail("system priority order %s" % [order])
		return

	# Bridge node owns a world and runs its schedule.
	var bridge: Object = TorkEcsNode.new()
	add_child(bridge)
	var bridged: int = bridge.spawn({&"position": Vector2.ZERO})
	if bridged == 0 or bridge.world().entity_count() != 1:
		_fail("bridge node")
		return

	print("ECS_SMOKE_OK entities=", world.entity_count(),
		" systems=", world.system_names(&"update"))
	get_tree().quit()
