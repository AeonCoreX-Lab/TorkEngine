#[compute]
#version 450

// TorkEngine GPU instance culling, pass 4 of 4: zero the
// indirect commands (and visible IDs) in slots
// [visible_count, instance_count). Godot's
// draw_list_draw_indirect takes an explicit draw count rather
// than a GPU count buffer, so the safe submission is
// instance_count commands with the tail neutralised — empty
// commands (index_count 0) draw nothing, and no CPU readback of
// the visible count stalls the frame.

layout(local_size_x = 256, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) readonly buffer Params {
	mat4 view_proj;
	vec4 planes[6];
	uvec4 counts; // instance_count, mode, max_hiz_level, _
	vec4 misc;
} pc;
layout(set = 0, binding = 1, std430) readonly buffer VisibleCount {
	uint visible_count;
} in_count;

struct DrawIndexedIndirect {
	uint index_count;
	uint instance_count;
	uint first_index;
	uint vertex_offset_bits;
	uint first_instance;
};
layout(set = 0, binding = 2, std430) writeonly buffer Indirect {
	DrawIndexedIndirect commands[];
} out_indirect;
layout(set = 0, binding = 3, std430) writeonly buffer VisibleIds {
	uint visible_ids[];
} out_ids;

void main() {
	uint slot = gl_GlobalInvocationID.x;
	if (slot >= pc.counts.x || slot < in_count.visible_count) {
		return;
	}
	DrawIndexedIndirect empty;
	empty.index_count = 0u;
	empty.instance_count = 0u;
	empty.first_index = 0u;
	empty.vertex_offset_bits = 0u;
	empty.first_instance = 0u;
	out_indirect.commands[slot] = empty;
	out_ids.visible_ids[slot] = 0u;
}
