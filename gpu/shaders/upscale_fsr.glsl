#[compute]
#version 450

// TorkEngine FSR compositor pass, stage 1: reactive-mask generation
// + contrast-adaptive sharpening (own RCAS-style implementation,
// not AMD shader code).
//
// Reads the internal-resolution HDR colour, depth and velocity
// buffers Godot's RenderingDevice already produced, writes a
// sharpened copy plus an R8 reactive mask. Stage 2
// (fsr_blit.glsl) copies the sharpened buffer back into the colour
// buffer; two stages because sharpening reads neighbours and must
// not race its own writes.
//
// This is the pass wiring around the future FSR 3.1 dispatch: the
// bindings and push constants already carry what an FSR 3.1
// upscale dispatch consumes (colour, depth, motion vectors,
// reactive mask, sharpness, camera planes). The temporal upscale
// itself is still Godot's built-in FSR2 scaling stage in this
// example; see ../README.md for the honest limits.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D depth_tex;
layout(set = 0, binding = 2) uniform texture2D velocity_tex;
layout(set = 0, binding = 3, rgba16f) uniform restrict writeonly image2D sharpened_img;
layout(set = 0, binding = 4, r8) uniform restrict writeonly image2D reactive_img;

// Subset of tork_upscale::CompositorPassDescriptor::push_constants
// (indices 0,1,2,3,6,7,9,10,12,13,15 of the Rust layout), packed
// contiguously for this shader.
layout(push_constant, std430) uniform PushConstants {
	vec2 input_size;
	vec2 output_size;
	float sharpness;
	float reactive_scale;
	vec2 motion_vector_scale;
	float camera_near;
	float camera_far;
	float flags; // bit 0: reset history, bit 1: inverted (reverse-Z) depth
	float _pad;
} pc;

float linear_depth(float raw_depth) {
	// Reverse-Z: raw 1 at near, 0 at far. Convert to view distance
	// for a scale-stable discontinuity measure.
	float z = (int(pc.flags) & 2) != 0 ? 1.0 - raw_depth : raw_depth;
	float near = pc.camera_near;
	float far = pc.camera_far;
	return (near * far) / max(far - z * (far - near), 1e-6);
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 size = ivec2(pc.input_size);
	if (pos.x >= size.x || pos.y >= size.y) {
		return;
	}
	ivec2 pos_l = ivec2(max(pos.x - 1, 0), pos.y);
	ivec2 pos_r = ivec2(min(pos.x + 1, size.x - 1), pos.y);
	ivec2 pos_u = ivec2(pos.x, max(pos.y - 1, 0));
	ivec2 pos_d = ivec2(pos.x, min(pos.y + 1, size.y - 1));

	vec4 center = texelFetch(color_tex, pos, 0);
	vec4 left = texelFetch(color_tex, pos_l, 0);
	vec4 right = texelFetch(color_tex, pos_r, 0);
	vec4 up = texelFetch(color_tex, pos_u, 0);
	vec4 down = texelFetch(color_tex, pos_d, 0);

	// Reactive mask: fast motion and depth discontinuities are
	// where temporal accumulation ghosts, so mark them reactive.
	vec2 velocity_px = texelFetch(velocity_tex, pos, 0).rg * pc.motion_vector_scale;
	float speed = length(velocity_px);
	float depth_c = linear_depth(texelFetch(depth_tex, pos, 0).r);
	float depth_l = linear_depth(texelFetch(depth_tex, pos_l, 0).r);
	float depth_r = linear_depth(texelFetch(depth_tex, pos_r, 0).r);
	float depth_edge = max(abs(depth_c - depth_l), abs(depth_c - depth_r))
			/ max(depth_c, 1e-4);
	float reactive = clamp(
			max(smoothstep(2.0, 24.0, speed), smoothstep(0.02, 0.25, depth_edge))
					* pc.reactive_scale,
			0.0, 1.0);
	imageStore(reactive_img, pos, vec4(reactive, 0.0, 0.0, 0.0));

	// Contrast-adaptive sharpening: unsharp mask limited to the
	// local neighbour range so it cannot ring past existing
	// contrast, and attenuated where the reactive mask is high
	// (sharpening ghosted pixels makes ghosting more visible).
	vec3 lo = min(min(left.rgb, right.rgb), min(up.rgb, down.rgb));
	vec3 hi = max(max(left.rgb, right.rgb), max(up.rgb, down.rgb));
	vec3 blur = (left.rgb + right.rgb + up.rgb + down.rgb) * 0.25;
	float strength = pc.sharpness * (1.0 - reactive);
	vec3 sharpened = center.rgb + (center.rgb - blur) * strength;
	sharpened = clamp(sharpened, min(lo, center.rgb), max(hi, center.rgb));
	imageStore(sharpened_img, pos, vec4(sharpened, center.a));
}
