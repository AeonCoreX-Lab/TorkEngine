#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 5: SH irradiance-cache
// update (own implementation; CPU ground truth
// modules/tork_gi/src/irradiance_cache.rs::emit + propagate +
// decay).
//
// One invocation per allocated brick: decay validity, average
// the screen-probe SH emitted into this brick this frame and
// blend with hysteresis (first measurement takes full
// validity), propagate the validity-weighted neighbour average
// from the previous frame's buffer (fill for low-validity
// bricks, smoothing for confident ones, validity spreading at
// a 0.9 discount per hop), write the next ping-pong buffer and
// clear the accumulator. Neighbours read the previous buffer,
// so propagation moves one brick per frame and never cascades
// across the grid in a single dispatch — the same snapshot
// discipline as the CPU propagate.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer BrickIndex {
	int brick_index[];
};
layout(set = 0, binding = 2, std430) readonly buffer BrickList {
	ivec4 bricks[]; // coord.xyz, slot
};
layout(set = 0, binding = 3, std430) readonly buffer ShPrev {
	vec4 sh_prev[]; // 9 vec4 per brick, coeff0.w = validity
};
layout(set = 0, binding = 4, std430) buffer ShAccum {
	int sh_accum[]; // per brick: 9*3 coeff + count, fixed-point
};
layout(set = 0, binding = 5, std430) writeonly buffer ShNext {
	vec4 sh_next[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset history, 0, 0
} pc;

void main() {
	uint slot = gl_GlobalInvocationID.x;
	if (slot >= uint(cfg[5].w)) {
		return;
	}
	float hysteresis = clamp(cfg[4].z, 0.0, 0.98);
	float decay = clamp(cfg[4].w, 0.0, 1.0);
	bool reset = pc.params.y > 0.5;

	vec3 coeffs[9];
	for (int i = 0; i < 9; i++) {
		coeffs[i] = reset ? vec3(0.0)
				: sh_prev[slot * 9u + uint(i)].rgb;
	}
	float validity = reset ? 0.0 : sh_prev[slot * 9u].w * decay;

	uint base = slot * 28u;
	int count = sh_accum[base + 27u];
	if (count > 0) {
		float scale = cfg[6].w;
		vec3 average[9];
		for (int i = 0; i < 9; i++) {
			average[i] = vec3(
					float(sh_accum[base + uint(i * 3 + 0)]),
					float(sh_accum[base + uint(i * 3 + 1)]),
					float(sh_accum[base + uint(i * 3 + 2)]))
					/ (scale * float(count));
		}
		if (validity <= 0.0) {
			for (int i = 0; i < 9; i++) {
				coeffs[i] = average[i];
			}
			validity = 1.0;
		} else {
			for (int i = 0; i < 9; i++) {
				coeffs[i] = mix(average[i], coeffs[i], hysteresis);
			}
			validity += (1.0 - validity) * (1.0 - hysteresis);
		}
	}
	for (int i = 0; i < 28; i++) {
		sh_accum[base + uint(i)] = 0;
	}

	// Neighbour propagation from the previous buffer.
	if (!reset) {
		ivec3 coord = bricks[slot].xyz;
		ivec3 brick_dims = ivec3(cfg[1].xyz);
		vec3 neighbour_sum[9];
		for (int i = 0; i < 9; i++) {
			neighbour_sum[i] = vec3(0.0);
		}
		float weight_sum = 0.0;
		ivec3 offsets[6] = ivec3[6](
				ivec3(-1, 0, 0), ivec3(1, 0, 0),
				ivec3(0, -1, 0), ivec3(0, 1, 0),
				ivec3(0, 0, -1), ivec3(0, 0, 1));
		for (int n = 0; n < 6; n++) {
			ivec3 neighbour = coord + offsets[n];
			if (any(lessThan(neighbour, ivec3(0)))
					|| any(greaterThanEqual(neighbour, brick_dims))) {
				continue;
			}
			int nslot = brick_index[(neighbour.z * brick_dims.y
					+ neighbour.y) * brick_dims.x + neighbour.x];
			if (nslot < 0) {
				continue;
			}
			float nvalidity = sh_prev[uint(nslot) * 9u].w * decay;
			if (nvalidity <= 0.0) {
				continue;
			}
			for (int i = 0; i < 9; i++) {
				neighbour_sum[i] += sh_prev[uint(nslot) * 9u
						+ uint(i)].rgb * nvalidity;
			}
			weight_sum += nvalidity;
		}
		if (weight_sum > 1e-6) {
			float fill = clamp(cfg[5].x, 0.0, 1.0);
			float smoothing = clamp(cfg[5].y, 0.0, 1.0);
			float alpha = clamp(fill * (1.0 - validity)
					+ smoothing * validity, 0.0, 1.0);
			if (alpha > 0.0) {
				for (int i = 0; i < 9; i++) {
					vec3 neighbour_average =
							neighbour_sum[i] / weight_sum;
					coeffs[i] = mix(coeffs[i], neighbour_average,
							alpha);
				}
				float spread = clamp(weight_sum / 6.0, 0.0, 1.0)
						* 0.9;
				if (spread > validity) {
					validity += (spread - validity) * alpha;
				}
			}
		}
	}

	for (int i = 0; i < 9; i++) {
		sh_next[slot * 9u + uint(i)] = vec4(coeffs[i],
				i == 0 ? validity : 0.0);
	}
}
