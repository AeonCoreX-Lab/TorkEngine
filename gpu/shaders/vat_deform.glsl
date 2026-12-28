#[compute]
#version 450

// TorkEngine VAT playback deform (own implementation): sample
// the baked vertex animation texture for two adjacent frames,
// blend, and write deformed position+normal per vertex (per
// instance offset applied on the CPU side of the buffer: one
// dispatch deforms one agent; instanced crowd dispatch repeats
// with a different instance offset, or writes instance-major
// when instance_count > 1 and the VAT sample is shared).
//
// Sampling is texelFetch at exact texels — VAT data must never
// be filtered across vertices/frames. Frame pair + blend come
// from tork_crowdvat::VatClip::sample on the CPU.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D vat_position;
layout(set = 0, binding = 1) uniform texture2D vat_normal;
// Output: 2 vec4 per vertex per instance: position/1, normal/0.
layout(set = 0, binding = 2, std430) writeonly buffer Deformed {
	vec4 deformed[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 bounds_min; // xyz, vertex_count
	vec4 bounds_max; // xyz, blend
	vec4 params;     // frame_a, frame_b, instance_count, 0
	vec4 instance_offset; // xyz, 0 (single-instance placement)
} pc;

vec3 decode_position(vec4 texel) {
	return pc.bounds_min.xyz
		+ (pc.bounds_max.xyz - pc.bounds_min.xyz) * clamp(texel.rgb, 0.0, 1.0);
}

vec3 decode_normal(vec4 texel) {
	vec3 n = texel.rgb * 2.0 - 1.0;
	float len = length(n);
	return len > 1e-12 ? n / len : vec3(0.0, 1.0, 0.0);
}

void main() {
	int vertex = int(gl_GlobalInvocationID.x);
	int vertex_count = int(pc.bounds_min.w);
	if (vertex >= vertex_count) {
		return;
	}
	int frame_a = int(pc.params.x);
	int frame_b = int(pc.params.y);
	float blend = clamp(pc.bounds_max.w, 0.0, 1.0);
	vec3 pos_a = decode_position(texelFetch(vat_position, ivec2(vertex, frame_a), 0));
	vec3 pos_b = decode_position(texelFetch(vat_position, ivec2(vertex, frame_b), 0));
	vec3 nor_a = decode_normal(texelFetch(vat_normal, ivec2(vertex, frame_a), 0));
	vec3 nor_b = decode_normal(texelFetch(vat_normal, ivec2(vertex, frame_b), 0));
	vec3 position = mix(pos_a, pos_b, blend) + pc.instance_offset.xyz;
	vec3 normal = normalize(mix(nor_a, nor_b, blend) + vec3(0.0, 1e-9, 0.0));
	int instance_count = max(int(pc.params.z), 1);
	for (int instance = 0; instance < instance_count; instance++) {
		int base = (instance * vertex_count + vertex) * 2;
		deformed[base] = vec4(position, 1.0);
		deformed[base + 1] = vec4(normal, 0.0);
	}
}
