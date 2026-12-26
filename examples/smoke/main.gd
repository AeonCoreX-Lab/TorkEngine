extends Node3D

func _ready() -> void:
	print("TorkEngine smoke OK: ", Engine.get_version_info()["string"])
	get_tree().quit()
