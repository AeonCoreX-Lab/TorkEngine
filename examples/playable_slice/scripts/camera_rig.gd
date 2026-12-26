extends Camera3D
## Follow camera for the playable slice (GDScript harness only).
## Fixed-angle chase: smoothed offset behind/above the target,
## always looking at the target. No mouse-look by design (small slice,
## phone-friendly).

var target: Node3D
var offset := Vector3(0.0, 11.0, 10.0)


func _init() -> void:
	name = "CameraRig"
	fov = 55.0


func snap_to_target() -> void:
	if target != null:
		global_position = target.global_position + offset
		look_at(target.global_position + Vector3.UP, Vector3.UP)


func _process(delta: float) -> void:
	if target == null:
		return
	var desired := target.global_position + offset
	var weight := clampf(delta * 4.0, 0.0, 1.0)
	global_position = global_position.lerp(desired, weight)
	look_at(target.global_position + Vector3.UP, Vector3.UP)
