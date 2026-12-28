#[compute]
#version 450

// TorkEngine texture-streaming mip feedback (own
// implementation): the classic GPU feedback-buffer pattern
// (texture streaming in production engines since the virtual-
// texturing era). A material/prepass writes per-pixel UV
// derivatives (dFdx/dFdy of the texture UV, in texels) into an
// RGBA32F buffer; this pass reduces it to a 16-bin histogram of
// desired mip levels via atomicAdd. The CPU reads the histogram
// (64 bytes) and feeds the finest significantly-requested level
// into the streaming manager as an observation — real screen
// demand, not a distance guess.
//
// Desired mip from derivatives: footprint = max length of the
// derivative vectors (texels per pixel); mip = floor(log2(
// footprint)), clamped to the chain. Pixels with zero
// derivatives (background / unwritten) are ignored.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D uv_derivatives;
// 16 uint bins, one per mip level; caller zeroes before dispatch.
layout(set = 0, binding = 1, std430) buffer Histogram {
	uint bins[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // width, height, max_level, min_footprint
} pc;

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 size = ivec2(pc.params.xy);
	if (pos.x >= size.x || pos.y >= size.y) {
		return;
	}
	vec4 deriv = texelFetch(uv_derivatives, pos, 0);
	float footprint = max(length(deriv.xy), length(deriv.zw));
	if (footprint < max(pc.params.w, 1e-6)) {
		return;
	}
	int level = int(floor(log2(max(footprint, 1.0))));
	level = clamp(level, 0, int(pc.params.z));
	atomicAdd(bins[level], 1u);
}
