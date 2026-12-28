class_name TorkRdCommon
extends RefCounted
## Shared RenderingDevice helpers for the TorkEngine GPU wiring
## modules (PSO cache, texture streaming, VAT/impostor baking).
## One place owns shader compilation, texture creation and
## compute dispatch so the modules cannot drift in conventions:
## `#[compute]` marker stripping, samplerless-extension
## injection for strict drivers, storage+sampling+copy-from
## usage on every texture the wiring reads back or samples.

## Compile a compute shader file to a shader RID. `defines` are
## injected as `#define NAME VALUE` after the `#version` line —
## this is how PSO variants are produced. Returns invalid RID
## and logs on failure; never returns a half-valid shader.
static func compile_compute(rd: RenderingDevice, path: String,
		defines: Dictionary = {}) -> RID:
	var source_text := FileAccess.get_file_as_string(path)
	if source_text.is_empty():
		push_error("TorkRd: cannot read shader %s" % path)
		return RID()
	source_text = source_text.replace("#[compute]", "")
	if source_text.contains("texture2D") \
			and not source_text.contains("GL_EXT_samplerless_texture_functions"):
		source_text = source_text.replace("#version 450",
				"#version 450\n#extension GL_EXT_samplerless_texture_functions : enable")
	if not defines.is_empty():
		var injected := ""
		var names := defines.keys()
		names.sort()
		for name in names:
			injected += "#define %s %s\n" % [name, str(defines[name])]
		var version_end := source_text.find("\n", source_text.find("#version"))
		if version_end < 0:
			push_error("TorkRd: shader %s has no #version line" % path)
			return RID()
		source_text = source_text.substr(0, version_end + 1) + injected \
				+ source_text.substr(version_end + 1)
	var source := RDShaderSource.new()
	source.language = RenderingDevice.SHADER_LANGUAGE_GLSL
	source.source_compute = source_text
	var spirv := rd.shader_compile_spirv_from_source(source)
	var error := spirv.get_stage_compile_error(
			RenderingDevice.SHADER_STAGE_COMPUTE)
	if not error.is_empty():
		push_error("TorkRd: shader %s failed to compile: %s" % [path, error])
		return RID()
	return rd.shader_create_from_spirv(spirv)


static func make_texture(rd: RenderingDevice, width: int, height: int,
		format: RenderingDevice.DataFormat,
		data: PackedByteArray = PackedByteArray()) -> RID:
	var fmt := RDTextureFormat.new()
	fmt.format = format
	fmt.width = maxi(width, 1)
	fmt.height = maxi(height, 1)
	fmt.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT \
			| RenderingDevice.TEXTURE_USAGE_STORAGE_BIT \
			| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT \
			| RenderingDevice.TEXTURE_USAGE_CAN_UPDATE_BIT
	if data.is_empty():
		return rd.texture_create(fmt, RDTextureView.new())
	return rd.texture_create(fmt, RDTextureView.new(), [data])


static func uniform(binding: int, type: RenderingDevice.UniformType,
		rid: RID) -> RDUniform:
	var u := RDUniform.new()
	u.binding = binding
	u.uniform_type = type
	u.add_id(rid)
	return u


## One compute dispatch with an optional preceding barrier.
## Push constants are a PackedFloat32Array/byte array the caller
## packed to the shader's declared layout.
static func dispatch(rd: RenderingDevice, pipeline: RID,
		uniform_set: RID, groups: Vector3i,
		push: PackedByteArray = PackedByteArray(),
		barrier_before: bool = false) -> void:
	var compute_list := rd.compute_list_begin()
	if barrier_before:
		rd.compute_list_add_barrier(compute_list)
	rd.compute_list_bind_compute_pipeline(compute_list, pipeline)
	rd.compute_list_bind_uniform_set(compute_list, uniform_set, 0)
	if not push.is_empty():
		rd.compute_list_set_push_constant(compute_list, push, push.size())
	rd.compute_list_dispatch(compute_list,
			maxi(groups.x, 1), maxi(groups.y, 1), maxi(groups.z, 1))
	rd.compute_list_end()


static func groups_for(size: Vector3i, local: Vector3i) -> Vector3i:
	return Vector3i(
			(size.x + local.x - 1) / local.x,
			(size.y + local.y - 1) / local.y,
			(size.z + local.z - 1) / local.z)


static func free_rid(rd: RenderingDevice, rid: RID) -> void:
	if rd != null and rid.is_valid():
		rd.free_rid(rid)
