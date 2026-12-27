#[compute]
#version 450

// TorkEngine postfx chain (own implementation): GI composite +
// contrast-adaptive sharpening (CAS-style, after AMD FidelityFX
// CAS idea) + depth-discontinuity contact darkening (screen-space
// contact shadow approximation from tork_postfx's CPU reference).
// Reads colour/GI/depth, writes a work texture; upscale_blit
// copies it back so neighbour reads never race writes.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D gi_tex;
layout(set = 0, binding = 2) uniform texture2D depth_tex;
layout(set = 0, binding = 3, rgba16f) uniform restrict writeonly image2D work_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 size;
	float gi_strength;
	float sharpness;       // 0..1 CAS amount
	float contact_strength;
	float _pad0;
	float _pad1;
	float _pad2;
} pc;

vec3 fetch_color(ivec2 pos) {
	return texelFetch(color_tex, clamp(pos, ivec2(0), ivec2(pc.size) - 1), 0).rgb;
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	if (pos.x >= int(pc.size.x) || pos.y >= int(pc.size.y)) {
		return;
	}
	vec4 center = texelFetch(color_tex, pos, 0);
	vec3 c = center.rgb;
	vec3 l = fetch_color(pos + ivec2(-1, 0));
	vec3 r = fetch_color(pos + ivec2(1, 0));
	vec3 u = fetch_color(pos + ivec2(0, -1));
	vec3 d = fetch_color(pos + ivec2(0, 1));

	// CAS-style: sharpen by the local contrast-scaled Laplacian.
	vec3 mn = min(c, min(min(l, r), min(u, d)));
	vec3 mx = max(c, max(max(l, r), max(u, d)));
	vec3 amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, vec3(1e-4)), 0.0, 1.0));
	vec3 sharpened = c + (c * 4.0 - l - r - u - d) * amp * pc.sharpness * 0.25;

	// GI composite (half-res irradiance, bilinear by texelFetch
	// of the nearest probe; the texture is smooth by construction).
	ivec2 gi_size = textureSize(gi_tex, 0);
	ivec2 gi_pos = clamp(pos * gi_size / ivec2(pc.size), ivec2(0), gi_size - 1);
	vec3 gi = texelFetch(gi_tex, gi_pos, 0).rgb;

	// Contact darkening where depth jumps toward the camera.
	float depth_c = 1.0 - texelFetch(depth_tex, pos, 0).r;
	float depth_min = depth_c;
	depth_min = min(depth_min, 1.0 - texelFetch(depth_tex, clamp(pos + ivec2(-2, 0), ivec2(0), ivec2(pc.size) - 1), 0).r);
	depth_min = min(depth_min, 1.0 - texelFetch(depth_tex, clamp(pos + ivec2(2, 0), ivec2(0), ivec2(pc.size) - 1), 0).r);
	depth_min = min(depth_min, 1.0 - texelFetch(depth_tex, clamp(pos + ivec2(0, -2), ivec2(0), ivec2(pc.size) - 1), 0).r);
	depth_min = min(depth_min, 1.0 - texelFetch(depth_tex, clamp(pos + ivec2(0, 2), ivec2(0), ivec2(pc.size) - 1), 0).r);
	float contact = clamp((depth_c - depth_min) * 8.0, 0.0, 1.0) * pc.contact_strength;

	vec3 result = (sharpened + gi * pc.gi_strength) * (1.0 - contact);
	imageStore(work_img, pos, vec4(result, center.a));
}
