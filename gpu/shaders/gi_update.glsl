#[compute]
#version 450

// TorkEngine screen-space GI update (own implementation).
//
// Idea from Sannikov, "Radiance Cascades" (2023): near radiance
// needs spatial resolution, far radiance angular resolution. This
// pass is the screen-space, half-resolution member of that family:
// each probe gathers scene colour along 8 directions at 3 interval
// radii (near/mid/far rings), weighting samples by depth
// similarity so light does not bleed across silhouettes, and
// writes an irradiance texture the postfx pass composites. It is
// NOT the full cascade hierarchy of tork_gi's CPU reference; it is
// the real-time screen-space stage wired into the frame graph,
// with the brick/cascade solver feeding probes off-screen.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D depth_tex;
layout(set = 0, binding = 2, rgba16f) uniform restrict writeonly image2D irradiance_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 input_size;   // full-res colour/depth size
	vec2 output_size;  // half-res irradiance size
	float intensity;
	float radius_px;   // far ring radius in full-res pixels
	float depth_sigma; // depth-similarity falloff
	float _pad;
} pc;

float linear_depth(float raw) {
	// Godot reverse-Z: 1 near, 0 far. Monotonic remap is enough
	// for similarity weighting.
	return 1.0 - raw;
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 out_size = ivec2(pc.output_size);
	if (pos.x >= out_size.x || pos.y >= out_size.y) {
		return;
	}
	ivec2 center = ivec2((vec2(pos) + 0.5) * pc.input_size / pc.output_size);
	float center_depth = linear_depth(texelFetch(depth_tex, center, 0).r);

	vec3 sum = vec3(0.0);
	float weight_sum = 0.0;
	// 8 directions x 3 interval rings (near/mid/far), the cascade
	// interval idea at screen-space scale.
	for (int ring = 0; ring < 3; ring++) {
		float radius = pc.radius_px * float(1 << ring) * 0.25;
		float ring_weight = 1.0 / float(ring + 1);
		for (int dir = 0; dir < 8; dir++) {
			float angle = float(dir) * 0.78539816339 + float(ring) * 0.39269908169;
			ivec2 offset = ivec2(round(vec2(cos(angle), sin(angle)) * radius));
			ivec2 sample_pos = clamp(center + offset, ivec2(0), ivec2(pc.input_size) - 1);
			float sample_depth = linear_depth(texelFetch(depth_tex, sample_pos, 0).r);
			float depth_weight = exp(-abs(sample_depth - center_depth) / max(pc.depth_sigma, 1e-4));
			vec3 sample_color = texelFetch(color_tex, sample_pos, 0).rgb;
			float w = ring_weight * depth_weight;
			sum += sample_color * w;
			weight_sum += w;
		}
	}
	vec3 irradiance = weight_sum > 0.0 ? sum / weight_sum : vec3(0.0);
	imageStore(irradiance_img, pos, vec4(irradiance * pc.intensity, 1.0));
}
