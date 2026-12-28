#[compute]
#version 450

// TorkEngine texture-streaming resolve (own implementation):
// upscale the finest resident mip into the full-size texture a
// material samples, so streaming residency changes never force
// a material/shader switch — the bound texture is always the
// full-size one, its content sharpens as finer mips arrive.
// Bilinear manual filtering (storage-image write, samplerless
// read) matches what a linear sampler would produce closely
// enough for a resolve target; the source mip itself is real
// uploaded data, never generated detail.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D resident_mip;
layout(set = 0, binding = 1, rgba8) uniform restrict writeonly image2D resolved;

layout(push_constant, std430) uniform PushConstants {
	vec4 sizes; // src w, src h, dst w, dst h
} pc;

vec4 fetch_clamped(ivec2 pos, ivec2 size) {
	return texelFetch(resident_mip,
		clamp(pos, ivec2(0), size - ivec2(1)), 0);
}

void main() {
	ivec2 dst = ivec2(gl_GlobalInvocationID.xy);
	ivec2 dst_size = ivec2(pc.sizes.zw);
	if (dst.x >= dst_size.x || dst.y >= dst_size.y) {
		return;
	}
	ivec2 src_size = ivec2(pc.sizes.xy);
	// Texel-centre mapping, identical for same-size (identity).
	vec2 src_pos = (vec2(dst) + 0.5) * vec2(src_size) / vec2(dst_size) - 0.5;
	ivec2 base = ivec2(floor(src_pos));
	vec2 frac = src_pos - vec2(base);
	vec4 c00 = fetch_clamped(base, src_size);
	vec4 c10 = fetch_clamped(base + ivec2(1, 0), src_size);
	vec4 c01 = fetch_clamped(base + ivec2(0, 1), src_size);
	vec4 c11 = fetch_clamped(base + ivec2(1, 1), src_size);
	vec4 colour = mix(mix(c00, c10, frac.x), mix(c01, c11, frac.x), frac.y);
	imageStore(resolved, dst, colour);
}
