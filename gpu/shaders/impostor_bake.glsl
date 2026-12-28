#[compute]
#version 450

// TorkEngine octahedral impostor bake (own implementation):
// triangle soup -> albedo/coverage + normal/depth atlas. One
// invocation per atlas texel; each casts the orthographic ray
// for its tile's octahedral view direction through the soup and
// keeps the nearest hit (Moller-Trumbore, double-sided). This
// is the GPU twin of modules/tork_crowdvat/src/impostor_bake.rs
// (CPU ground truth); differences, documented there: the GPU
// path uses the packed face normal, the CPU path interpolates
// corner normals.
//
// Cost is O(atlas texels x triangles): a bake-time pass for
// crowd characters (thousands of triangles, 8x8x128 atlas =
// ~1M texels), not a per-frame pass. Lighting is not baked:
// albedo + world normal + normalised depth are stored so the
// impostor shades under scene lights at playback.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// 4 vec4 per triangle: p0/albedo.r, p1/albedo.g, p2/albedo.b,
// face normal/0 (ImpostorBakePlan::pack_triangles).
layout(set = 0, binding = 0, std430) readonly buffer Triangles {
	vec4 tri[];
};
layout(set = 0, binding = 1, rgba8) uniform restrict writeonly image2D atlas_albedo;
layout(set = 0, binding = 2, rgba8) uniform restrict writeonly image2D atlas_normal_depth;

layout(push_constant, std430) uniform PushConstants {
	vec4 center_radius; // xyz, bounding radius
	vec4 params;        // cols, rows, tile_size, triangle_count
} pc;

// Octahedral decode, identical to tork_crowdvat::octa_decode.
vec3 octa_decode(vec2 uv) {
	vec2 p = uv * 2.0 - 1.0;
	float py = 1.0 - abs(p.x) - abs(p.y);
	vec2 folded = p;
	if (py < 0.0) {
		folded = vec2(
			(1.0 - abs(p.y)) * (p.x >= 0.0 ? 1.0 : -1.0),
			(1.0 - abs(p.x)) * (p.y >= 0.0 ? 1.0 : -1.0));
	}
	return normalize(vec3(folded.x, py, folded.y));
}

void main() {
	ivec2 texel = ivec2(gl_GlobalInvocationID.xy);
	int cols = int(pc.params.x);
	int rows = int(pc.params.y);
	int tile = int(pc.params.z);
	int triangle_count = int(pc.params.w);
	if (texel.x >= cols * tile || texel.y >= rows * tile) {
		return;
	}
	ivec2 cell = texel / tile;
	ivec2 local = texel - cell * tile;
	vec3 dir = octa_decode(vec2(
		(float(cell.x) + 0.5) / float(cols),
		(float(cell.y) + 0.5) / float(rows)));
	// Basis identical to impostor_bake::basis_for_direction.
	vec3 forward = -dir;
	vec3 reference = abs(forward.y) > 0.99
		? vec3(0.0, 0.0, 1.0) : vec3(0.0, 1.0, 0.0);
	vec3 right = normalize(cross(reference, forward));
	vec3 up = cross(forward, right);
	float radius = pc.center_radius.w;
	float nx = ((float(local.x) + 0.5) / float(tile)) * 2.0 - 1.0;
	float ny = 1.0 - ((float(local.y) + 0.5) / float(tile)) * 2.0;
	vec3 origin = pc.center_radius.xyz
		+ right * (nx * radius) + up * (ny * radius)
		- forward * radius;

	float best_t = 1e30;
	vec3 best_albedo = vec3(0.0);
	vec3 best_normal = vec3(0.0, 1.0, 0.0);
	for (int i = 0; i < triangle_count; i++) {
		vec4 t0 = tri[i * 4 + 0];
		vec4 t1 = tri[i * 4 + 1];
		vec4 t2 = tri[i * 4 + 2];
		vec3 e1 = t1.xyz - t0.xyz;
		vec3 e2 = t2.xyz - t0.xyz;
		vec3 pvec = cross(forward, e2);
		float det = dot(e1, pvec);
		if (abs(det) < 1e-12) {
			continue;
		}
		float inv_det = 1.0 / det;
		vec3 tvec = origin - t0.xyz;
		float u = dot(tvec, pvec) * inv_det;
		if (u < 0.0 || u > 1.0) {
			continue;
		}
		vec3 qvec = cross(tvec, e1);
		float v = dot(forward, qvec) * inv_det;
		if (v < 0.0 || u + v > 1.0) {
			continue;
		}
		float t = dot(e2, qvec) * inv_det;
		if (t < 0.0 || t >= best_t) {
			continue;
		}
		best_t = t;
		best_albedo = vec3(t0.w, t1.w, t2.w);
		best_normal = tri[i * 4 + 3].xyz;
		if (dot(best_normal, forward) > 0.0) {
			best_normal = -best_normal;
		}
	}

	if (best_t >= 1e29) {
		imageStore(atlas_albedo, texel, vec4(0.0));
		imageStore(atlas_normal_depth, texel, vec4(0.5, 1.0, 0.5, 1.0));
		return;
	}
	float depth = clamp(best_t / (2.0 * radius), 0.0, 1.0);
	imageStore(atlas_albedo, texel, vec4(best_albedo, 1.0));
	imageStore(atlas_normal_depth, texel,
		vec4(best_normal * 0.5 + 0.5, depth));
}
