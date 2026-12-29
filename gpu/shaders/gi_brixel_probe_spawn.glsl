#[compute]
#version 450

// TorkEngine Brixelizer-style GI, pass 3a: screen-probe spawn
// (own implementation of the published GI-1.0 structure; CPU
// seeds are explicit in modules/tork_gi/src/screen_probe.rs).
//
// One probe per screen tile, spawned on the visible surface at
// the tile centre — placement on the surface being lit is the
// leak defence of the two-level design. Sky tiles spawn
// invalid probes that fill as background and never emit.
// Normals come from the Forward+ normal/roughness buffer when
// present, else depth derivatives (Mobile renderer), matching
// gi_cascade_sample.glsl.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Config {
	vec4 cfg[];
};
layout(set = 0, binding = 1, std430) buffer ProbeInfo {
	vec4 probe_info[]; // per probe: (pos, valid), (normal, tile)
};
layout(set = 0, binding = 2, std140) uniform Camera {
	vec4 cam_pos;
	vec4 cam_forward;
	vec4 cam_right;
	vec4 cam_up;
};
layout(set = 0, binding = 3) uniform texture2D depth_tex;
layout(set = 0, binding = 4) uniform texture2D normal_tex;

layout(push_constant, std430) uniform PushConstants {
	vec4 params; // frame index, reset, has_normal_texture, 0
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

vec3 surface_normal(ivec2 center, vec3 center_pos, vec2 screen_size) {
	if (pc.params.z > 0.5) {
		vec4 raw = texelFetch(normal_tex, center, 0);
		vec3 view_normal = normalize(raw.xyz * 2.0 - 1.0);
		return normalize(cam_right.xyz * view_normal.x
				+ cam_up.xyz * view_normal.y
				- cam_forward.xyz * view_normal.z);
	}
	ivec2 size = ivec2(screen_size);
	ivec2 right_px = min(center + ivec2(1, 0), size - 1);
	ivec2 up_px = max(center - ivec2(0, 1), ivec2(0));
	vec3 right_pos = world_position(right_px,
			linear_depth(texelFetch(depth_tex, right_px, 0).r),
			screen_size);
	vec3 up_pos = world_position(up_px,
			linear_depth(texelFetch(depth_tex, up_px, 0).r),
			screen_size);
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
	uint probe = gl_GlobalInvocationID.x;
	ivec2 probe_dims = ivec2(cfg[3].yz);
	if (probe >= uint(probe_dims.x * probe_dims.y)) {
		return;
	}
	ivec2 tile = ivec2(int(probe) % probe_dims.x,
			int(probe) / probe_dims.x);
	vec2 screen_size = cfg[6].xy;
	int tile_size = int(cfg[3].w);
	ivec2 pixel = min(tile * tile_size + tile_size / 2,
			ivec2(screen_size) - 1);
	float raw_depth = texelFetch(depth_tex, pixel, 0).r;
	if (raw_depth <= 1e-4) {
		probe_info[probe * 2u] = vec4(0.0, 0.0, 0.0, 0.0);
		probe_info[probe * 2u + 1u] = vec4(0.0, 1.0, 0.0,
				float(probe));
		return;
	}
	vec3 position = world_position(pixel, linear_depth(raw_depth),
			screen_size);
	vec3 normal = surface_normal(pixel, position, screen_size);
	probe_info[probe * 2u] = vec4(position, 1.0);
	probe_info[probe * 2u + 1u] = vec4(normal, float(probe));
}
