#[compute]
#version 450

// TorkEngine GPU instance culling, pass 3 of 4: scatter the
// survivors into dense indirect-draw + visible-ID buffers.
// Each workgroup prefix-sums its own 256 visibility flags in
// shared memory and adds the workgroup base offset from
// instance_scan, so slot order is exactly input order — the
// same order tork_hiz::instance::cull_instances produces, with
// no atomic-append nondeterminism. `first_instance` carries the
// compacted slot, so a vertex shader recovers the instance via
// visible_ids[gl_InstanceIndex] (plus the command's
// first_instance base) and then the GpuInstance record.

layout(local_size_x = 256, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Params {
	mat4 view_proj;
	vec4 planes[6];
	uvec4 counts; // instance_count, mode, max_hiz_level, _
	vec4 misc;
} pc;

struct GpuInstance {
	vec4 aabb_min_radius;
	vec4 aabb_max_flags;
	uvec4 draw; // index_count, first_index, vertex_offset bits, instance_count
	uvec4 ids; // instance_id, mesh_id, material_id, transform_index
};
layout(set = 0, binding = 1, std430) readonly buffer Instances {
	GpuInstance instances[];
} inst;
layout(set = 0, binding = 2, std430) readonly buffer Flags {
	uint flags[];
} in_flags;
layout(set = 0, binding = 3, std430) readonly buffer GroupOffsets {
	uint group_offsets[];
} in_offsets;

// VkDrawIndexedIndirectCommand, 20 bytes, std430 array stride 20.
struct DrawIndexedIndirect {
	uint index_count;
	uint instance_count;
	uint first_index;
	uint vertex_offset_bits;
	uint first_instance;
};
layout(set = 0, binding = 4, std430) writeonly buffer Indirect {
	DrawIndexedIndirect commands[];
} out_indirect;
layout(set = 0, binding = 5, std430) writeonly buffer VisibleIds {
	uint visible_ids[];
} out_ids;

shared uint scan[256];

void main() {
	uint i = gl_GlobalInvocationID.x;
	uint tid = gl_LocalInvocationIndex;
	uint flag = i < pc.counts.x ? in_flags.flags[i] : 0u;
	scan[tid] = flag;
	barrier();
	// Hillis-Steele inclusive scan over the workgroup flags.
	for (uint offset = 1u; offset < 256u; offset <<= 1u) {
		uint add = tid >= offset ? scan[tid - offset] : 0u;
		barrier();
		scan[tid] += add;
		barrier();
	}
	if (flag == 0u) {
		return;
	}
	uint slot = in_offsets.group_offsets[gl_WorkGroupID.x]
			+ scan[tid] - 1u;
	GpuInstance g = inst.instances[i];
	DrawIndexedIndirect cmd;
	cmd.index_count = g.draw.x;
	cmd.instance_count = g.draw.w;
	cmd.first_index = g.draw.y;
	cmd.vertex_offset_bits = g.draw.z;
	cmd.first_instance = slot;
	out_indirect.commands[slot] = cmd;
	out_ids.visible_ids[slot] = g.ids.x;
}
