#[compute]
#version 450

// TorkEngine VAT bake (own implementation): skinned animation
// frames -> vertex animation texture. One invocation per texel
// (column = vertex, row = frame); the encode math is identical
// to modules/tork_crowdvat/src/bake.rs, which is the CPU ground
// truth. Position texel: normalised position in rgb, validity 1
// in a. Normal texel: n * 0.5 + 0.5 in rgb, validity 1 in a.
//
// Input buffer layout (VatBakePlan::pack_frames): positions then
// normals, each vec4 xyz/1, frame-major. has_normals = 0 writes
// straight-up normals so playback never samples garbage.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Frames {
	vec4 frames[];
};
layout(set = 0, binding = 1, rgba32f) uniform restrict writeonly image2D vat_position;
layout(set = 0, binding = 2, rgba32f) uniform restrict writeonly image2D vat_normal;

layout(push_constant, std430) uniform PushConstants {
	vec4 bounds_min; // xyz, vertex_count
	vec4 bounds_max; // xyz, frame_count
	vec4 params;     // has_normals, 0, 0, 0
} pc;

void main() {
	ivec2 texel = ivec2(gl_GlobalInvocationID.xy);
	int vertex_count = int(pc.bounds_min.w);
	int frame_count = int(pc.bounds_max.w);
	if (texel.x >= vertex_count || texel.y >= frame_count) {
		return;
	}
	int index = texel.y * vertex_count + texel.x;
	vec3 position = frames[index].xyz;
	vec3 extent = pc.bounds_max.xyz - pc.bounds_min.xyz;
	vec3 normalised = clamp(
		(position - pc.bounds_min.xyz) / max(extent, vec3(1e-9)),
		vec3(0.0), vec3(1.0));
	imageStore(vat_position, texel, vec4(normalised, 1.0));

	vec3 normal = vec3(0.0, 1.0, 0.0);
	if (pc.params.x > 0.5) {
		vec3 raw = frames[vertex_count * frame_count + index].xyz;
		float len = length(raw);
		if (len > 1e-12) {
			normal = raw / len;
		}
	}
	imageStore(vat_normal, texel, vec4(normal * 0.5 + 0.5, 1.0));
}
