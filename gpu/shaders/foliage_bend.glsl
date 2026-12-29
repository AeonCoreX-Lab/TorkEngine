#[compute]
#version 450

// TorkEngine foliage bend-field update (mirrors tork_foliage).
//
// Each cell of a ground-plane grid stores a 2D bending
// displacement and its spring velocity (vec4: disp.xz, vel.xz).
// Interactors (player, creatures, vehicles) push cells away with
// radial falloff; a damped spring pulls displacement back to
// rest. The buffer is persistent across frames (an imported
// resource in the tork_gpu frame graph) and is read by the
// particle pass and, on device, by foliage vertex shaders.

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) buffer BendCells {
	vec4 cells[]; // xy = displacement xz, zw = velocity xz
} bend;

layout(set = 0, binding = 1, std140) uniform Interactors {
	vec4 items[8]; // xz = world position, z = radius, w = strength
} interactors;

layout(push_constant, std430) uniform PushConstants {
	float dt;
	float cell_count;
	float grid_width; // cells along x
	float origin_x; // world x of cell (0,0) centre
	float origin_z; // world z of cell (0,0) centre
	float cell_size; // world units per cell
	float spring_k; // recovery stiffness
	float damping; // velocity damping coefficient
	float interactor_count;
	float max_displacement;
} pc;

void main() {
	uint index = gl_GlobalInvocationID.x;
	if (index >= uint(pc.cell_count)) {
		return;
	}
	float grid_w = pc.grid_width;
	vec2 cell = vec2(mod(float(index), grid_w), floor(float(index) / grid_w));
	// Cell centres, matching tork_foliage BendingField::cell_center
	// (origin is the field's min corner, not cell (0,0)'s centre).
	vec2 world = vec2(pc.origin_x, pc.origin_z)
			+ (cell + vec2(0.5)) * pc.cell_size;

	vec4 state = bend.cells[index];
	vec2 disp = state.xy;
	vec2 vel = state.zw;

	// Damped spring recovery toward rest (tork_foliage bending).
	vec2 accel = -pc.spring_k * disp - pc.damping * vel;

	// Interactor push: radial falloff, strongest at the centre.
	int count = int(pc.interactor_count);
	for (int i = 0; i < count && i < 8; i++) {
		vec4 item = interactors.items[i];
		vec2 delta = world - item.xy;
		float dist = length(delta);
		float radius = max(item.z, 1e-4);
		if (dist < radius) {
			// Smoothstep falloff, same shape as the CPU reference
			// (tork_foliage::displacement_at): 1 at centre, 0 at
			// radius, zero slope at both ends. The temporal model
			// differs on purpose: GPU integrates a damped spring,
			// CPU decays + stamps max-magnitude.
			float t = 1.0 - dist / radius;
			float falloff = t * t * (3.0 - 2.0 * t);
			vec2 dir = dist > 1e-4 ? delta / dist : vec2(1.0, 0.0);
			accel += dir * (falloff * item.w);
		}
	}

	// Semi-implicit Euler, matching the CPU reference ordering.
	vel += accel * pc.dt;
	disp += vel * pc.dt;
	float len = length(disp);
	if (len > pc.max_displacement) {
		disp *= pc.max_displacement / len;
	}
	bend.cells[index] = vec4(disp, vel);
}
