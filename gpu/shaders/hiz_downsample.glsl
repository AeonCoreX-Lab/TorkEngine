#[compute]
#version 450

// TorkEngine Hi-Z depth-pyramid downsample (mirrors tork_hiz).
//
// One dispatch builds one pyramid level: each output texel is the
// max (farthest) of its 2x2 footprint in the source, in the
// tork_hiz depth convention (0 = near, 1 = far, larger = farther).
// The harness chains dispatches level by level with a barrier
// between them, exactly as the tork_gpu frame graph schedules
// `hiz_build`.
//
// Level 0 reads Godot's resolved depth. Godot Forward+ uses
// reverse-Z (raw 1 = near, 0 = far), so the harness sets
// `reverse_z` for that first dispatch and this shader converts to
// the tork_hiz convention; later levels read the previous pyramid
// level (already converted) with `reverse_z = 0`.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D src_tex;
layout(set = 0, binding = 1, r32f) uniform restrict writeonly image2D dst_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 src_size;
	vec2 dst_size;
	float reverse_z; // 1.0 when src is Godot reverse-Z depth
	float pad;
} pc;

float to_tork_depth(float raw) {
	float depth = pc.reverse_z > 0.5 ? 1.0 - raw : raw;
	// Parity with tork_hiz::pyramid sanitise(): non-finite depth
	// becomes far (1.0) so a corrupt texel never acts as an
	// occluder; finite depth clamps to [0, 1].
	if (isnan(depth) || isinf(depth)) {
		return 1.0;
	}
	return clamp(depth, 0.0, 1.0);
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 dst_size = ivec2(pc.dst_size);
	if (pos.x >= dst_size.x || pos.y >= dst_size.y) {
		return;
	}
	ivec2 src_size = ivec2(pc.src_size);
	ivec2 base = pos * 2;
	// Clamp the 2x2 footprint at odd-sized edges: missing texels
	// reuse the edge texel, which keeps the max conservative.
	ivec2 p00 = min(base, src_size - 1);
	ivec2 p10 = min(base + ivec2(1, 0), src_size - 1);
	ivec2 p01 = min(base + ivec2(0, 1), src_size - 1);
	ivec2 p11 = min(base + ivec2(1, 1), src_size - 1);

	float farthest = max(
			max(to_tork_depth(texelFetch(src_tex, p00, 0).r),
					to_tork_depth(texelFetch(src_tex, p10, 0).r)),
			max(to_tork_depth(texelFetch(src_tex, p01, 0).r),
					to_tork_depth(texelFetch(src_tex, p11, 0).r)));
	imageStore(dst_img, pos, vec4(farthest, 0.0, 0.0, 0.0));
}
