#[compute]
#version 450

// TorkEngine FFT ocean, stage 3: assemble displacement + normal.
//
// Reads the three spatial fields from the IFFT stages (complex
// values in RG; the real part is the field), applies the
// (-1)^(x+y) recentering sign the CPU reference applies in
// Ocean::evaluate, and writes:
//   displacement_img: (disp_x, height, disp_z, foam)
//   normal_img:       (normal.xyz, jacobian)
// Normals come from central differences of the height field with
// wraparound (the tile repeats), exactly as the CPU reference
// computes them. Foam is clamp(-jacobian, 0, 1) of the horizontal
// displacement: where the surface folds (jacobian < 0), crests
// break. The CPU reference does not compute foam; this is the one
// deliberate GPU-side extra, documented in the crate README.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D height_tex;
layout(set = 0, binding = 1) uniform texture2D disp_x_tex;
layout(set = 0, binding = 2) uniform texture2D disp_z_tex;
layout(set = 0, binding = 3, rgba32f) uniform restrict writeonly image2D displacement_img;
layout(set = 0, binding = 4, rgba32f) uniform restrict writeonly image2D normal_img;

// OceanParams::push_constants layout (contract.rs); reads size and
// patch.
layout(push_constant, std430) uniform PushConstants {
	float size;
	float patch_size;
	float time;
	float choppiness;
	float amplitude;
	float wind_speed;
	float wind_dir_x;
	float wind_dir_y;
} pc;

// Real field value at a wrapped position, with recentering sign.
float field_at(texture2D tex, ivec2 pos, int n) {
	ivec2 wrapped = ivec2((pos.x % n + n) % n, (pos.y % n + n) % n);
	float sign = ((wrapped.x + wrapped.y) % 2 == 0) ? 1.0 : -1.0;
	return texelFetch(tex, wrapped, 0).r * sign;
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	int n = int(pc.size);
	if (pos.x >= n || pos.y >= n) {
		return;
	}
	float cell = pc.patch_size / float(n);

	float height = field_at(height_tex, pos, n);
	float disp_x = field_at(disp_x_tex, pos, n);
	float disp_z = field_at(disp_z_tex, pos, n);

	// Height gradient (central differences, wrapping).
	float hl = field_at(height_tex, pos + ivec2(-1, 0), n);
	float hr = field_at(height_tex, pos + ivec2(1, 0), n);
	float hd = field_at(height_tex, pos + ivec2(0, -1), n);
	float hu = field_at(height_tex, pos + ivec2(0, 1), n);
	vec3 normal = normalize(vec3(
		(hl - hr) / (2.0 * cell), 1.0, (hd - hu) / (2.0 * cell)));

	// Jacobian of the horizontal displacement map
	// (x + Dx, z + Dz): negative where the surface folds.
	float ddx_dx = (field_at(disp_x_tex, pos + ivec2(1, 0), n)
		- field_at(disp_x_tex, pos + ivec2(-1, 0), n)) / (2.0 * cell);
	float ddz_dz = (field_at(disp_z_tex, pos + ivec2(0, 1), n)
		- field_at(disp_z_tex, pos + ivec2(0, -1), n)) / (2.0 * cell);
	float ddx_dz = (field_at(disp_x_tex, pos + ivec2(0, 1), n)
		- field_at(disp_x_tex, pos + ivec2(0, -1), n)) / (2.0 * cell);
	float ddz_dx = (field_at(disp_z_tex, pos + ivec2(1, 0), n)
		- field_at(disp_z_tex, pos + ivec2(-1, 0), n)) / (2.0 * cell);
	float jacobian = (1.0 + ddx_dx) * (1.0 + ddz_dz) - ddx_dz * ddz_dx;
	float foam = clamp(-jacobian, 0.0, 1.0);

	imageStore(displacement_img, pos, vec4(disp_x, height, disp_z, foam));
	imageStore(normal_img, pos, vec4(normal, jacobian));
}
