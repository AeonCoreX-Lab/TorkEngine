#[compute]
#version 450

// TorkEngine SSGI ray march (own implementation): hemisphere
// rays around the surface normal, marched in world space and
// tested against the depth buffer with a thickness window —
// the screen-space ray-tracing method of McGuire & Mara,
// "Efficient GPU Screen-Space Ray Tracing", JCGT 3(4), 2014,
// applied to diffuse bounce as in Unreal's SSGI description.
// Mirrors the CPU ground truth in
// modules/tork_postfx/src/ssgi_solver.rs: golden-spiral
// cosine-weighted directions rotated per frame, hit colour
// weighted by cosine and distance falloff, temporal accumulation
// with depth-disocclusion rejection (history alpha = linear
// depth; optional velocity reprojection when the project
// supplies a velocity scale).
//
// Screen-space only by construction: off-screen/occluded light
// is missed; the cascade GI path covers world-space bounce and
// the two can run combined (ssgi_denoise adds them).
//
// Layout contract: modules/tork_postfx/src/ssgi_gpu.rs.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D depth_tex;
layout(set = 0, binding = 2) uniform texture2D normal_tex;
layout(set = 0, binding = 3) uniform texture2D history_tex;
layout(set = 0, binding = 4) uniform texture2D velocity_tex;
layout(set = 0, binding = 5, std140) uniform Camera {
	vec4 cam_pos;     // xyz, near
	vec4 cam_forward; // xyz, far
	vec4 cam_right;   // xyz, tan(half fov)
	vec4 cam_up;      // xyz, aspect
};
layout(set = 0, binding = 6, rgba16f) uniform restrict writeonly image2D out_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 input_size;
	vec2 trace_size;
	float radius;
	float thickness;
	float intensity;
	float temporal_weight;
	float rays_per_pixel;
	float steps_per_ray;
	float frame_index;
	float has_normal_texture;
	float camera_near;
	float camera_far;
	float velocity_scale;
	float reset_history;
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

// Project a world point to (pixel, forward depth); false when
// behind the camera or off-screen.
bool project(vec3 point, out ivec2 pixel, out float forward_depth) {
	vec3 rel = point - cam_pos.xyz;
	forward_depth = dot(rel, cam_forward.xyz);
	if (forward_depth <= pc.camera_near) {
		return false;
	}
	float ndc_x = dot(rel, cam_right.xyz)
			/ (forward_depth * cam_right.w * cam_up.w);
	float ndc_y = dot(rel, cam_up.xyz) / (forward_depth * cam_right.w);
	vec2 uv = vec2(ndc_x * 0.5 + 0.5, 0.5 - ndc_y * 0.5);
	if (any(lessThan(uv, vec2(0.0))) || any(greaterThanEqual(uv, vec2(1.0)))) {
		return false;
	}
	pixel = ivec2(uv * pc.input_size);
	return true;
}

vec3 surface_normal(ivec2 center, vec3 center_pos) {
	if (pc.has_normal_texture > 0.5) {
		// Godot docs conversion; normal buffer is view-space.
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

void tangent_basis(vec3 n, out vec3 t, out vec3 b) {
	vec3 a = abs(n.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
	t = normalize(cross(a, n));
	b = cross(n, t);
}

// Deterministic golden-spiral hemisphere direction, rotated per
// frame so temporal accumulation fills new directions (same set
// as the CPU solver).
vec3 hemisphere_dir(int i, int count, vec3 n) {
	float golden = 2.3999632;
	float u = (float(i) + 0.5) / float(count);
	float phi = golden * float(i) + golden * pc.frame_index;
	float cos_t = 1.0 - u;
	float sin_t = sqrt(max(1.0 - cos_t * cos_t, 0.0));
	vec3 local = vec3(sin_t * cos(phi), sin_t * sin(phi), cos_t);
	vec3 t;
	vec3 b;
	tangent_basis(n, t, b);
	return normalize(t * local.x + b * local.y + n * local.z);
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 trace_size = ivec2(pc.trace_size);
	if (pos.x >= trace_size.x || pos.y >= trace_size.y) {
		return;
	}
	ivec2 center = ivec2((vec2(pos) + 0.5) * pc.input_size / pc.trace_size);
	float raw_depth = texelFetch(depth_tex, center, 0).r;
	if (raw_depth <= 1e-4) {
		imageStore(out_img, pos, vec4(0.0, 0.0, 0.0, pc.camera_far));
		return;
	}
	float depth = linear_depth(raw_depth);
	vec3 origin = world_position(center, depth);
	vec3 normal = surface_normal(center, origin);
	// Bias off the surface so rays do not immediately self-hit.
	vec3 ray_origin = origin + normal * max(depth * 0.001, 0.005);

	int rays = int(pc.rays_per_pixel);
	int steps = int(pc.steps_per_ray);
	float step_world = pc.radius / float(steps);
	vec3 acc = vec3(0.0);
	float weight_sum = 0.0;
	for (int r = 0; r < rays; r++) {
		vec3 dir = hemisphere_dir(r, rays, normal);
		float cos_term = max(dot(dir, normal), 0.0);
		if (cos_term <= 0.0) {
			continue;
		}
		weight_sum += cos_term;
		// Skip the first step so a surface does not hit itself
		// (CPU solver parity).
		for (int s = 2; s <= steps; s++) {
			float dist = step_world * float(s);
			vec3 sample_point = ray_origin + dir * dist;
			ivec2 pixel;
			float ray_depth;
			if (!project(sample_point, pixel, ray_depth)) {
				break;
			}
			float sample_raw = texelFetch(depth_tex, pixel, 0).r;
			if (sample_raw <= 1e-4) {
				continue; // sky: no surface to bounce from
			}
			float surface_depth = linear_depth(sample_raw);
			float behind = ray_depth - surface_depth;
			if (behind > 0.0 && behind < pc.thickness) {
				float falloff = max(1.0 - dist / pc.radius, 0.0);
				acc += texelFetch(color_tex, pixel, 0).rgb
						* (cos_term * falloff);
				break;
			}
		}
	}
	vec3 gathered = weight_sum > 0.0
			? acc / weight_sum * pc.intensity
			: vec3(0.0);

	// Temporal accumulation with disocclusion rejection: history
	// alpha stores linear depth; a large relative depth change
	// (or reset) discards history. Optional velocity reprojection
	// when the project supplies the buffer's pixel scale.
	vec3 result = gathered;
	float temporal = pc.temporal_weight;
	if (temporal > 0.0 && pc.reset_history < 0.5) {
		ivec2 history_pos = pos;
		if (pc.velocity_scale > 0.0) {
			vec2 velocity_px = texelFetch(velocity_tex, center, 0).rg
					* pc.velocity_scale;
			vec2 scale = pc.trace_size / pc.input_size;
			history_pos = ivec2(vec2(pos) - velocity_px * scale);
		}
		if (all(greaterThanEqual(history_pos, ivec2(0)))
				&& all(lessThan(history_pos, trace_size))) {
			vec4 history = texelFetch(history_tex, history_pos, 0);
			float depth_delta = abs(history.a - depth) / max(depth, 1e-4);
			float keep = temporal * exp(-depth_delta * 8.0);
			result = mix(gathered, history.rgb, clamp(keep, 0.0, 0.98));
		}
	}
	imageStore(out_img, pos, vec4(result, depth));
}
