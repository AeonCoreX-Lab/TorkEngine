#[compute]
#version 450

// TorkEngine mesh voxelisation (own implementation): bake a
// triangle mesh into sparse SDF bricks, the Brixelizer-style
// representation tork_gi traces. One invocation per allocated
// voxel; each computes the exact closest-point distance to the
// mesh (triangle AABB reject first) and the pseudo-normal sign
// for closed meshes, mirroring modules/tork_gi/src/mesh.rs +
// voxelise.rs, which are the CPU ground truth.
//
// Cost is O(allocated voxels x triangles) with AABB rejection:
// a rebuild-on-demand pass for static/dynamic mesh sets the game
// registers with the harness, not a per-frame pass for huge
// meshes (the CPU BVH bake covers those; see docs/gpu-wiring.md).
//
// Layout contract: modules/tork_gi/src/gpu_layout.rs.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

// 8 vec4 per triangle: p0/albedo.r, p1/albedo.g, p2/albedo.b,
// emissive/0, corner pseudo-normals n0/n1/n2, face normal/0.
layout(set = 0, binding = 0, std430) readonly buffer Triangles {
	vec4 tri[];
};
// One ivec4 per allocated brick: coord.xyz, atlas slot.
layout(set = 0, binding = 1, std430) readonly buffer BrickList {
	ivec4 bricks[];
};
// Atlas voxels: 512 per brick x 2 vec4 (sdf/albedo, emissive/1).
layout(set = 0, binding = 2, std430) writeonly buffer Atlas {
	vec4 atlas[];
};

layout(push_constant, std430) uniform PushConstants {
	vec4 origin_voxel; // grid origin.xyz, voxel size
	vec4 params;       // triangle count, allocated bricks, signed mode, narrow band
} pc;

// Exact closest point on triangle abc to p, with barycentrics.
// Region classification after Ericson, Real-Time Collision
// Detection (2005) 5.1.5 — same algorithm as the CPU reference.
vec3 closest_point_triangle(vec3 p, vec3 a, vec3 b, vec3 c, out vec3 bary) {
	vec3 ab = b - a;
	vec3 ac = c - a;
	vec3 ap = p - a;
	float d1 = dot(ab, ap);
	float d2 = dot(ac, ap);
	if (d1 <= 0.0 && d2 <= 0.0) {
		bary = vec3(1.0, 0.0, 0.0);
		return a;
	}
	vec3 bp = p - b;
	float d3 = dot(ab, bp);
	float d4 = dot(ac, bp);
	if (d3 >= 0.0 && d4 <= d3) {
		bary = vec3(0.0, 1.0, 0.0);
		return b;
	}
	float vc = d1 * d4 - d3 * d2;
	if (vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0) {
		float v = d1 / (d1 - d3);
		bary = vec3(1.0 - v, v, 0.0);
		return a + ab * v;
	}
	vec3 cp = p - c;
	float d5 = dot(ab, cp);
	float d6 = dot(ac, cp);
	if (d6 >= 0.0 && d5 <= d6) {
		bary = vec3(0.0, 0.0, 1.0);
		return c;
	}
	float vb = d5 * d2 - d1 * d6;
	if (vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0) {
		float w = d2 / (d2 - d6);
		bary = vec3(1.0 - w, 0.0, w);
		return a + ac * w;
	}
	float va = d3 * d6 - d5 * d4;
	if (va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0) {
		float w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
		bary = vec3(0.0, 1.0 - w, w);
		return b + (c - b) * w;
	}
	float denom = 1.0 / (va + vb + vc);
	float v = vb * denom;
	float w = vc * denom;
	bary = vec3(1.0 - v - w, v, w);
	return a + ab * v + ac * w;
}

void main() {
	uint id = gl_GlobalInvocationID.x;
	uint allocated = uint(pc.params.y);
	if (id >= allocated * 512u) {
		return;
	}
	uint slot = id / 512u;
	uint local = id % 512u;
	ivec3 brick_coord = bricks[slot].xyz;
	ivec3 voxel_local = ivec3(int(local % 8u), int((local / 8u) % 8u), int(local / 64u));
	float voxel_size = pc.origin_voxel.w;
	vec3 center = pc.origin_voxel.xyz
			+ (vec3(brick_coord * 8 + voxel_local) + 0.5) * voxel_size;

	uint triangle_count = uint(pc.params.x);
	bool signed_mode = pc.params.z > 0.5;
	float best_dist = 1e30;
	vec3 best_albedo = vec3(1.0);
	vec3 best_emissive = vec3(0.0);
	vec3 best_point = center;
	vec3 best_pseudo = vec3(0.0, 1.0, 0.0);

	for (uint t = 0u; t < triangle_count; t++) {
		uint base = t * 8u;
		vec3 p0 = tri[base].xyz;
		vec3 p1 = tri[base + 1u].xyz;
		vec3 p2 = tri[base + 2u].xyz;
		// AABB reject: lower bound on distance to this triangle.
		vec3 lo = min(p0, min(p1, p2));
		vec3 hi = max(p0, max(p1, p2));
		vec3 outside = max(max(lo - center, center - hi), vec3(0.0));
		if (dot(outside, outside) >= best_dist * best_dist) {
			continue;
		}
		vec3 bary;
		vec3 point = closest_point_triangle(center, p0, p1, p2, bary);
		float dist = length(center - point);
		if (dist >= best_dist) {
			continue;
		}
		best_dist = dist;
		best_point = point;
		best_albedo = vec3(tri[base].w, tri[base + 1u].w, tri[base + 2u].w);
		best_emissive = tri[base + 3u].xyz;
		// Pseudo-normal at the closest feature (Baerentzen &
		// Aanaes 2005), mirroring the CPU classification: face
		// interior -> face normal, edge -> mean of the edge's
		// corner pseudo-normals, vertex -> corner pseudo-normal.
		int zeros = (bary.x <= 1e-6 ? 1 : 0) + (bary.y <= 1e-6 ? 1 : 0)
				+ (bary.z <= 1e-6 ? 1 : 0);
		if (zeros == 0) {
			best_pseudo = tri[base + 7u].xyz;
		} else if (zeros == 1) {
			vec3 n0 = tri[base + 4u].xyz;
			vec3 n1 = tri[base + 5u].xyz;
			vec3 n2 = tri[base + 6u].xyz;
			vec3 edge_n = bary.x <= 1e-6 ? (n1 + n2)
					: (bary.y <= 1e-6 ? (n2 + n0) : (n0 + n1));
			best_pseudo = normalize(edge_n + vec3(1e-12));
		} else {
			uint corner = bary.x >= bary.y && bary.x >= bary.z ? 0u
					: (bary.y >= bary.z ? 1u : 2u);
			best_pseudo = tri[base + 4u + corner].xyz;
		}
	}

	float sdf = best_dist;
	if (triangle_count == 0u) {
		sdf = pc.params.w;
	} else if (signed_mode && dot(center - best_point, best_pseudo) < 0.0) {
		sdf = -best_dist;
	}
	uint out_base = (slot * 512u + local) * 2u;
	atlas[out_base] = vec4(sdf, best_albedo);
	atlas[out_base + 1u] = vec4(best_emissive, 1.0);
}
