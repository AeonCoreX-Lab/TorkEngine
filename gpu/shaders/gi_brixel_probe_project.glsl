#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 4: screen-probe SH
// projection + irradiance-cache emission (own implementation;
// CPU ground truth modules/tork_gi/src/sh.rs::project_octa +
// irradiance_cache.rs::emit).
//
// One invocation per probe: project its octahedral incoming
// radiance onto L2 spherical harmonics (2x2 sub-samples per
// texel, weights summing to 4*pi — identical quadrature to the
// CPU, so a constant field projects exactly), then atomically
// add the coefficients, fixed-point, into the accumulator of
// the SDF brick the probe sits in. The irradiance-update pass
// averages, temporally blends and propagates. Probes outside
// the brick grid or in unallocated bricks emit nowhere; their
// light still reached resolve through neighbouring bricks'
// propagation in earlier frames, and the resolve sky fallback
// covers the rest honestly.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer BrickIndex {
	int brick_index[];
};
layout(set = 0, binding = 2, std430) readonly buffer ProbeInfo {
	vec4 probe_info[];
};
layout(set = 0, binding = 3, std430) readonly buffer ProbeRays {
	vec4 probe_rays[];
};
layout(set = 0, binding = 4, std430) buffer ShAccum {
	int sh_accum[]; // per brick: 9*3 coeff + count, fixed-point
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset, has_normal, 0
} pc;

const float PI = 3.14159265359;

float sign_not_zero(float v) {
	return v >= 0.0 ? 1.0 : -1.0;
}

vec3 octa_decode(vec2 e) {
	vec3 v = vec3(e.x, e.y, 1.0 - abs(e.x) - abs(e.y));
	if (v.z < 0.0) {
		v.xy = vec2((1.0 - abs(v.y)) * sign_not_zero(v.x),
				(1.0 - abs(v.x)) * sign_not_zero(v.y));
	}
	return normalize(v);
}

void sh_basis(vec3 d, out float basis[9]) {
	basis[0] = 0.2820948;
	basis[1] = 0.4886025 * d.y;
	basis[2] = 0.4886025 * d.z;
	basis[3] = 0.4886025 * d.x;
	basis[4] = 1.0925484 * d.x * d.y;
	basis[5] = 1.0925484 * d.y * d.z;
	basis[6] = 0.3153916 * (3.0 * d.z * d.z - 1.0);
	basis[7] = 1.0925484 * d.x * d.z;
	basis[8] = 0.5462742 * (d.x * d.x - d.y * d.y);
}

void main() {
	uint probe = gl_GlobalInvocationID.x;
	ivec2 probe_dims = ivec2(cfg[3].yz);
	if (probe >= uint(probe_dims.x * probe_dims.y)) {
		return;
	}
	vec4 info = probe_info[probe * 2u];
	if (info.w < 0.5) {
		return;
	}
	// Brick the probe emits into.
	float brick_world = cfg[0].w * 8.0;
	ivec3 brick_dims = ivec3(cfg[1].xyz);
	ivec3 brick = ivec3(floor((info.xyz - cfg[0].xyz)
			/ brick_world));
	if (any(lessThan(brick, ivec3(0)))
			|| any(greaterThanEqual(brick, brick_dims))) {
		return;
	}
	int slot = brick_index[(brick.z * brick_dims.y + brick.y)
			* brick_dims.x + brick.x];
	if (slot < 0) {
		return;
	}
	int res = int(cfg[3].x);
	uint dirs = uint(res * res);
	vec3 coeffs[9];
	for (int i = 0; i < 9; i++) {
		coeffs[i] = vec3(0.0);
	}
	// 2x2 sub-samples per texel, weight 4*pi/(res^2 * 4).
	float weight = 4.0 * PI / float(res * res * 4);
	for (int j = 0; j < res; j++) {
		for (int i = 0; i < res; i++) {
			vec3 radiance = max(
					probe_rays[probe * dirs + uint(j * res + i)].rgb,
					vec3(0.0));
			for (int sj = 0; sj < 2; sj++) {
				for (int si = 0; si < 2; si++) {
					vec2 e = vec2(
							-1.0 + float(i * 2 + si) * 2.0
									/ float(res * 2)
									+ 1.0 / float(res * 2),
							-1.0 + float(j * 2 + sj) * 2.0
									/ float(res * 2)
									+ 1.0 / float(res * 2));
					float basis[9];
					sh_basis(octa_decode(e), basis);
					for (int k = 0; k < 9; k++) {
						coeffs[k] += radiance * (basis[k] * weight);
					}
				}
			}
		}
	}
	uint base = uint(slot) * 28u;
	float scale = cfg[6].w;
	for (int k = 0; k < 9; k++) {
		atomicAdd(sh_accum[base + uint(k * 3 + 0)],
				int(round(coeffs[k].r * scale)));
		atomicAdd(sh_accum[base + uint(k * 3 + 1)],
				int(round(coeffs[k].g * scale)));
		atomicAdd(sh_accum[base + uint(k * 3 + 2)],
				int(round(coeffs[k].b * scale)));
	}
	atomicAdd(sh_accum[base + 27u], 1);
}
