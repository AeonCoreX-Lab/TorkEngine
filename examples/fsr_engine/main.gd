extends Node
## TorkEngine FSR 3.1 SDK in-engine dispatch proof.
##
## Creates RenderingDevice textures, queues a driver callback
## (patches/0002: RenderingDevice.driver_callback_add_callable)
## with the FSR pass resources and their graph usages, and
## inside the callback records the FidelityFX temporal
## upscaler dispatch into the frame graph's own command buffer
## via the TorkFsrUpscaler GDExtension
## (modules/tork_upscale/godot). Two frames, 320x180 ->
## 480x270, constant-colour input, zero motion; the output
## readback must match the input colour.
##
## Prints FSR_ENGINE_DISPATCH_OK and quits 0 on success;
## FSR_ENGINE_FAIL <reason> and quits 1 otherwise. CI runs
## this on Mesa lavapipe (CPU Vulkan): it proves the engine
## wiring end to end, not real-GPU visuals or performance.

const RENDER_SIZE := Vector2i(320, 180)
const OUTPUT_SIZE := Vector2i(480, 270)
const INPUT_COLOR := Color(0.25, 0.5, 0.75, 1.0)
# Patch-0002 API via dynamic calls + enum ordinals, so the
# script parses on an unpatched binary too (it then fails
# cleanly on the has_method check below).
const DRIVER_RESOURCE_LOGICAL_DEVICE := 0
const DRIVER_RESOURCE_PHYSICAL_DEVICE := 1
const DRIVER_RESOURCE_COMMAND_BUFFER := 4
const DRIVER_RESOURCE_TEXTURE := 6
const DRIVER_RESOURCE_TEXTURE_DATA_FORMAT := 8
const CALLBACK_USAGE_TEXTURE_SAMPLE := 13
const CALLBACK_USAGE_STORAGE_IMAGE_READ_WRITE := 15

var _rd: RenderingDevice
var _fsr: Object
var _textures: Dictionary = {}
var _dispatch_errors: Array[int] = []
var _callback_handles_ok := false


func _ready() -> void:
	get_tree().quit(_run())


func _fail(reason: String) -> int:
	print("FSR_ENGINE_FAIL ", reason)
	return 1


func _make_texture(name: String, format: RenderingDevice.DataFormat,
		size: Vector2i, clear: Color) -> bool:
	var tf := RDTextureFormat.new()
	tf.format = format
	tf.width = size.x
	tf.height = size.y
	tf.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT \
			| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_TO_BIT
	var rid := _rd.texture_create(tf, RDTextureView.new())
	if not rid.is_valid():
		return false
	_textures[name] = rid
	_rd.texture_clear(rid, clear, 0, 1, 0, 1)
	return true


func _handle(name: String) -> int:
	return _rd.call("get_driver_resource",
			DRIVER_RESOURCE_TEXTURE, _textures[name], 0)


func _format(name: String) -> int:
	return _rd.call("get_driver_resource",
			DRIVER_RESOURCE_TEXTURE_DATA_FORMAT, _textures[name], 0)


func _on_driver_callback(command_buffer: int, frame: int) -> void:
	# The patch contract: the argument is the graph's native
	# command buffer, and get_driver_resource agrees inside
	# the callback (and only there).
	_callback_handles_ok = command_buffer != 0 \
			and _rd.call("get_driver_resource",
					DRIVER_RESOURCE_COMMAND_BUFFER, RID(), 0) \
					== command_buffer
	var params := {
		"command_buffer": command_buffer,
		"color": _handle("color"), "color_format": _format("color"),
		"depth": _handle("depth"), "depth_format": _format("depth"),
		"motion": _handle("motion"), "motion_format": _format("motion"),
		"dilated_depth": _handle("dilated_depth"),
		"dilated_depth_format": _format("dilated_depth"),
		"dilated_motion": _handle("dilated_motion"),
		"dilated_motion_format": _format("dilated_motion"),
		"reconstructed_depth": _handle("reconstructed_depth"),
		"reconstructed_depth_format": _format("reconstructed_depth"),
		"output": _handle("output"), "output_format": _format("output"),
		"render_width": RENDER_SIZE.x, "render_height": RENDER_SIZE.y,
		"output_width": OUTPUT_SIZE.x, "output_height": OUTPUT_SIZE.y,
		"jitter_x": 0.0 if frame == 0 else 0.25,
		"jitter_y": 0.0 if frame == 0 else -0.25,
		"sharpness": 0.0,
		"frame_time_ms": 16.6,
		"reset": frame == 0,
		"camera_near": 0.1,
		"camera_far": 100.0,
		"camera_fov_degrees": 60.0,
	}
	_dispatch_errors.append(_fsr.dispatch(params))


func _run() -> int:
	if not ClassDB.class_exists("TorkFsrUpscaler"):
		return _fail("TorkFsrUpscaler GDExtension not loaded")
	var main_rd := RenderingServer.get_rendering_device()
	if main_rd == null:
		return _fail("no RenderingDevice (Compatibility renderer?)")
	_rd = main_rd.create_local_device()
	if _rd == null:
		return _fail("create_local_device failed")
	if not _rd.has_method("driver_callback_add_callable"):
		return _fail("driver_callback_add_callable missing (patch 0002 not in binary)")

	var ok := true
	ok = ok and _make_texture("color",
			RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT,
			RENDER_SIZE, INPUT_COLOR)
	ok = ok and _make_texture("depth",
			RenderingDevice.DATA_FORMAT_R32_SFLOAT,
			RENDER_SIZE, Color(0.5, 0.0, 0.0))
	ok = ok and _make_texture("motion",
			RenderingDevice.DATA_FORMAT_R16G16_SFLOAT,
			RENDER_SIZE, Color(0, 0, 0, 0))
	# Shared resources at max render size (= output size here),
	# as the SDK requires.
	ok = ok and _make_texture("dilated_depth",
			RenderingDevice.DATA_FORMAT_R32_SFLOAT,
			OUTPUT_SIZE, Color(0, 0, 0, 0))
	ok = ok and _make_texture("dilated_motion",
			RenderingDevice.DATA_FORMAT_R16G16_SFLOAT,
			OUTPUT_SIZE, Color(0, 0, 0, 0))
	ok = ok and _make_texture("reconstructed_depth",
			RenderingDevice.DATA_FORMAT_R32_UINT,
			OUTPUT_SIZE, Color(0, 0, 0, 0))
	ok = ok and _make_texture("output",
			RenderingDevice.DATA_FORMAT_R16G16B16A16_SFLOAT,
			OUTPUT_SIZE, Color(0, 0, 0, 0))
	if not ok:
		return _fail("texture creation failed")

	_fsr = ClassDB.instantiate("TorkFsrUpscaler")
	var device: int = _rd.call("get_driver_resource",
			DRIVER_RESOURCE_LOGICAL_DEVICE, RID(), 0)
	var physical: int = _rd.call("get_driver_resource",
			DRIVER_RESOURCE_PHYSICAL_DEVICE, RID(), 0)
	if device == 0 or physical == 0:
		return _fail("native device handles are 0 (not Vulkan?)")
	var err: int = _fsr.create(device, physical,
			OUTPUT_SIZE.x, OUTPUT_SIZE.y, false, true, false)
	if err != 0:
		return _fail("FSR context create error %d" % err)

	# Graph usages must match the SDK states: inputs sampled
	# (SHADER_READ_ONLY_OPTIMAL), shared/output storage
	# read-write (GENERAL).
	var resources: Array = []
	for name in ["color", "depth", "motion"]:
		resources.append({"rid": _textures[name],
				"usage": CALLBACK_USAGE_TEXTURE_SAMPLE})
	for name in ["dilated_depth", "dilated_motion",
			"reconstructed_depth", "output"]:
		resources.append({"rid": _textures[name],
				"usage": CALLBACK_USAGE_STORAGE_IMAGE_READ_WRITE})

	for frame in 2:
		_callback_handles_ok = false
		err = _rd.call("driver_callback_add_callable",
				Callable(self, "_on_driver_callback").bind(frame),
				resources)
		if err != OK:
			return _fail("driver_callback_add_callable error %d" % err)
		_rd.submit()
		_rd.sync()
		if not _callback_handles_ok:
			return _fail("command buffer handle mismatch in callback")
		if _dispatch_errors.size() != frame + 1 \
				or _dispatch_errors[frame] != 0:
			return _fail("FSR dispatch error %s" % str(_dispatch_errors))
		# Outside the callback the handle must be gone.
		if _rd.call("get_driver_resource",
				DRIVER_RESOURCE_COMMAND_BUFFER, RID(), 0) != 0:
			return _fail("command buffer handle leaked outside callback")

	var data := _rd.texture_get_data(_textures["output"], 0)
	var pixels := OUTPUT_SIZE.x * OUTPUT_SIZE.y
	if data.size() < pixels * 8:
		return _fail("readback too small: %d bytes" % data.size())
	var mean := [0.0, 0.0, 0.0, 0.0]
	var nonzero := 0
	for i in pixels:
		for c in 4:
			var value := data.decode_half(i * 8 + c * 2)
			mean[c] += value
			if value != 0.0:
				nonzero += 1
	for c in 4:
		mean[c] /= pixels
	var expected := [INPUT_COLOR.r, INPUT_COLOR.g, INPUT_COLOR.b, INPUT_COLOR.a]
	for c in 4:
		if absf(mean[c] - expected[c]) > 0.05:
			return _fail("output mean %s deviates from input %s" % [
					str(mean), str(expected)])

	_fsr.destroy()
	for name in _textures:
		_rd.free_rid(_textures[name])
	print("FSR_ENGINE_DISPATCH_OK %dx%d -> %dx%d two frames, " % [
			RENDER_SIZE.x, RENDER_SIZE.y, OUTPUT_SIZE.x, OUTPUT_SIZE.y],
			"mean=", mean, " nonzero=", nonzero, "/", pixels * 4,
			" device=", _rd.get_device_name())
	return 0
