#[compute]
#version 450

// TorkEngine FFT ocean, stage 2: one axis of the inverse 2D FFT.
//
// Iterative radix-2 Cooley-Tukey inverse FFT over a single row
// (axis = 0) or column (axis = 1) per workgroup, held in shared
// memory. Run for each of the three spectra (height, disp X,
// disp Z), rows then columns: 6 dispatches. Each pass applies the
// 1/N inverse scale, so the pair yields the 1/N^2 of the 2D
// inverse transform — matching the CPU reference in
// modules/tork_ocean/src/lib.rs (fft(..., inverse = true)).
//
// Grid bound: N <= 256 (contract::GPU_MAX_SIZE), one thread per
// sample in a 256-thread workgroup; threads at or above N still
// reach every barrier (uniform control flow) but load/store
// nothing.

layout(local_size_x = 256, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D spectrum_tex;
layout(set = 0, binding = 1, rgba32f) uniform restrict writeonly image2D spatial_img;

// OceanParams::push_constants layout plus the axis selector in the
// amplitude slot is NOT used; the axis travels in its own block
// below the shared fields to keep the contract layout intact:
//   size, patch, time, choppiness, axis (0 = rows, 1 = columns),
//   wind_speed, wind_dir_x, wind_dir_y (unused here).
layout(push_constant, std430) uniform PushConstants {
	float size;
	float patch_size;
	float time;
	float choppiness;
	float axis;
	float wind_speed;
	float wind_dir_x;
	float wind_dir_y;
} pc;

const float PI = 3.141592653589793;

shared vec2 row_data[256];

int bit_reverse(int i, int bits) {
	int r = 0;
	for (int b = 0; b < bits; b++) {
		r = (r << 1) | ((i >> b) & 1);
	}
	return r;
}

vec2 cmul(vec2 a, vec2 b) {
	return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

void main() {
	int n = int(pc.size);
	int tid = int(gl_LocalInvocationID.x);
	int line = int(gl_WorkGroupID.x); // row or column index
	bool columns = pc.axis > 0.5;

	int bits = 0;
	while ((1 << bits) < n) {
		bits++;
	}

	// Load with bit-reversed index (decimation in time).
	if (tid < n) {
		int src = bit_reverse(tid, bits);
		ivec2 pos = columns ? ivec2(line, src) : ivec2(src, line);
		row_data[tid] = texelFetch(spectrum_tex, pos, 0).rg;
	} else {
		row_data[tid] = vec2(0.0);
	}
	barrier();

	// Butterfly stages. Inverse transform: positive angle, as in
	// the CPU fft(inverse = true).
	for (int len = 2; len <= n; len <<= 1) {
		int half_len = len >> 1;
		if (tid < n) {
			int group = tid / len;
			int j = tid % len;
			if (j < half_len) {
				float angle = 2.0 * PI * float(j) / float(len);
				vec2 w = vec2(cos(angle), sin(angle));
				int a_idx = group * len + j;
				int b_idx = a_idx + half_len;
				vec2 u = row_data[a_idx];
				vec2 v = cmul(row_data[b_idx], w);
				row_data[a_idx] = u + v;
				row_data[b_idx] = u - v;
			}
		}
		barrier();
	}

	if (tid < n) {
		ivec2 pos = columns ? ivec2(line, tid) : ivec2(tid, line);
		vec2 value = row_data[tid] / float(n); // 1/N per axis
		imageStore(spatial_img, pos, vec4(value, 0.0, 0.0));
	}
}
