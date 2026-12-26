extends Node3D
## Headless Terrain3D smoke: proves the pinned Terrain3D GDExtension
## loads in this engine build, a Terrain3D node enters the tree, a
## small heightmap imports into Terrain3DData, and get_height()
## answers with a finite value. (GDScript here is test harness only;
## engine code is Rust, Terrain3D itself is upstream C++.)
##
## The addon is fetched, not vendored (fetch_terrain3d.sh, pinned
## v1.1.0-stable / 629bbd65526bbdc3d1aa371840c7028055c30b02). This
## script therefore never names the native Terrain3D class directly:
## it would fail to parse when the addon is absent. Everything goes
## through ClassDB / dynamic calls so the absent case can report
## TERRAIN3D_SMOKE_SKIPPED with a reason instead of a parse error.
##
## Markers (grep these, not just the exit code):
##   TERRAIN3D_SMOKE_OK      addon present and working, exit 0
##   TERRAIN3D_SMOKE_SKIPPED addon absent, exit 0, unless the
##                           environment variable
##                           TORK_TERRAIN3D_REQUIRED=1, then exit 1
##   TERRAIN3D_SMOKE_FAILED  addon present but broken, exit 1

const GDEXTENSION_PATH := "res://addons/terrain_3d/terrain.gdextension"
const EXPECTED_VERSION := "1.1.0"
# Terrain3D.RegionSize.SIZE_256; the enum value equals the size.
const REGION_SIZE := 256


func _skipped(reason: String) -> void:
	print("TERRAIN3D_SMOKE_SKIPPED reason=", reason,
		" hint=run ./fetch_terrain3d.sh in examples/terrain3d_smoke")
	var required := OS.get_environment("TORK_TERRAIN3D_REQUIRED") == "1"
	get_tree().quit(1 if required else 0)


func _failed(reason: String) -> void:
	push_error("Terrain3D smoke FAILED: " + reason)
	print("TERRAIN3D_SMOKE_FAILED reason=", reason)
	get_tree().quit(1)


func _ready() -> void:
	print("TorkEngine Terrain3D smoke: engine ",
		Engine.get_version_info()["string"])

	if not ResourceLoader.exists(GDEXTENSION_PATH):
		_skipped("addon_not_fetched:" + GDEXTENSION_PATH + "_missing")
		return
	if not ClassDB.class_exists(&"Terrain3D"):
		# Files are present but the native library did not register:
		# wrong platform binary, failed load, or an engine build
		# without GDExtension support. That is a failure, not a skip,
		# because the fetch step was already done.
		_failed("gdextension_present_but_Terrain3D_class_not_registered")
		return

	var terrain: Object = ClassDB.instantiate(&"Terrain3D")
	if terrain == null:
		_failed("ClassDB.instantiate(Terrain3D)_returned_null")
		return
	# A current camera gives Terrain3D its clipmap target; without
	# one it push_errors and LODs never update (even headless).
	var camera := Camera3D.new()
	camera.position = Vector3(0.0, 40.0, 80.0)
	add_child(camera)
	camera.current = true

	terrain.set(&"name", "Terrain3DSmoke")
	# Assets are created in code, not saved to a file.
	terrain.set(&"free_editor_textures", false)
	add_child(terrain as Node)

	# Let the node enter the tree and run its first frames; the
	# clipmap/material setup happens on NOTIFICATION_ENTER_TREE.
	await get_tree().process_frame
	await get_tree().process_frame
	if not (terrain as Node).is_inside_tree():
		_failed("terrain_node_not_inside_tree")
		return

	var version := ""
	if terrain.has_method(&"get_version"):
		version = str(terrain.call(&"get_version"))
	if version != EXPECTED_VERSION:
		_failed("version_mismatch expected=%s got=%s" % [EXPECTED_VERSION, version])
		return

	var data: Object = terrain.get(&"data")
	if data == null:
		_failed("terrain.data_is_null")
		return
	if terrain.get(&"material") == null:
		_failed("terrain.material_is_null")
		return
	if terrain.get(&"assets") == null:
		_failed("terrain.assets_is_null")
		return

	# Import one small synthetic heightmap, the same entry point the
	# upstream code-generated demo uses (Terrain3DData.import_images).
	# 256x256 RF image, gentle ramp so get_height() is predictable:
	# height = (x / 255) * height_scale, offset applied on import.
	var img := Image.create_empty(REGION_SIZE, REGION_SIZE, false, Image.FORMAT_RF)
	for x in REGION_SIZE:
		var h := float(x) / float(REGION_SIZE - 1)
		for y in REGION_SIZE:
			img.set_pixel(x, y, Color(h, 0.0, 0.0, 1.0))
	terrain.set(&"region_size", REGION_SIZE)
	data.call(&"import_images", [img, null, null],
		Vector3(-REGION_SIZE / 2.0, 0.0, -REGION_SIZE / 2.0), 0.0, 10.0)
	await get_tree().process_frame

	var region_count := int(data.call(&"get_region_count"))
	if region_count < 1:
		_failed("no_region_after_import region_count=%d" % region_count)
		return
	var centre_height := float(data.call(&"get_height", Vector3.ZERO))
	if not is_finite(centre_height):
		_failed("get_height(centre)_not_finite value=%s" % centre_height)
		return
	# Ramp centre is ~0.5 * 10 = 5.0; allow wide tolerance for the
	# importer's sampling/interpolation, this is a smoke test.
	if centre_height < 1.0 or centre_height > 9.0:
		_failed("get_height(centre)_implausible value=%s expected_about_5" % centre_height)
		return

	print("TERRAIN3D_SMOKE_OK version=", version,
		" regions=", region_count,
		" centre_height=", snappedf(centre_height, 0.001))
	get_tree().quit(0)
