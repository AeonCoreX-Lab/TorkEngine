#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 1: radiance-cache
// injection (own implementation of the published GI-1.0 /
// FidelityFX Brixelizer GI structure; CPU ground truth in
// modules/tork_gi/src/radiance_cache.rs, layout contract in
// brixel_gpu_layout.rs).
//
// One invocation per 4x4 screen tile picks a deterministic
// jittered fragment (the screen-space voxelisation the
// technique documents), reconstructs its world position from
// depth, and atomically adds its lit radiance into the fixed-
// point accumulator of the radiance-cache texel (4x4x4 per
// allocated SDF brick) containing it. The harness injects the
// current frame's direct-lit colour at post-opaque time, so
// the cache holds direct radiance; multi-bounce arrives
// through the irradiance-cache fallback in probe shading and
// temporal accumulation. (The CPU solver accepts composited
// previous-frame samples for full feedback where a caller has
// them.)
//
// Integer atomics, not float: core GLSL/Vulkan everywhere the
// engine ships, no extension dependency.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer BrickIndex {
	int brick_index[];
};
layout(set = 0, binding = 2, std430) buffer RadianceAccum {
	int accum[]; // per texel: r, g, b, count (fixed-point)
};
layout(set = 0, binding = 3, std140) uniform Camera {
	vec4 cam_pos;
	vec4 cam_forward;
	vec4 cam_right;
	vec4 cam_up;
};
layout(set = 0, binding = 4) uniform texture2D color_tex;
layout(set = 0, binding = 5) uniform texture2D depth_tex;

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset, 0, 0
} pc;

float linear_depth(float raw) {
	float z = 1.0 - raw;
	float near = cam_pos.w;
	float far = cam_forward.w;
	return (near * far) / max(far - z * (far - near), 1e-6);
}

vec3 world_position(ivec2 pixel, float depth, vec2 screen_size) {
	vec2 uv = (vec2(pixel) + 0.5) / screen_size;
	vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
	float tan_half = cam_right.w;
	float aspect = cam_up.w;
	return cam_pos.xyz + cam_forward.xyz * depth
			+ cam_right.xyz * (ndc.x * tan_half * aspect * depth)
			+ cam_up.xyz * (ndc.y * tan_half * depth);
}

// Deterministic tile jitter: same tile + frame, same fragment,
// on every device (no RNG state to diverge).
uvec2 tile_jitter(uvec2 tile, uint frame) {
	uint h = tile.x * 0x9E3779B1u ^ tile.y * 0x85EBCA77u
			^ frame * 0xC2B2AE3Du;
	h ^= h >> 13u;
	h *= 0x27D4EB2Fu;
	h ^= h >> 15u;
	return uvec2(h & 3u, (h >> 2u) & 3u);
}

void main() {
	vec2 screen_size = cfg[6].xy;
	ivec2 tiles = ivec2(ceil(screen_size / 4.0));
	ivec2 tile = ivec2(gl_GlobalInvocationID.xy);
	if (tile.x >= tiles.x || tile.y >= tiles.y) {
		return;
	}
	uvec2 jitter = tile_jitter(uvec2(tile), uint(pc.params.x));
	ivec2 pixel = min(tile * 4 + ivec2(jitter),
			ivec2(screen_size) - 1);
	float raw_depth = texelFetch(depth_tex, pixel, 0).r;
	if (raw_depth <= 1e-4) {
		return; // sky injects nothing
	}
	vec3 radiance = clamp(texelFetch(color_tex, pixel, 0).rgb,
			vec3(0.0), vec3(64.0));
	vec3 point = world_position(pixel, linear_depth(raw_depth),
			screen_size);

	vec3 origin = cfg[0].xyz;
	float voxel_size = cfg[0].w;
	float brick_world = voxel_size * 8.0;
	ivec3 brick_dims = ivec3(cfg[1].xyz);
	ivec3 brick = ivec3(floor((point - origin) / brick_world));
	if (any(lessThan(brick, ivec3(0)))
			|| any(greaterThanEqual(brick, brick_dims))) {
		return;
	}
	int slot = brick_index[(brick.z * brick_dims.y + brick.y)
			* brick_dims.x + brick.x];
	if (slot < 0) {
		return; // empty space caches nothing
	}
	vec3 brick_min = origin + vec3(brick) * brick_world;
	ivec3 local = clamp(ivec3(floor((point - brick_min)
			/ (brick_world * 0.25))), ivec3(0), ivec3(3));
	uint texel = uint(slot) * 64u
			+ uint((local.z * 4 + local.y) * 4 + local.x);
	uint base = texel * 4u;
	float scale = cfg[6].z;
	atomicAdd(accum[base + 0u], int(round(radiance.r * scale)));
	atomicAdd(accum[base + 1u], int(round(radiance.g * scale)));
	atomicAdd(accum[base + 2u], int(round(radiance.b * scale)));
	atomicAdd(accum[base + 3u], 1);
}
