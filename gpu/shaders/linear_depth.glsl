#[compute]
#version 450

// TorkEngine linear-depth conversion for atmosphere frame
// compositing (mirrors tork_postfx::atmosphere_gpu).
//
// Godot's resolved depth is reverse-Z raw (1 = near,
// 0 = far / cleared sky). The atmosphere apply mode wants
// ray distance in km with 0 as the sky sentinel, so this
// pass converts per pixel:
//
//   depth_m = near*far / (near + raw*(far-near))
//   ray_km  = depth_m * sqrt(1 + (ndc.x*aspect*tan)^2
//                              + (ndc.y*tan)^2) / 1000
//
// The denominator form is algebraically the SSGI/GI shaders'
// z = 1-raw form without its catastrophic cancellation at
// far depths (raw ~1e-5 against the f32 grid near 1.0).
// Raw at/below sky_epsilon (cleared sky, far-plane geometry)
// and non-finite raw write the 0 sentinel. ndc.y is up-positive
// here and in the apply mode; only its square is used.
//
// Bindings: 0 raw depth, 1 linear depth km (r32f image).

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D depth_tex;
layout(set = 0, binding = 1, r32f) uniform restrict writeonly image2D linear_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 size;        // frame size in texels
	float near_m;
	float far_m;
	float tan_half_fov;
	float aspect;
	float sky_epsilon;
	float _pad0;
} pc;

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	if (pos.x >= int(pc.size.x) || pos.y >= int(pc.size.y)) return;
	float raw = texelFetch(depth_tex, pos, 0).r;
	float ray_km = 0.0;
	if (!isnan(raw) && !isinf(raw) && raw > pc.sky_epsilon) {
		float depth_m = pc.near_m * pc.far_m
			/ max(pc.near_m + clamp(raw, 0.0, 1.0)
				* (pc.far_m - pc.near_m), 1e-6);
		depth_m = clamp(depth_m, pc.near_m, pc.far_m);
		vec2 uv = (vec2(pos) + 0.5) / pc.size;
		vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
		float x = ndc.x * pc.aspect * pc.tan_half_fov;
		float y = ndc.y * pc.tan_half_fov;
		ray_km = depth_m * sqrt(1.0 + x * x + y * y) / 1000.0;
	}
	imageStore(linear_img, pos, vec4(ray_km, 0.0, 0.0, 0.0));
}
