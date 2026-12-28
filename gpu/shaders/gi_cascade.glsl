#[compute]
#version 450

// TorkEngine 3D radiance cascades, GPU port (own implementation
// of the published method: Sannikov, "Radiance Cascades", 2023;
// interval merging and the bilinear/trilinear fix after Osborne
// & Sannikov, RAS Techniques and Instruments, 2024, Appendix A).
//
// One invocation per ray of one cascade level; the harness
// dispatches levels top-down with a barrier between them, so each
// level merges an already-merged upper level. Per ray:
//   1. sphere-trace the level's distance interval
//      [(2^l - 1)L, (2^(l+1) - 1)L] through the brick SDF atlas
//      (Brixelizer-style sparse bricks, gi_voxelise.glsl);
//   2. shade a hit as emissive + albedo/pi * E_prev(hit), where
//      E_prev is the previous frame's level-0 irradiance field
//      (recursive multi-bounce feedback, DDGI-style);
//   3. merge with the upper level (plain trilinear sampling of
//      the ray's four exact octahedral children, or the
//      trilinear fix: slanted segment traces to each surrounding
//      upper probe, merged per-neighbour before averaging);
//   4. blend over the previous frame's ray with adaptive
//      hysteresis (large changes decay history weight).
//
// This mirrors modules/tork_gi/src/cascade3.rs + solver.rs, the
// CPU ground truth; layout contract in gpu_layout.rs. Rays are
// vec4 (radiance.rgb, transmittance): the interval algebra
// L = L_near + T_near * L_far, T = T_near * T_far.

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
layout(set = 0, binding = 3, std430) readonly buffer Probes {
	vec4 probes[];
};
layout(set = 0, binding = 4, std430) buffer Rays {
	vec4 rays[];
};
layout(set = 0, binding = 5, std430) readonly buffer PrevRays {
	vec4 prev_rays[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // level, reset history, frame index, 0
} pc;

const float PI = 3.14159265359;

// --- brick atlas sampling (shared shape with gi_probe_classify) ---

bool voxel_record(ivec3 v, vec3 brick_origin, float voxel_size, ivec3 brick_dims,
		out float sdf, out vec3 albedo, out vec3 emissive) {
	ivec3 brick = ivec3(floor(vec3(v) / 8.0));
	if (any(lessThan(brick, ivec3(0))) || any(greaterThanEqual(brick, brick_dims))) {
		return false;
	}
	int slot = brick_index[(brick.z * brick_dims.y + brick.y) * brick_dims.x + brick.x];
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

void sample_brick(vec3 p, uint base, out float sdf, out vec3 albedo, out vec3 emissive) {
	vec3 brick_origin = cfg[base + 7u].xyz;
	float voxel_size = cfg[base + 7u].w;
	ivec3 brick_dims = ivec3(cfg[base + 8u].xyz);
	float narrow_band = cfg[base + 8u].w;
	vec3 g = (p - brick_origin) / voxel_size - 0.5;
	ivec3 base_voxel = ivec3(floor(g));
	vec3 frac = g - vec3(base_voxel);
	float sdfs[8];
	vec3 albedos[8];
	vec3 emissives[8];
	int n = 0;
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			for (int dx = 0; dx < 2; dx++) {
				float s;
				vec3 a;
				vec3 e;
				if (voxel_record(base_voxel + ivec3(dx, dy, dz), brick_origin,
						voxel_size, brick_dims, s, a, e)) {
					sdfs[n] = s;
					albedos[n] = a;
					emissives[n] = e;
				} else {
					sdfs[n] = narrow_band;
					albedos[n] = vec3(1.0);
					emissives[n] = vec3(0.0);
				}
				n++;
			}
		}
	}
	vec3 w0 = 1.0 - frac;
	float weights[8] = float[8](
			w0.x * w0.y * w0.z, frac.x * w0.y * w0.z,
			w0.x * frac.y * w0.z, frac.x * frac.y * w0.z,
			w0.x * w0.y * frac.z, frac.x * w0.y * frac.z,
			w0.x * frac.y * frac.z, frac.x * frac.y * frac.z);
	sdf = 0.0;
	albedo = vec3(0.0);
	emissive = vec3(0.0);
	for (int i = 0; i < 8; i++) {
		sdf += sdfs[i] * weights[i];
		albedo += albedos[i] * weights[i];
		emissive += emissives[i] * weights[i];
	}
}

float sample_sdf(vec3 p, uint base) {
	float sdf;
	vec3 albedo;
	vec3 emissive;
	sample_brick(p, base, sdf, albedo, emissive);
	return sdf;
}

vec3 sample_normal(vec3 p, uint base) {
	float e = cfg[base + 7u].w * 0.5;
	vec3 grad = vec3(
			sample_sdf(p + vec3(e, 0.0, 0.0), base)
					- sample_sdf(p - vec3(e, 0.0, 0.0), base),
			sample_sdf(p + vec3(0.0, e, 0.0), base)
					- sample_sdf(p - vec3(0.0, e, 0.0), base),
			sample_sdf(p + vec3(0.0, 0.0, e), base)
					- sample_sdf(p - vec3(0.0, 0.0, e), base));
	float len = length(grad);
	return len > 1e-9 ? grad / len : vec3(0.0, 1.0, 0.0);
}

// --- octahedral directions (Cigolle et al., JCGT 2014) ---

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

vec3 octa_direction(int i, int j, int res) {
	vec2 center = vec2(-1.0 + (float(i) + 0.5) * 2.0 / float(res),
			-1.0 + (float(j) + 0.5) * 2.0 / float(res));
	return octa_decode(center);
}

// --- previous-frame irradiance (bounce feedback) ---

// Trilinear sample of one level-0 ray index from the previous
// frame's field, renormalised over active probes.
vec3 sample_prev_ray(vec3 point, int ray_index) {
	ivec3 dims = ivec3(cfg[2].xyz);
	float spacing = cfg[9].x;
	vec3 g = clamp((point - cfg[0].xyz) / spacing, vec3(0.0), vec3(dims) - 1.0);
	ivec3 base_coord = ivec3(floor(g));
	vec3 frac = g - vec3(base_coord);
	vec3 sum = vec3(0.0);
	float weight_sum = 0.0;
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			for (int dx = 0; dx < 2; dx++) {
				ivec3 coord = min(base_coord + ivec3(dx, dy, dz), dims - 1);
				uint probe_index = uint((coord.z * dims.y + coord.y) * dims.x + coord.x);
				vec4 probe = probes[probe_index];
				if (probe.w < 0.5) {
					continue;
				}
				float w = (dx == 0 ? 1.0 - frac.x : frac.x)
						* (dy == 0 ? 1.0 - frac.y : frac.y)
						* (dz == 0 ? 1.0 - frac.z : frac.z);
				int dirs = int(cfg[3].x) * int(cfg[3].x);
				sum += prev_rays[probe_index * uint(dirs) + uint(ray_index)].rgb * w;
				weight_sum += w;
			}
		}
	}
	return weight_sum > 1e-9 ? sum / weight_sum : cfg[1].xyz;
}

// Cosine-weighted irradiance from the previous field:
// E = pi * sum(w_i L_i) / sum(w_i), exact pi * L for constant L.
vec3 prev_irradiance(vec3 point, vec3 normal) {
	int res = int(cfg[3].x);
	vec3 weighted = vec3(0.0);
	float weight_sum = 0.0;
	for (int j = 0; j < res; j++) {
		for (int i = 0; i < res; i++) {
			vec3 dir = octa_direction(i, j, res);
			float w = max(dot(dir, normal), 0.0);
			if (w <= 0.0) {
				continue;
			}
			weighted += sample_prev_ray(point, j * res + i) * w;
			weight_sum += w;
		}
	}
	return weight_sum > 0.0 ? weighted * (PI / weight_sum) : vec3(0.0);
}

// --- interval tracing ---

// Sphere-trace one interval segment; returns the interval
// (radiance, transmittance): opaque shaded hit or empty.
vec4 trace_interval(vec3 origin, vec3 dir, float t_min, float t_max, uint base) {
	float voxel_size = cfg[base + 7u].w;
	float hit_eps = cfg[base + 9u].z;
	float min_step = voxel_size * 0.25;
	int max_steps = int(cfg[base + 6u].w);
	float start = max(t_min, 0.0);
	float t = 0.0;
	float length_max = t_max - start;
	bool retried = false;
	for (int step = 0; step < max_steps; step++) {
		if (t > length_max) {
			break;
		}
		vec3 p = origin + dir * (start + t);
		float sdf;
		vec3 albedo;
		vec3 emissive;
		sample_brick(p, base, sdf, albedo, emissive);
		if (sdf < hit_eps) {
			vec3 normal = sample_normal(p, base);
			if (t <= 0.0 && sdf >= 0.0 && dot(dir, normal) > 0.0 && !retried) {
				// Segment start sits within the hit epsilon of a
				// surface the ray is leaving: not a block (mirrors
				// the CPU brick backend). March past it once.
				retried = true;
				t += voxel_size;
				continue;
			}
			vec3 radiance = emissive;
			float bounce = cfg[base + 5u].z;
			if (bounce > 0.0 && pc.params.y < 0.5) {
				float bias = cfg[base + 5u].w;
				vec3 irradiance = prev_irradiance(p + normal * bias, normal);
				radiance += clamp(albedo, vec3(0.0), vec3(1.0))
						* irradiance * (bounce / PI);
			}
			return vec4(radiance, 0.0);
		}
		t += max(sdf * 0.9, min_step);
	}
	return vec4(0.0, 0.0, 0.0, 1.0);
}

vec4 merge_interval(vec4 near_interval, vec4 far_interval) {
	return vec4(near_interval.rgb + far_interval.rgb * near_interval.a,
			near_interval.a * far_interval.a);
}

// Average of the four exact octahedral children of texel (i, j)
// in one upper probe's ray set.
vec4 child_average(uint upper_probe_index, int i, int j, int upper_res,
		uint upper_ray_offset) {
	uint dirs = uint(upper_res * upper_res);
	uint base_index = upper_ray_offset + upper_probe_index * dirs;
	vec4 sum = vec4(0.0);
	sum += rays[base_index + uint((2 * j) * upper_res + 2 * i)];
	sum += rays[base_index + uint((2 * j) * upper_res + 2 * i + 1)];
	sum += rays[base_index + uint((2 * j + 1) * upper_res + 2 * i)];
	sum += rays[base_index + uint((2 * j + 1) * upper_res + 2 * i + 1)];
	return sum * 0.25;
}

void main() {
	uint level = uint(pc.params.x);
	uint base = level * 10u;
	ivec3 dims = ivec3(cfg[base + 2u].xyz);
	int res = int(cfg[base + 3u].x);
	uint probe_offset = uint(cfg[base + 3u].y);
	uint ray_offset = uint(cfg[base + 3u].z);
	float upper_ray_offset_f = cfg[base + 3u].w;
	uint dirs = uint(res * res);
	uint probe_count = uint(dims.x * dims.y * dims.z);
	uint id = gl_GlobalInvocationID.x;
	if (id >= probe_count * dirs) {
		return;
	}
	uint probe_local = id / dirs;
	int ray_local = int(id % dirs);
	int i = ray_local % res;
	int j = ray_local / res;
	vec4 probe = probes[probe_offset + probe_local];
	if (probe.w < 0.5) {
		rays[ray_offset + id] = vec4(0.0, 0.0, 0.0, 1.0);
		return;
	}
	vec3 pos = probe.xyz;
	vec3 dir = octa_direction(i, j, res);
	float t_min = cfg[base + 5u].x;
	float t_max = cfg[base + 5u].y;
	vec3 background = cfg[base + 1u].xyz;

	vec4 merged;
	if (upper_ray_offset_f < 0.0) {
		// Top level merges against the background.
		vec4 own = trace_interval(pos, dir, t_min, t_max, base);
		merged = merge_interval(own, vec4(background, 0.0));
	} else {
		uint upper_ray_offset = uint(upper_ray_offset_f);
		uint upper_probe_offset = probe_offset + probe_count;
		ivec3 upper_dims = ivec3(cfg[base + 4u].xyz);
		int upper_res = int(cfg[base + 4u].w);
		float upper_spacing = cfg[base + 9u].y;
		bool trilinear_fix = cfg[base + 6u].y > 0.5;
		// 8 surrounding upper probes with trilinear weights.
		vec3 g = clamp((pos - cfg[base].xyz) / upper_spacing,
				vec3(0.0), vec3(upper_dims) - 1.0);
		ivec3 base_coord = ivec3(floor(g));
		vec3 frac = g - vec3(base_coord);
		if (!trilinear_fix) {
			vec4 own = trace_interval(pos, dir, t_min, t_max, base);
			vec4 far_interval = vec4(0.0);
			float weight_sum = 0.0;
			for (int dz = 0; dz < 2; dz++) {
				for (int dy = 0; dy < 2; dy++) {
					for (int dx = 0; dx < 2; dx++) {
						ivec3 coord = min(base_coord + ivec3(dx, dy, dz), upper_dims - 1);
						uint upper_local = uint((coord.z * upper_dims.y + coord.y)
								* upper_dims.x + coord.x);
						if (probes[upper_probe_offset + upper_local].w < 0.5) {
							continue;
						}
						float w = (dx == 0 ? 1.0 - frac.x : frac.x)
								* (dy == 0 ? 1.0 - frac.y : frac.y)
								* (dz == 0 ? 1.0 - frac.z : frac.z);
						far_interval += child_average(upper_local, i, j,
								upper_res, upper_ray_offset) * w;
						weight_sum += w;
					}
				}
			}
			far_interval = weight_sum > 1e-9
					? far_interval / weight_sum
					: vec4(background, 0.0);
			merged = merge_interval(own, far_interval);
		} else {
			// Trilinear fix: slanted segment to each upper
			// probe's interval start, merged per-neighbour.
			vec3 start = pos + dir * t_min;
			vec4 sum = vec4(0.0);
			float weight_sum = 0.0;
			for (int dz = 0; dz < 2; dz++) {
				for (int dy = 0; dy < 2; dy++) {
					for (int dx = 0; dx < 2; dx++) {
						ivec3 coord = min(base_coord + ivec3(dx, dy, dz), upper_dims - 1);
						uint upper_local = uint((coord.z * upper_dims.y + coord.y)
								* upper_dims.x + coord.x);
						float w = (dx == 0 ? 1.0 - frac.x : frac.x)
								* (dy == 0 ? 1.0 - frac.y : frac.y)
								* (dz == 0 ? 1.0 - frac.z : frac.z);
						if (w <= 0.0) {
							continue;
						}
						weight_sum += w;
						vec4 upper_probe = probes[upper_probe_offset + upper_local];
						if (upper_probe.w < 0.5) {
							// Buried upper probe: its share is
							// background, not renormalised onto
							// neighbours across the occluder.
							sum += vec4(background, 0.0) * w;
							continue;
						}
						vec3 end = upper_probe.xyz + dir * t_max;
						vec3 segment = end - start;
						float segment_length = length(segment);
						vec4 own = segment_length > 1e-9
								? trace_interval(start, segment / segment_length,
										0.0, segment_length, base)
								: vec4(0.0, 0.0, 0.0, 1.0);
						vec4 far_interval = child_average(upper_local, i, j,
								upper_res, upper_ray_offset);
						sum += merge_interval(own, far_interval) * w;
					}
				}
			}
			merged = weight_sum > 1e-9
					? sum / weight_sum
					: vec4(background, 0.0);
		}
	}

	// Temporal hysteresis with adaptive decay on large change.
	float hysteresis = cfg[base + 6u].x;
	if (pc.params.y < 0.5 && hysteresis > 0.0) {
		vec4 prev = prev_rays[ray_offset + id];
		float delta = abs(dot(merged.rgb - prev.rgb,
				vec3(0.2126, 0.7152, 0.0722)));
		float change_scale = cfg[base + 9u].w;
		float h = change_scale > 0.0
				? hysteresis * exp(-delta / change_scale)
				: hysteresis;
		h = clamp(h, 0.0, 0.98);
		merged.rgb = mix(merged.rgb, prev.rgb, h);
	}
	rays[ray_offset + id] = merged;
}
