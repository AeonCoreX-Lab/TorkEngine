#[compute]
#version 450

// TorkEngine moment-based order-independent transparency
// (MLAB-style; own implementation of the published method,
// Muenstermann et al., PACMCGIT 1(1), 2018 — see
// modules/tork_postfx/src/mlab.rs for the CPU reference this
// shader mirrors and mlab_gpu.rs for the dispatch contract).
//
// Four modes, dispatched by gpu/tork_gpu_harness.gd with a
// barrier between each, post-opaque after the atmosphere
// composite, before postfx/FSR. Optional tier, off by
// default; sorted alpha stays the baseline.
//
//   mode 0 clear:      zero moments (6 f32/px) + accum (3)
//   mode 1 accumulate: per registered fragment, atomicAdd
//                      absorbance power moments (1,z..z^5)
//   mode 2 resolve:    per fragment, reconstruct the
//                      transmittance in front of it from the
//                      moments (3-point Gaussian quadrature,
//                      degrading to 2/1 point like the CPU),
//                      atomicAdd colour*alpha*t to accum
//   mode 3 composite:  background*exp(-b0) + accum -> work
//
// Fragments are registered screen-space records (x, y, view
// depth m, alpha, rgb, pad; 8 f32). Moments/accum accumulate
// as fixed-point int32 atomics (scale 2^20, core Vulkan —
// float atomics need an extension not every mobile GPU
// exposes): integer sums are exact and order-independent.
// Scale matters: at 2^16 the moment quantisation amplified
// through the Hankel solve into ~3e-4 node error and every
// layer self-occluded in lavapipe readback; 2^20 quantises
// at 9.5e-7 (node error ~1e-5) while still allowing total
// absorbance / accum channels up to ~2048 before int32
// overflow. Exact vs sorted alpha at <= 3
// distinct depths per pixel; bounded approximation beyond.
//
// Bindings: 0 fragments SSBO, 1 moments SSBO, 2 accum SSBO,
// 3 scene colour, 4 work image (rgba16f).

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Fragments {
	float fragments[];
};
layout(set = 0, binding = 1, std430) buffer Moments {
	int moments[];
};
layout(set = 0, binding = 2, std430) buffer Accum {
	int accum[];
};
layout(set = 0, binding = 3) uniform texture2D color_tex;
layout(set = 0, binding = 4, rgba16f) uniform restrict writeonly image2D work_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 size;           // frame size in pixels
	float mode;          // 0 clear, 1 accumulate, 2 resolve, 3 composite
	float fragment_count;
	float near_m;
	float far_m;
	float overestimation;
	float _pad0;
} pc;

const float MAX_ALPHA = 0.999;
const float FIXED_SCALE = 1048576.0; // 2^20 fixed-point atomics
// A fragment must not occlude itself: reconstructed nodes
// land on fragment depths only to f32 root accuracy, so the
// strictly-in-front test needs a warped-depth epsilon well
// above that error (the f64 CPU reference uses 1e-7; at
// 1e-6 here every layer self-occluded in lavapipe readback).
// 5e-4 warped units merges layers closer than ~0.2% in
// depth, which sorted alpha cannot distinguish visually.
const float SELF_EPSILON = 5e-4;

// Log-warp view depth to z in [-1, 1] (mlab::warp_depth).
float warp_depth(float depth) {
	float d = clamp(depth, pc.near_m, pc.far_m);
	float t = log(d / pc.near_m) / log(pc.far_m / pc.near_m);
	return 2.0 * t - 1.0;
}

bool fragment_valid(vec4 rec, vec3 colour) {
	return !isnan(rec.x) && !isnan(rec.y)
		&& !isnan(rec.z) && !isinf(rec.z) && rec.z > 0.0
		&& !isnan(rec.w) && rec.w > 0.0
		&& !isnan(colour.x) && !isnan(colour.y) && !isnan(colour.z)
		&& rec.x >= 0.0 && rec.y >= 0.0
		&& rec.x < pc.size.x && rec.y < pc.size.y;
}

int pixel_index(vec2 xy) {
	return int(xy.y) * int(pc.size.x) + int(xy.x);
}

// --- quadrature reconstruction (f32 mirror of mlab.rs) ---

float det3(vec3 a, vec3 b, vec3 c) {
	return a.x * (b.y * c.z - b.z * c.y)
		- a.y * (b.x * c.z - b.z * c.x)
		+ a.z * (b.x * c.y - b.y * c.x);
}

// Solve rows r0,r1,r2 (each xyz = coefficients, w = rhs) by
// Cramer's rule. False when (near-)singular.
bool solve3(vec4 r0, vec4 r1, vec4 r2, out vec3 x) {
	vec3 c0 = vec3(r0.x, r1.x, r2.x);
	vec3 c1 = vec3(r0.y, r1.y, r2.y);
	vec3 c2 = vec3(r0.z, r1.z, r2.z);
	vec3 rhs = vec3(r0.w, r1.w, r2.w);
	float det = det3(c0, c1, c2);
	if (abs(det) < 1e-11) return false;
	x = vec3(det3(rhs, c1, c2), det3(c0, rhs, c2),
		det3(c0, c1, rhs)) / det;
	return true;
}

bool solve2(vec3 r0, vec3 r1, out vec2 x) {
	float det = r0.x * r1.y - r0.y * r1.x;
	if (abs(det) < 1e-11) return false;
	x = vec2(r0.z * r1.y - r0.y * r1.z,
		r0.x * r1.z - r0.z * r1.x) / det;
	return true;
}

// Weights for nodes: sum_j w_j node_j^k = m_k, validated and
// renormalised like the CPU quadrature().
bool weights3(vec3 nodes, vec3 m, out vec3 w) {
	if (!solve3(vec4(1.0, 1.0, 1.0, m.x),
			vec4(nodes.x, nodes.y, nodes.z, m.y),
			vec4(nodes.x * nodes.x, nodes.y * nodes.y,
				nodes.z * nodes.z, m.z), w)) {
		return false;
	}
	if (any(lessThan(w, vec3(-1e-3))) || any(isnan(w))) return false;
	w = max(w, vec3(0.0));
	float sum = w.x + w.y + w.z;
	if (sum < 1e-9) return false;
	w /= sum;
	return true;
}

bool weights2(vec2 nodes, vec2 m, out vec2 w) {
	if (!solve2(vec3(1.0, 1.0, m.x),
			vec3(nodes.x, nodes.y, m.y), w)) {
		return false;
	}
	if (any(lessThan(w, vec2(-1e-3))) || any(isnan(w))) return false;
	w = max(w, vec2(0.0));
	float sum = w.x + w.y;
	if (sum < 1e-9) return false;
	w /= sum;
	return true;
}

// Reconstructed absorbance fraction strictly in front of
// warped depth z, from normalised moments m[0..5] (m0 = 1).
float absorbance_fraction_before(float m[6], float z) {
	// 3-point quadrature: Hankel system for the node
	// polynomial z^3 + c2 z^2 + c1 z + c0.
	vec3 c;
	if (solve3(vec4(m[0], m[1], m[2], -m[3]),
			vec4(m[1], m[2], m[3], -m[4]),
			vec4(m[2], m[3], m[4], -m[5]), c)) {
		// Trigonometric cubic roots (three real roots is
		// the only case a moment distribution produces;
		// anything else degrades to 2-point below).
		float p = c.y - c.z * c.z / 3.0;
		float q = 2.0 * c.z * c.z * c.z / 27.0
			- c.z * c.y / 3.0 + c.x;
		if (p < -1e-12) {
			float phi = acos(clamp(
				3.0 * q / (2.0 * p) * sqrt(-3.0 / p),
				-1.0, 1.0)) / 3.0;
			float r = 2.0 * sqrt(-p / 3.0);
			vec3 nodes = vec3(
				r * cos(phi),
				r * cos(phi - 2.0943951),
				r * cos(phi - 4.1887902)) - c.z / 3.0;
			if (all(greaterThanEqual(nodes, vec3(-1.01)))
					&& all(lessThanEqual(nodes, vec3(1.01)))
					&& !any(isnan(nodes))) {
				nodes = clamp(nodes, vec3(-1.0), vec3(1.0));
				vec3 w;
				if (weights3(nodes, vec3(m[0], m[1], m[2]), w)) {
					float frac = 0.0;
					if (nodes.x < z - SELF_EPSILON) frac += w.x;
					if (nodes.y < z - SELF_EPSILON) frac += w.y;
					if (nodes.z < z - SELF_EPSILON) frac += w.z;
					return clamp(frac, 0.0, 1.0);
				}
			}
		}
	}
	// 2-point quadrature.
	vec2 c2;
	if (solve2(vec3(m[0], m[1], -m[2]),
			vec3(m[1], m[2], -m[3]), c2)) {
		float disc = c2.y * c2.y - 4.0 * c2.x;
		if (disc >= 0.0) {
			float s = sqrt(disc);
			vec2 nodes = vec2((-c2.y - s) * 0.5,
				(-c2.y + s) * 0.5);
			if (all(greaterThanEqual(nodes, vec2(-1.01)))
					&& all(lessThanEqual(nodes, vec2(1.01)))) {
				nodes = clamp(nodes, vec2(-1.0), vec2(1.0));
				vec2 w;
				if (weights2(nodes, vec2(m[0], m[1]), w)) {
					float frac = 0.0;
					if (nodes.x < z - SELF_EPSILON) frac += w.x;
					if (nodes.y < z - SELF_EPSILON) frac += w.y;
					return clamp(frac, 0.0, 1.0);
				}
			}
		}
	}
	// 1-point: all absorbance at the mean depth.
	return clamp(m[1], -1.0, 1.0) < z - SELF_EPSILON ? 1.0 : 0.0;
}

void main() {
	int mode = int(pc.mode + 0.5);
	int pixels = int(pc.size.x) * int(pc.size.y);

	if (mode == 0) {
		// Clear: one invocation per pixel (64-wide groups
		// over the flattened frame; harness sizes groups
		// from the pixel count for this mode).
		int idx = int(gl_GlobalInvocationID.x);
		if (idx >= pixels) return;
		for (int k = 0; k < 6; k++) moments[idx * 6 + k] = 0;
		for (int k = 0; k < 3; k++) accum[idx * 3 + k] = 0;
		return;
	}

	if (mode == 3) {
		int idx = int(gl_GlobalInvocationID.x);
		if (idx >= pixels) return;
		ivec2 pos = ivec2(idx % int(pc.size.x),
			idx / int(pc.size.x));
		vec4 bg = texelFetch(color_tex, pos, 0);
		float b0 = max(float(moments[idx * 6]) / FIXED_SCALE, 0.0);
		vec3 colour = bg.rgb * exp(-b0) + vec3(
			float(accum[idx * 3]),
			float(accum[idx * 3 + 1]),
			float(accum[idx * 3 + 2])) / FIXED_SCALE;
		imageStore(work_img, pos, vec4(colour, bg.a));
		return;
	}

	// Per-fragment modes.
	int frag = int(gl_GlobalInvocationID.x);
	if (frag >= int(pc.fragment_count)) return;
	int base = frag * 8;
	vec4 rec = vec4(fragments[base], fragments[base + 1],
		fragments[base + 2], fragments[base + 3]);
	vec3 colour = vec3(fragments[base + 4],
		fragments[base + 5], fragments[base + 6]);
	if (!fragment_valid(rec, colour)) return;
	int idx = pixel_index(rec.xy);
	float alpha = clamp(rec.w, 0.0, MAX_ALPHA);

	if (mode == 1) {
		float absorbance = -log(1.0 - alpha);
		float z = warp_depth(rec.z);
		float zp = 1.0;
		for (int k = 0; k < 6; k++) {
			atomicAdd(moments[idx * 6 + k],
				int(round(absorbance * zp * FIXED_SCALE)));
			zp *= z;
		}
		return;
	}

	// Mode 2 resolve.
	float b0 = max(float(moments[idx * 6]) / FIXED_SCALE, 0.0);
	float t = 1.0;
	if (b0 > 1e-9) {
		float m[6];
		for (int k = 0; k < 6; k++) {
			m[k] = float(moments[idx * 6 + k])
				/ FIXED_SCALE / b0;
		}
		float z = warp_depth(rec.z)
			+ pc.overestimation * 0.05;
		float frac = absorbance_fraction_before(m, z);
		t = exp(-b0 * frac);
	}
	vec3 contribution = colour * alpha * t;
	atomicAdd(accum[idx * 3],
		int(round(contribution.x * FIXED_SCALE)));
	atomicAdd(accum[idx * 3 + 1],
		int(round(contribution.y * FIXED_SCALE)));
	atomicAdd(accum[idx * 3 + 2],
		int(round(contribution.z * FIXED_SCALE)));
}
