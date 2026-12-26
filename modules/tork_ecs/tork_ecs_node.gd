class_name TorkEcsNode
extends Node
## Bridge between the ECS world and the scene tree: owns a TorkWorld and
## runs its "update" schedule every frame. Rendering nodes read component
## data from here; simulation systems never touch the scene tree directly.

const WorldScript := preload("./tork_world.gd")

var world: RefCounted = WorldScript.new()
var running: bool = true


func _process(delta: float) -> void:
	if running:
		world.run_schedule(&"update", delta)


func spawn(components: Dictionary = {}) -> int:
	return world.spawn(components)


func despawn(handle: int) -> bool:
	return world.despawn(handle)
