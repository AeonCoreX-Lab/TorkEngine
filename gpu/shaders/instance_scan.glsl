#[compute]
#version 450

// TorkEngine GPU instance culling, pass 2 of 4: exclusive
// prefix sum over the per-workgroup visible counts written by
// instance_cull, plus the total visible count. One workgroup of
// 256 threads; each thread sums a contiguous chunk of workgroup
// counts (at most 16 at the desktop tier cap of 1,048,576
// instances / 256), a Hillis-Steele scan over the chunk sums in
// shared memory gives each chunk its base offset, and each
// thread writes its chunk's per-workgroup offsets. Deterministic
// slots are what make the compaction order match the CPU
// reference (tork_hiz::instance::cull_instances) exactly.

layout(local_size_x = 256, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Params {
	mat4 view_proj;
	vec4 planes[6];
	uvec4 counts; // instance_count, mode, max_hiz_level, _
	vec4 misc;
} pc;
layout(set = 0, binding = 1, std430) readonly buffer GroupCounts {
	uint group_counts[];
} in_groups;
layout(set = 0, binding = 2, std430) writeonly buffer GroupOffsets {
	uint group_offsets[];
} out_offsets;
layout(set = 0, binding = 3, std430) writeonly buffer VisibleCount {
	uint visible_count;
} out_count;

shared uint chunk_sums[256];

void main() {
	uint instance_count = pc.counts.x;
	uint groups = (instance_count + 255u) / 256u;
	uint tid = gl_LocalInvocationIndex;
	uint chunk = (groups + 255u) / 256u;
	uint begin = tid * chunk;
	uint end = min(begin + chunk, groups);
	uint sum = 0u;
	for (uint g = begin; g < end; g++) {
		sum += in_groups.group_counts[g];
	}
	chunk_sums[tid] = sum;
	barrier();
	// Hillis-Steele inclusive scan over the 256 chunk sums.
	for (uint offset = 1u; offset < 256u; offset <<= 1u) {
		uint add = tid >= offset ? chunk_sums[tid - offset] : 0u;
		barrier();
		chunk_sums[tid] += add;
		barrier();
	}
	uint running = chunk_sums[tid] - sum; // exclusive base
	for (uint g = begin; g < end; g++) {
		out_offsets.group_offsets[g] = running;
		running += in_groups.group_counts[g];
	}
	if (tid == 255u) {
		out_count.visible_count = chunk_sums[255];
	}
}
