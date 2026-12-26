class_name TorkPlugin
extends RefCounted
## Base class for TorkEngine ECS plugins (Bevy-style modular systems).
## Subclasses set plugin_name and override build(world) to register
## systems. A plugin builds at most once per world.

var plugin_name: StringName = &""


func build(_world: Object) -> void:
	pass
