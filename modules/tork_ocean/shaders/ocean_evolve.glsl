#[compute]
#version 450

// TorkEngine FFT ocean, stage 1: time-evolve the Phillips spectrum.
//
// Own implementation of Tessendorf, "Simulating Ocean Water"
// (SIGGRAPH course notes, 2001). Reads the initial spectrum h0(k)
// (generated once on the CPU by tork_ocean, uploaded as RGBA32F with
// the complex value in RG) and writes the three spectra the IFFT
// stages consume: height h(k,t) and choppy displacement
// -i * lambda * (k/|k|) * h(k,t) per axis.
//
// Parameter contract: modules/tork_ocean/src/contract.rs
// (OceanParams::push_constants). The CPU mirror of this stage is
// contract::evolve_spectrum; keep the two in lockstep.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D h0_tex;
layout(set = 0, binding = 1, rgba32f) uniform restrict writeonly image2D height_spectrum_img;
layout(set = 0, binding = 2, rgba32f) uniform restrict writeonly image2D disp_x_spectrum_img;
layout(set = 0, binding = 3, rgba32f) uniform restrict writeonly image2D disp_z_spectrum_img;

// OceanParams::push_constants layout (contract.rs):
//   size, patch, time, choppiness, amplitude, wind_speed,
//   wind_dir_x, wind_dir_y. Only the first four are read here; h0
//   already encodes amplitude/wind.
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

const float GRAVITY = 9.81;
const float PI = 3.141592653589793;

vec2 cmul(vec2 a, vec2 b) {
	return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	int n = int(pc.size);
	if (pos.x >= n || pos.y >= n) {
		return;
	}

	// Wave vector, rad/m. Indices above N/2 wrap to negative
	// frequencies (contract::OceanParams::wave_vector).
	vec2 idx = vec2(pos);
	vec2 wrapped = vec2(
		pos.x < n / 2 ? idx.x : idx.x - float(n),
		pos.y < n / 2 ? idx.y : idx.y - float(n));
	vec2 kvec = wrapped * (2.0 * PI / pc.patch_size);
	float k = length(kvec);

	// Deep-water dispersion omega(k) = sqrt(g * |k|).
	float omega = sqrt(GRAVITY * k);
	float phase = omega * pc.time;
	vec2 rot = vec2(cos(phase), sin(phase)); // e^{i*omega*t}

	vec2 h0_k = texelFetch(h0_tex, pos, 0).rg;
	ivec2 mirror = ivec2((n - pos.x) % n, (n - pos.y) % n);
	vec2 h0_mk_conj = texelFetch(h0_tex, mirror, 0).rg * vec2(1.0, -1.0);

	// h(k,t) = h0(k) e^{iwt} + conj(h0(-k)) e^{-iwt}; the conjugate
	// pairing is what makes the spatial field real.
	vec2 h = cmul(h0_k, rot) + cmul(h0_mk_conj, vec2(rot.x, -rot.y));
	imageStore(height_spectrum_img, pos, vec4(h, 0.0, 0.0));

	// Choppy displacement spectra: -i * lambda * (k/|k|) * h.
	// Multiplying by -i maps (re, im) -> (im, -re).
	vec2 disp_x = vec2(0.0);
	vec2 disp_z = vec2(0.0);
	if (k > 1e-8) {
		float fx = pc.choppiness * kvec.x / k;
		float fz = pc.choppiness * kvec.y / k;
		disp_x = vec2(h.y * fx, -h.x * fx);
		disp_z = vec2(h.y * fz, -h.x * fz);
	}
	imageStore(disp_x_spectrum_img, pos, vec4(disp_x, 0.0, 0.0));
	imageStore(disp_z_spectrum_img, pos, vec4(disp_z, 0.0, 0.0));
}
