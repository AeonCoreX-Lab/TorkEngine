#[compute]
#version 450

// TorkEngine radiance-cascade probe classification (own
// implementation): one invocation per probe of one cascade level.
// Probes in free space stay on their grid point; probes buried
// shallowly in geometry relocate along the SDF gradient to just
// outside the surface; probes buried deeper than half the spacing
// deactivate. Mirrors classify_probe in
// modules/tork_gi/src/cascade3.rs (DDGI classification/relocation
// idea, Majercik et al., JCGT 2019/2021).
//
// Layout contract: modules/tork_gi/src/gpu_layout.rs. Active flag:
// 0 inactive, 1 active on grid, 2 active relocated.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

// 10 vec4 per level (see GpuCascadePlan::level_config_vec4s).
layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer BrickIndex {
	int brick_index[];
};
layout(set = 0, binding = 2, std430) readonly buffer Atlas {
	vec4 atlas[];
};
layout(set = 0, binding = 3, std430) writeonly buffer Probes {
	vec4 probes[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // level, 0, 0, 0
} pc;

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

// Trilinear brick-atlas sample; unallocated corners contribute
// the narrow band / white albedo, exactly as the CPU grid does.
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
	return len > 1e-9 ? grad / len : vec3(0.0);
}

void main() {
	uint level = uint(pc.params.x);
	uint base = level * 10u;
	ivec3 dims = ivec3(cfg[base + 2u].xyz);
	uint probe_count = uint(dims.x * dims.y * dims.z);
	uint id = gl_GlobalInvocationID.x;
	if (id >= probe_count) {
		return;
	}
	ivec3 coord = ivec3(
			int(id % uint(dims.x)),
			int((id / uint(dims.x)) % uint(dims.y)),
			int(id / uint(dims.x * dims.y)));
	float spacing = cfg[base + 9u].x;
	vec3 grid_pos = cfg[base].xyz + vec3(coord) * spacing;
	uint probe_offset = uint(cfg[base + 3u].y);
	bool relocate = cfg[base + 6u].z > 0.5;

	float d = sample_sdf(grid_pos, base);
	vec3 position = grid_pos;
	float active_flag = 1.0;
	if (d < 0.0) {
		active_flag = 0.0;
		if (relocate && -d <= spacing * 0.5) {
			vec3 normal = sample_normal(grid_pos, base);
			if (length(normal) > 0.5) {
				vec3 moved = grid_pos + normal * (-d + spacing * 0.05);
				if (sample_sdf(moved, base) >= 0.0) {
					position = moved;
					active_flag = 2.0;
				}
			}
		}
	}
	probes[probe_offset + id] = vec4(position, active_flag);
}
