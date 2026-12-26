extends Node3D
## ECS performance bench (Rust core): spawn + native movement step over
## 10k/50k entities, 60 steps. Numbers are this machine only, for
## regression tracking, not marketing claims. GDScript = harness only.


func _run(count: int) -> void:
	var world: Object = TorkWorld.new()
	var t0 := Time.get_ticks_usec()
	for i in count:
		world.spawn({&"position": Vector2(i, 0.0),
			&"velocity": Vector2(1.0, 2.0), &"hunger": 0.0})
	var spawn_ms := (Time.get_ticks_usec() - t0) / 1000.0
	t0 = Time.get_ticks_usec()
	for step in 60:
		world.step_movement(1.0 / 60.0)
	var step_ms := (Time.get_ticks_usec() - t0) / 1000.0 / 60.0
	print("BENCH entities=%d spawn_ms=%.1f native_step_ms=%.3f"
		% [count, spawn_ms, step_ms])


func _ready() -> void:
	_run(10000)
	_run(50000)
	print("BENCH_OK")
	get_tree().quit()
