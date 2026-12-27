#[compute]
#version 450

// TorkEngine FSR compositor pass, stage 2: copy the sharpened
// buffer back into Godot's colour buffer, in place, so the rest
// of the pipeline (built-in post-processing, then the scaling
// stage that upscales to the viewport) sees the result.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D sharpened_tex;
layout(set = 0, binding = 1, rgb10_a2) uniform restrict writeonly image2D color_img;

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	ivec2 size = imageSize(color_img);
	if (pos.x >= size.x || pos.y >= size.y) {
		return;
	}
	imageStore(color_img, pos, texelFetch(sharpened_tex, pos, 0));
}
