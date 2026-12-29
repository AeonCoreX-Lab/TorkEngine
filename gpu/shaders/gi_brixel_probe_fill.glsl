#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 3b: screen-probe fill
// (own implementation; CPU ground truth
// modules/tork_gi/src/screen_probe.rs::fill_screen_probes).
//
// One invocation per probe ray (8x8 octahedral per probe by
// default): sphere-trace the sparse SDF brick atlas, shade a
// hit from the world radiance cache blended by confidence
// against the material fallback (emissive + albedo/pi *
// E_prev(hit) from the SH irradiance cache — the bounce term
// that keeps an empty radiance cache correct), shade a miss as
// background. Invalid (sky) probes fill as background.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer BrickIndex {
	int brick_index[];
};
layout(set = 0, binding = 2, std430) readonly buffer Atlas {
	vec4 atlas[];
};
layout(set = 0, binding = 3, std430) readonly buffer RadianceCache {
	vec4 radiance_cache[];
};
layout(set = 0, binding = 4, std430) readonly buffer ShCache {
	vec4 sh_cache[]; // previous frame, 9 vec4 per brick
};
layout(set = 0, binding = 5, std430) readonly buffer ProbeInfo {
	vec4 probe_info[];
};
layout(set = 0, binding = 6, std430) writeonly buffer ProbeRays {
	vec4 probe_rays[]; // radiance.rgb, hit distance (-1 = miss)
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset, has_normal, 0
} pc;

const float PI = 3.14159265359;

// --- sparse brick atlas sampling (shared shape with
// gi_cascade.glsl; layout in gpu_layout.rs) ---

bool voxel_record(ivec3 v, ivec3 brick_dims, out float sdf,
		out vec3 albedo, out vec3 emissive) {
	ivec3 brick = ivec3(floor(vec3(v) / 8.0));
	if (any(lessThan(brick, ivec3(0)))
			|| any(greaterThanEqual(brick, brick_dims))) {
		return false;
	}
	int slot = brick_index[(brick.z * brick_dims.y + brick.y)
			* brick_dims.x + brick.x];
	if (slot < 0) {
		return false;
	}
	ivec3 local = v - brick * 8;
	uint index = (uint(slot) * 512u
			+ uint((local.z * 8 + local.y) * 8 + local.x)) * 2u;
	vec4 a = atlas[index];
	vec4 b = atlas[index + 1u];
	sdf = a.x;
	albedo = a.yzw;
	emissive = b.xyz;
	return true;
}

void sample_brick(vec3 p, out float sdf, out vec3 albedo,
		out vec3 emissive) {
	vec3 origin = cfg[0].xyz;
	float voxel_size = cfg[0].w;
	ivec3 brick_dims = ivec3(cfg[1].xyz);
	float narrow_band = cfg[1].w;
	vec3 g = (p - origin) / voxel_size - 0.5;
	ivec3 base_voxel = ivec3(floor(g));
	vec3 frac = g - vec3(base_voxel);
	sdf = 0.0;
	albedo = vec3(0.0);
	emissive = vec3(0.0);
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			for (int dx = 0; dx < 2; dx++) {
				float w = (dx == 0 ? 1.0 - frac.x : frac.x)
						* (dy == 0 ? 1.0 - frac.y : frac.y)
						* (dz == 0 ? 1.0 - frac.z : frac.z);
				float s;
				vec3 a;
				vec3 e;
				if (voxel_record(base_voxel + ivec3(dx, dy, dz),
						brick_dims, s, a, e)) {
					sdf += s * w;
					albedo += a * w;
					emissive += e * w;
				} else {
					sdf += narrow_band * w;
					albedo += vec3(w);
				}
			}
		}
	}
}

float sample_sdf(vec3 p) {
	float sdf;
	vec3 albedo;
	vec3 emissive;
	sample_brick(p, sdf, albedo, emissive);
	return sdf;
}

vec3 sample_normal(vec3 p) {
	float e = cfg[0].w * 0.5;
	vec3 grad = vec3(
			sample_sdf(p + vec3(e, 0.0, 0.0))
					- sample_sdf(p - vec3(e, 0.0, 0.0)),
			sample_sdf(p + vec3(0.0, e, 0.0))
					- sample_sdf(p - vec3(0.0, e, 0.0)),
			sample_sdf(p + vec3(0.0, 0.0, e))
					- sample_sdf(p - vec3(0.0, 0.0, e)));
	float len = length(grad);
	return len > 1e-9 ? grad / len : vec3(0.0, 1.0, 0.0);
}

// --- radiance cache sample (trilinear, validity-renormalised;
// confidence = weighted validity of texels holding data,
// mirroring RadianceCache::sample_with_confidence) ---

bool cache_texel(ivec3 t, out vec3 radiance, out float validity) {
	ivec3 brick = ivec3(floor(vec3(t) / 4.0));
	ivec3 brick_dims = ivec3(cfg[1].xyz);
	if (any(lessThan(brick, ivec3(0)))
			|| any(greaterThanEqual(brick, brick_dims))) {
		return false;
	}
	int slot = brick_index[(brick.z * brick_dims.y + brick.y)
			* brick_dims.x + brick.x];
	if (slot < 0) {
		return false;
	}
	ivec3 local = t - brick * 4;
	uint index = uint(slot) * 64u
			+ uint((local.z * 4 + local.y) * 4 + local.x);
	vec4 entry = radiance_cache[index];
	radiance = entry.rgb;
	validity = entry.w;
	return true;
}

bool sample_radiance_cache(vec3 p, out vec3 radiance,
		out float confidence) {
	float texel_world = cfg[0].w * 2.0;
	vec3 g = (p - cfg[0].xyz) / texel_world - 0.5;
	ivec3 base = ivec3(floor(g));
	vec3 frac = g - vec3(base);
	vec3 sum = vec3(0.0);
	float weight_sum = 0.0;
	float valid_weight = 0.0;
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			for (int dx = 0; dx < 2; dx++) {
				float w = (dx == 0 ? 1.0 - frac.x : frac.x)
						* (dy == 0 ? 1.0 - frac.y : frac.y)
						* (dz == 0 ? 1.0 - frac.z : frac.z);
				vec3 r;
				float v;
				if (!cache_texel(base + ivec3(dx, dy, dz), r, v)) {
					continue;
				}
				if (v > 1e-6) {
					valid_weight += w;
				}
				sum += r * (w * v);
				weight_sum += w * v;
			}
		}
	}
	if (weight_sum <= 1e-6 || valid_weight <= 0.0) {
		radiance = vec3(0.0);
		confidence = 0.0;
		return false;
	}
	radiance = sum / weight_sum;
	confidence = clamp(weight_sum / valid_weight, 0.0, 1.0);
	return true;
}

// --- SH irradiance cache sample (previous frame) ---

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

vec3 sample_irradiance(vec3 p, vec3 normal) {
	vec3 background = cfg[2].xyz;
	vec3 sky = background * PI;
	float brick_world = cfg[0].w * 8.0;
	vec3 g = (p - cfg[0].xyz) / brick_world - 0.5;
	ivec3 base = ivec3(floor(g));
	vec3 frac = g - vec3(base);
	ivec3 brick_dims = ivec3(cfg[1].xyz);
	vec3 coeffs[9];
	for (int i = 0; i < 9; i++) {
		coeffs[i] = vec3(0.0);
	}
	float weight_sum = 0.0;
	float valid_weight = 0.0;
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			for (int dx = 0; dx < 2; dx++) {
				float w = (dx == 0 ? 1.0 - frac.x : frac.x)
						* (dy == 0 ? 1.0 - frac.y : frac.y)
						* (dz == 0 ? 1.0 - frac.z : frac.z);
				ivec3 brick = base + ivec3(dx, dy, dz);
				if (any(lessThan(brick, ivec3(0)))
						|| any(greaterThanEqual(brick, brick_dims))) {
					continue;
				}
				int slot = brick_index[(brick.z * brick_dims.y
						+ brick.y) * brick_dims.x + brick.x];
				if (slot < 0) {
					continue;
				}
				float validity = sh_cache[uint(slot) * 9u].w;
				if (validity > 1e-6) {
					valid_weight += w;
				}
				float vw = w * validity;
				for (int i = 0; i < 9; i++) {
					coeffs[i] += sh_cache[uint(slot) * 9u + uint(i)].rgb
							* vw;
				}
				weight_sum += vw;
			}
		}
	}
	if (weight_sum <= 1e-6 || valid_weight <= 0.0) {
		return sky;
	}
	float basis[9];
	sh_basis(normalize(normal), basis);
	float cosine_factors[9] = float[9](PI, 2.0 * PI / 3.0,
			2.0 * PI / 3.0, 2.0 * PI / 3.0, PI / 4.0, PI / 4.0,
			PI / 4.0, PI / 4.0, PI / 4.0);
	vec3 irradiance = vec3(0.0);
	for (int i = 0; i < 9; i++) {
		irradiance += coeffs[i] * (cosine_factors[i] * basis[i]);
	}
	irradiance = max(irradiance / weight_sum, vec3(0.0));
	float confidence = clamp(weight_sum / valid_weight, 0.0, 1.0);
	return mix(sky, irradiance, confidence);
}

// --- octahedral directions (Cigolle et al., JCGT 2014) ---

float sign_not_zero(float v) {
	return v >= 0.0 ? 1.0 : -1.0;
}

vec3 octa_direction(int i, int j, int res) {
	vec2 e = vec2(-1.0 + (float(i) + 0.5) * 2.0 / float(res),
			-1.0 + (float(j) + 0.5) * 2.0 / float(res));
	vec3 v = vec3(e.x, e.y, 1.0 - abs(e.x) - abs(e.y));
	if (v.z < 0.0) {
		v.xy = vec2((1.0 - abs(v.y)) * sign_not_zero(v.x),
				(1.0 - abs(v.x)) * sign_not_zero(v.y));
	}
	return normalize(v);
}

void main() {
	uint id = gl_GlobalInvocationID.x;
	int res = int(cfg[3].x);
	ivec2 probe_dims = ivec2(cfg[3].yz);
	uint dirs = uint(res * res);
	uint probe_count = uint(probe_dims.x * probe_dims.y);
	if (id >= probe_count * dirs) {
		return;
	}
	uint probe = id / dirs;
	int ray = int(id % dirs);
	vec3 background = cfg[2].xyz;
	vec4 info = probe_info[probe * 2u];
	if (info.w < 0.5) {
		probe_rays[id] = vec4(background, -1.0);
		return;
	}
	vec3 normal = probe_info[probe * 2u + 1u].xyz;
	float pushoff = cfg[5].z;
	vec3 origin = info.xyz + normal * pushoff;
	vec3 dir = octa_direction(ray % res, ray / res, res);
	float max_distance = cfg[2].w;
	float hit_eps = cfg[7].x;
	float min_step = cfg[0].w * 0.25;
	int max_steps = int(cfg[7].y);
	float t = 0.0;
	bool retried = false;
	for (int step = 0; step < max_steps; step++) {
		if (t > max_distance) {
			break;
		}
		vec3 p = origin + dir * t;
		float sdf;
		vec3 albedo;
		vec3 emissive;
		sample_brick(p, sdf, albedo, emissive);
		if (sdf < hit_eps) {
			vec3 hit_normal = sample_normal(p);
			if (t <= 0.0 && sdf >= 0.0
					&& dot(dir, hit_normal) > 0.0 && !retried) {
				// Leaving our own surface within the hit
				// epsilon: march past it once (mirrors the
				// CPU/cascade trace guard).
				retried = true;
				t += cfg[0].w;
				continue;
			}
			vec3 sample_point = p + hit_normal * pushoff;
			vec3 irradiance = sample_irradiance(sample_point,
					hit_normal);
			vec3 fallback = max(emissive, vec3(0.0))
					+ clamp(albedo, vec3(0.0), vec3(1.0))
							* irradiance / PI;
			vec3 cached;
			float confidence;
			vec3 shaded = fallback;
			if (sample_radiance_cache(sample_point, cached,
					confidence)) {
				shaded = mix(fallback, cached, confidence);
			}
			probe_rays[id] = vec4(max(shaded, vec3(0.0)), t);
			return;
		}
		t += max(sdf * 0.9, min_step);
	}
	probe_rays[id] = vec4(background, -1.0);
}
