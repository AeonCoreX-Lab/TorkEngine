#[compute]
#version 450

// TorkEngine cascade GI screen sample (own implementation):
// reconstruct each pixel's world position/normal from depth (and
// the Forward+ normal buffer when present), sample the level-0
// radiance-cascade field's cosine-weighted irradiance, and write
// E/pi * intensity into the GI texture the postfx pass composites
// (same scale convention as the legacy gi_update gather).
//
// Camera uniform buffer layout: modules/tork_postfx/src/ssgi_gpu.rs
// (position/near, forward/far, right/tan(half-fov), up/aspect).
// Normal buffer is view-space (Godot docs); when absent (Mobile
// renderer) normals come from depth derivatives.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) readonly buffer Probes {
	vec4 probes[];
};
layout(set = 0, binding = 2, std430) readonly buffer Rays {
	vec4 rays[];
};
layout(set = 0, binding = 3, std140) uniform Camera {
	vec4 cam_pos;     // xyz, near
	vec4 cam_forward; // xyz, far
	vec4 cam_right;   // xyz, tan(half fov)
	vec4 cam_up;      // xyz, aspect
};
layout(set = 0, binding = 4) uniform texture2D depth_tex;
layout(set = 0, binding = 5) uniform texture2D normal_tex;
layout(set = 0, binding = 6, rgba16f) uniform restrict writeonly image2D gi_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 input_size;
	vec2 output_size;
	float intensity;
	float has_normal_texture;
	float _pad0;
	float _pad1;
} pc;

const float PI = 3.14159265359;

float linear_depth(float raw) {
	// Godot reverse-Z: raw 1 at near, 0 at far.
	float z = 1.0 - raw;
	float near = cam_pos.w;
	float far = cam_forward.w;
	return (near * far) / max(far - z * (far - near), 1e-6);
}

vec3 world_position(ivec2 pixel, float depth) {
	vec2 uv = (vec2(pixel) + 0.5) / pc.input_size;
	vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
	float tan_half = cam_right.w;
	float aspect = cam_up.w;
	return cam_pos.xyz + cam_forward.xyz * depth
			+ cam_right.xyz * (ndc.x * tan_half * aspect * depth)
			+ cam_up.xyz * (ndc.y * tan_half * depth);
}

vec3 normal_roughness_compatibility(vec4 raw) {
	// Conversion from the Godot CompositorEffect documentation.
	float roughness = raw.w;
	if (roughness > 0.5) {
		roughness = 1.0 - roughness;
	}
	roughness /= (127.0 / 255.0);
	return normalize(raw.xyz * 2.0 - 1.0);
}

vec3 surface_normal(ivec2 center, vec3 center_pos) {
	if (pc.has_normal_texture > 0.5) {
		vec3 view_normal = normal_roughness_compatibility(
				texelFetch(normal_tex, center, 0));
		// View space: x right, y up, z toward the viewer.
		return normalize(cam_right.xyz * view_normal.x
				+ cam_up.xyz * view_normal.y
				- cam_forward.xyz * view_normal.z);
	}
	ivec2 size = ivec2(pc.input_size);
	ivec2 right_px = min(center + ivec2(1, 0), size - 1);
	ivec2 up_px = max(center - ivec2(0, 1), ivec2(0));
	vec3 right_pos = world_position(right_px,
			linear_depth(texelFetch(depth_tex, right_px, 0).r));
	vec3 up_pos = world_position(up_px,
			linear_depth(texelFetch(depth_tex, up_px, 0).r));
	vec3 normal = cross(right_pos - center_pos, up_pos - center_pos);
	float len = length(normal);
	if (len < 1e-9) {
		return -cam_forward.xyz;
	}
	normal /= len;
	if (dot(normal, cam_pos.xyz - center_pos) < 0.0) {
		normal = -normal;
	}
	return normal;
}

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

// Trilinear sample of one level-0 ray, renormalised over active
// probes; background when no active probe surrounds the point.
vec3 sample_level0_ray(vec3 point, int ray_index) {
	ivec3 dims = ivec3(cfg[2].xyz);
	float spacing = cfg[9].x;
	int res = int(cfg[3].x);
	uint dirs = uint(res * res);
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
				if (probes[probe_index].w < 0.5) {
					continue;
				}
				float w = (dx == 0 ? 1.0 - frac.x : frac.x)
						* (dy == 0 ? 1.0 - frac.y : frac.y)
						* (dz == 0 ? 1.0 - frac.z : frac.z);
				sum += rays[probe_index * dirs + uint(ray_index)].rgb * w;
				weight_sum += w;
			}
		}
	}
	return weight_sum > 1e-9 ? sum / weight_sum : cfg[1].xyz;
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 out_size = ivec2(pc.output_size);
	if (pos.x >= out_size.x || pos.y >= out_size.y) {
		return;
	}
	ivec2 center = ivec2((vec2(pos) + 0.5) * pc.input_size / pc.output_size);
	float raw_depth = texelFetch(depth_tex, center, 0).r;
	if (raw_depth <= 1e-4) {
		imageStore(gi_img, pos, vec4(0.0, 0.0, 0.0, 1.0));
		return;
	}
	float depth = linear_depth(raw_depth);
	vec3 world_pos = world_position(center, depth);
	vec3 normal = surface_normal(center, world_pos);
	vec3 sample_point = world_pos + normal * cfg[5].w;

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
			weighted += sample_level0_ray(sample_point, j * res + i) * w;
			weight_sum += w;
		}
	}
	vec3 irradiance_over_pi = weight_sum > 0.0
			? weighted / weight_sum
			: cfg[1].xyz;
	imageStore(gi_img, pos, vec4(irradiance_over_pi * pc.intensity, 1.0));
}
