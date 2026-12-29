#[compute]
#version 450

// TorkEngine GPU instance culling, pass 1 of 4 (mirrors
// tork_hiz::instance::cull_instances exactly).
//
// One thread per instance: disabled / no-cull flags, frustum
// AABB p-vertex test against the six planes, screen projection,
// then Hi-Z occlusion against the depth pyramid (previous
// frame's, in a real renderer). Survivors set a visibility flag;
// each workgroup also writes its visible count for the scan
// pass, and a stats block counts why the rest were dropped.
// Conservative throughout: non-finite bounds, near-plane
// straddlers and missing pyramid levels keep the instance.
//
// Chain: instance_cull -> instance_scan (prefix sum over
// workgroup counts) -> instance_compact (deterministic scatter
// of indirect commands + visible IDs, input order) ->
// instance_clear_tail (zero commands past the visible count so
// an explicit-count indirect draw is safe without CPU readback).

layout(local_size_x = 256, local_size_y = 1, local_size_z = 1) in;

// CullParams block, 192 bytes std430 (tork_hiz::CullParams::pack).
layout(set = 0, binding = 0, std430) readonly buffer Params {
	mat4 view_proj;
	vec4 planes[6]; // left, right, bottom, top, near, far
	uvec4 counts; // instance_count, mode, max_hiz_level, _
	vec4 misc; // viewport_w, viewport_h, bias, _
} pc;

// GpuInstance record, 64 bytes std430 (tork_hiz::GpuInstance).
struct GpuInstance {
	vec4 aabb_min_radius; // xyz = min, w = sphere radius
	vec4 aabb_max_flags; // xyz = max, w = flag bits
	uvec4 draw; // index_count, first_index, vertex_offset bits, instance_count
	uvec4 ids; // instance_id, mesh_id, material_id, transform_index
};
layout(set = 0, binding = 1, std430) readonly buffer Instances {
	GpuInstance instances[];
} inst;

// Hi-Z pyramid levels as a texture array (level 0 first,
// unused slots repeat the coarsest level), tork_hiz depth
// convention (0 = near, 1 = far, max reduction per level).
// Separate ceiling-division level textures — not one mipmapped
// texture — so odd-sized edges keep their texels and the
// pyramid max stays conservative exactly as tork_hiz builds it.
// Sampling goes through a constant-index switch: no dynamic
// sampled-image-array indexing feature is required.
layout(set = 0, binding = 2) uniform texture2D hiz_levels[12];

layout(set = 0, binding = 3, std430) writeonly buffer Flags {
	uint flags[];
} out_flags;
layout(set = 0, binding = 4, std430) writeonly buffer GroupCounts {
	uint group_counts[];
} out_groups;
// visible, frustum_culled, hiz_culled, disabled
layout(set = 0, binding = 5, std430) buffer Stats {
	uint stats[];
} out_stats;

const uint FLAG_DISABLED = 1u;
const uint FLAG_NO_CULL = 2u;
const uint FLAG_NO_OCCLUSION = 4u;
const uint MODE_OFF = 0u;
const uint MODE_FRUSTUM_ONLY = 1u;

shared uint group_visible;

bool finite3(vec3 v) {
	return !isnan(v.x) && !isnan(v.y) && !isnan(v.z)
			&& !isinf(v.x) && !isinf(v.y) && !isinf(v.z);
}

bool aabb_visible(vec3 mn, vec3 mx) {
	for (int i = 0; i < 6; i++) {
		vec4 p = pc.planes[i];
		vec3 pv = vec3(p.x >= 0.0 ? mx.x : mn.x,
				p.y >= 0.0 ? mx.y : mn.y,
				p.z >= 0.0 ? mx.z : mn.z);
		if (dot(p.xyz, pv) + p.w < 0.0) {
			return false;
		}
	}
	return true;
}


ivec2 hiz_level_size(uint mip) {
	switch (mip) {
		case 0u: return textureSize(hiz_levels[0], 0);
		case 1u: return textureSize(hiz_levels[1], 0);
		case 2u: return textureSize(hiz_levels[2], 0);
		case 3u: return textureSize(hiz_levels[3], 0);
		case 4u: return textureSize(hiz_levels[4], 0);
		case 5u: return textureSize(hiz_levels[5], 0);
		case 6u: return textureSize(hiz_levels[6], 0);
		case 7u: return textureSize(hiz_levels[7], 0);
		case 8u: return textureSize(hiz_levels[8], 0);
		case 9u: return textureSize(hiz_levels[9], 0);
		case 10u: return textureSize(hiz_levels[10], 0);
		default: return textureSize(hiz_levels[11], 0);
	}
}

float hiz_fetch(uint mip, ivec2 pos) {
	switch (mip) {
		case 0u: return texelFetch(hiz_levels[0], pos, 0).r;
		case 1u: return texelFetch(hiz_levels[1], pos, 0).r;
		case 2u: return texelFetch(hiz_levels[2], pos, 0).r;
		case 3u: return texelFetch(hiz_levels[3], pos, 0).r;
		case 4u: return texelFetch(hiz_levels[4], pos, 0).r;
		case 5u: return texelFetch(hiz_levels[5], pos, 0).r;
		case 6u: return texelFetch(hiz_levels[6], pos, 0).r;
		case 7u: return texelFetch(hiz_levels[7], pos, 0).r;
		case 8u: return texelFetch(hiz_levels[8], pos, 0).r;
		case 9u: return texelFetch(hiz_levels[9], pos, 0).r;
		case 10u: return texelFetch(hiz_levels[10], pos, 0).r;
		default: return texelFetch(hiz_levels[11], pos, 0).r;
	}
}

// Returns: 0 = visible, 1 = frustum-culled, 2 = hiz-culled.
uint test_instance(GpuInstance g, uint flags) {
	uint mode = pc.counts.y;
	if (mode == MODE_OFF || (flags & FLAG_NO_CULL) != 0u) {
		return 0u;
	}
	vec3 mn = g.aabb_min_radius.xyz;
	vec3 mx = g.aabb_max_flags.xyz;
	if (!finite3(mn) || !finite3(mx)) {
		return 0u;
	}
	if (!aabb_visible(mn, mx)) {
		return 1u;
	}
	// Project the 8 corners (tork_hiz::project_aabb).
	vec2 viewport = pc.misc.xy;
	vec2 rect_min = vec2(1e30);
	vec2 rect_max = vec2(-1e30);
	float nearest = 1e30;
	for (int c = 0; c < 8; c++) {
		vec3 corner = vec3((c & 1) != 0 ? mx.x : mn.x,
				(c & 2) != 0 ? mx.y : mn.y,
				(c & 4) != 0 ? mx.z : mn.z);
		vec4 clip = pc.view_proj * vec4(corner, 1.0);
		if (isnan(clip.w) || isinf(clip.w) || clip.w <= 1e-6) {
			return 0u; // behind / straddling near plane: draw
		}
		vec3 ndc = clip.xyz / clip.w;
		if (!finite3(ndc)) {
			return 0u;
		}
		vec2 px = vec2((ndc.x * 0.5 + 0.5) * viewport.x,
				(0.5 - ndc.y * 0.5) * viewport.y);
		rect_min = min(rect_min, px);
		rect_max = max(rect_max, px);
		nearest = min(nearest, ndc.z);
	}
	if (rect_max.x < 0.0 || rect_max.y < 0.0
			|| rect_min.x > viewport.x || rect_min.y > viewport.y) {
		return 1u;
	}
	rect_min = clamp(rect_min, vec2(0.0), viewport);
	rect_max = clamp(rect_max, vec2(0.0), viewport);
	nearest = clamp(nearest, 0.0, 1.0);
	if (mode == MODE_FRUSTUM_ONLY || (flags & FLAG_NO_OCCLUSION) != 0u) {
		return 0u;
	}
	vec2 rect_size = rect_max - rect_min;
	if (rect_size.x <= 0.0 || rect_size.y <= 0.0) {
		return 0u;
	}
	// Hi-Z test (tork_hiz::is_occluded_capped): coarsest level
	// whose texels are no larger than the footprint, capped by
	// the tier level and the levels actually present; scan every
	// texel the rectangle touches at that level.
	float footprint = max(rect_size.x, rect_size.y);
	uint mip = footprint <= 1.0 ? 0u : uint(findMSB(uint(footprint)));
	mip = min(mip, min(pc.counts.z, 11u));
	ivec2 level_size = hiz_level_size(mip);
	ivec2 t0 = ivec2(clamp(rect_min / viewport, vec2(0.0), vec2(1.0))
			* vec2(level_size));
	ivec2 t1 = ivec2(clamp(rect_max / viewport, vec2(0.0), vec2(1.0))
			* vec2(level_size));
	t0 = min(t0, level_size - 1);
	t1 = min(t1, level_size - 1);
	float occluder_max = 0.0;
	for (int y = t0.y; y <= t1.y; y++) {
		for (int x = t0.x; x <= t1.x; x++) {
			occluder_max = max(occluder_max,
					hiz_fetch(mip, ivec2(x, y)));
		}
	}
	float bias = max(pc.misc.z, 0.0);
	return nearest > occluder_max + bias ? 2u : 0u;
}

void main() {
	uint i = gl_GlobalInvocationID.x;
	if (gl_LocalInvocationIndex == 0u) {
		group_visible = 0u;
	}
	barrier();
	uint visible = 0u;
	if (i < pc.counts.x) {
		GpuInstance g = inst.instances[i];
		uint flags = floatBitsToUint(g.aabb_max_flags.w);
		if ((flags & FLAG_DISABLED) != 0u) {
			atomicAdd(out_stats.stats[3], 1u);
		} else {
			uint verdict = test_instance(g, flags);
			if (verdict == 0u) {
				visible = 1u;
				atomicAdd(out_stats.stats[0], 1u);
			} else if (verdict == 1u) {
				atomicAdd(out_stats.stats[1], 1u);
			} else {
				atomicAdd(out_stats.stats[2], 1u);
			}
		}
		out_flags.flags[i] = visible;
	}
	if (visible != 0u) {
		atomicAdd(group_visible, 1u);
	}
	barrier();
	if (gl_LocalInvocationIndex == 0u) {
		out_groups.group_counts[gl_WorkGroupID.x] = group_visible;
	}
}
