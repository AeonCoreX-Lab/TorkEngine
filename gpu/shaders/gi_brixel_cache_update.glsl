#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 2: radiance-cache update
// (own implementation; CPU ground truth
// modules/tork_gi/src/radiance_cache.rs::inject + decay).
//
// One invocation per cache texel (64 per allocated brick):
// decay validity, average this frame's injected fixed-point
// samples, blend toward the average (a texel with no validity
// takes it outright), raise validity, and clear the
// accumulator for the next frame. Clearing here, in the same
// invocation that consumed the values, needs no extra pass and
// cannot race: accumulators are only written by the inject
// dispatch, separated by a barrier.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) buffer RadianceCache {
	vec4 cache[]; // per texel: radiance.rgb, validity
};
layout(set = 0, binding = 2, std430) buffer RadianceAccum {
	int accum[]; // per texel: r, g, b, count (fixed-point)
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset history, 0, 0
} pc;

void main() {
	uint texel = gl_GlobalInvocationID.x;
	uint texel_count = uint(cfg[5].w) * 64u;
	if (texel >= texel_count) {
		return;
	}
	float blend = clamp(cfg[4].x, 0.01, 1.0);
	float decay = clamp(cfg[4].y, 0.0, 1.0);
	vec4 entry = cache[texel];
	if (pc.params.y > 0.5) {
		entry = vec4(0.0);
	} else {
		entry.w *= decay;
	}
	uint base = texel * 4u;
	int count = accum[base + 3u];
	if (count > 0) {
		float scale = cfg[6].z;
		vec3 average = vec3(
				float(accum[base + 0u]),
				float(accum[base + 1u]),
				float(accum[base + 2u]))
				/ (scale * float(count));
		average = max(average, vec3(0.0));
		if (entry.w <= 0.0) {
			entry.rgb = average;
			entry.w = blend;
		} else {
			entry.rgb = mix(entry.rgb, average, blend);
			entry.w += (1.0 - entry.w) * blend;
		}
	}
	accum[base + 0u] = 0;
	accum[base + 1u] = 0;
	accum[base + 2u] = 0;
	accum[base + 3u] = 0;
	cache[texel] = entry;
}
