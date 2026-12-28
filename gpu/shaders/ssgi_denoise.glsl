#[compute]
#version 450

// TorkEngine SSGI bilateral denoise (own implementation):
// edge-aware blur weighted by depth and normal similarity so
// bounce light does not bleed across silhouettes — the
// edge-avoiding filter family of Dammertz et al., "Edge-Avoiding
// A-Trous Wavelet Transform for Fast Global Illumination
// Filtering", HPG 2010, in the single-pass bilateral form the CPU
// reference (modules/tork_postfx/src/ssgi_solver.rs
// bilateral_denoise) implements. Optionally adds the cascade GI
// texture so world-space and screen-space bounce combine into
// the one GI texture postfx composites.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D raw_tex;
layout(set = 0, binding = 1) uniform texture2D depth_tex;
layout(set = 0, binding = 2) uniform texture2D normal_tex;
layout(set = 0, binding = 3) uniform texture2D add_tex;
layout(set = 0, binding = 4, std140) uniform Camera {
	vec4 cam_pos;
	vec4 cam_forward;
	vec4 cam_right;
	vec4 cam_up;
};
layout(set = 0, binding = 5, rgba16f) uniform restrict writeonly image2D out_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 trace_size;
	vec2 input_size;
	float radius_px;
	float add_strength;
	float has_normal_texture;
	float camera_near;
	float camera_far;
	float _pad0;
	float _pad1;
	float _pad2;
} pc;

float linear_depth(float raw) {
	float z = 1.0 - raw;
	return (pc.camera_near * pc.camera_far)
			/ max(pc.camera_far - z * (pc.camera_far - pc.camera_near), 1e-6);
}

vec3 world_position(ivec2 pixel, float depth) {
	vec2 uv = (vec2(pixel) + 0.5) / pc.input_size;
	vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
	return cam_pos.xyz + cam_forward.xyz * depth
			+ cam_right.xyz * (ndc.x * cam_right.w * cam_up.w * depth)
			+ cam_up.xyz * (ndc.y * cam_right.w * depth);
}

vec3 surface_normal(ivec2 center, vec3 center_pos) {
	if (pc.has_normal_texture > 0.5) {
		vec4 raw = texelFetch(normal_tex, center, 0);
		vec3 view_normal = normalize(raw.xyz * 2.0 - 1.0);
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

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 trace_size = ivec2(pc.trace_size);
	if (pos.x >= trace_size.x || pos.y >= trace_size.y) {
		return;
	}
	vec3 added = pc.add_strength > 0.0
			? texelFetch(add_tex, pos, 0).rgb * pc.add_strength
			: vec3(0.0);
	int radius = int(pc.radius_px);
	if (radius <= 0) {
		imageStore(out_img, pos,
				vec4(texelFetch(raw_tex, pos, 0).rgb + added, 1.0));
		return;
	}
	ivec2 center = ivec2((vec2(pos) + 0.5) * pc.input_size / pc.trace_size);
	float center_raw = texelFetch(depth_tex, center, 0).r;
	if (center_raw <= 1e-4) {
		imageStore(out_img, pos, vec4(added, 1.0));
		return;
	}
	float center_depth = linear_depth(center_raw);
	vec3 center_pos = world_position(center, center_depth);
	vec3 center_normal = surface_normal(center, center_pos);

	vec3 acc = vec3(0.0);
	float weight_sum = 0.0;
	for (int dy = -radius; dy <= radius; dy++) {
		for (int dx = -radius; dx <= radius; dx++) {
			ivec2 sample_pos = clamp(pos + ivec2(dx, dy),
					ivec2(0), trace_size - 1);
			ivec2 sample_center = ivec2((vec2(sample_pos) + 0.5)
					* pc.input_size / pc.trace_size);
			float sample_raw = texelFetch(depth_tex, sample_center, 0).r;
			if (sample_raw <= 1e-4) {
				continue;
			}
			float sample_depth = linear_depth(sample_raw);
			vec3 sample_world = world_position(sample_center, sample_depth);
			vec3 sample_normal = surface_normal(sample_center, sample_world);
			float spatial = exp(-float(dx * dx + dy * dy)
					/ max(float(radius * radius), 1.0));
			float depth_weight = exp(-abs(sample_depth - center_depth)
					/ max(center_depth * 0.05, 1e-4));
			float normal_weight = pow(max(dot(center_normal, sample_normal), 0.0), 8.0);
			float w = spatial * depth_weight * normal_weight;
			acc += texelFetch(raw_tex, sample_pos, 0).rgb * w;
			weight_sum += w;
		}
	}
	vec3 denoised = weight_sum > 0.0
			? acc / weight_sum
			: texelFetch(raw_tex, pos, 0).rgb;
	imageStore(out_img, pos, vec4(denoised + added, 1.0));
}
