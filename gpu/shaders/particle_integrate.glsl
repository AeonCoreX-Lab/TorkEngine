#[compute]
#version 450

// TorkEngine GPU particle integration (mirrors tork_particle).
//
// One thread per particle, SoA-by-struct storage buffer:
// pos_life (xyz position, w remaining life) and vel_size (xyz
// velocity, w size). Gravity + drag integration, sway sampled
// from the foliage bend field (so particles drift with the same
// wind/bend the foliage shows — this read is why the frame graph
// puts a barrier between `foliage_bend` and `particle_integrate`),
// and deterministic hash respawn when life expires. The buffer is
// persistent across frames (imported in the tork_gpu graph).

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

struct Particle {
	vec4 pos_life;
	vec4 vel_size;
};

layout(set = 0, binding = 0, std430) buffer Particles {
	Particle particles[];
} sim;

layout(set = 0, binding = 1, std430) readonly buffer BendCells {
	vec4 cells[]; // xy = displacement xz, zw = velocity xz
} bend;

layout(push_constant, std430) uniform PushConstants {
	float dt;
	float particle_count;
	float gravity; // y acceleration, negative = down
	float drag; // exponential drag coefficient
	float time; // seconds, for respawn hashing
	float bend_grid_width;
	float bend_grid_height;
	float bend_origin_x;
	float bend_origin_z;
	float bend_cell_size;
	float sway; // bend influence strength
	float emitter_radius;
	float emitter_y;
} pc;

// Deterministic per-particle hash (no state, stable respawns).
float hash1(uint seed) {
	uint h = seed * 747796405u + 2891336453u;
	h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
	h = (h >> 22u) ^ h;
	return float(h) * (1.0 / 4294967295.0);
}

vec2 bend_at(vec2 world_xz) {
	// Bend cells are centre-sampled (foliage_bend writes cell
	// centres at origin + (cell + 0.5) * cell_size), so shift by
	// half a cell before flooring to the nearest centre's cell.
	vec2 grid = (world_xz - vec2(pc.bend_origin_x, pc.bend_origin_z))
			/ max(pc.bend_cell_size, 1e-4) - vec2(0.5);
	ivec2 cell = ivec2(floor(grid));
	if (cell.x < 0 || cell.y < 0
			|| cell.x >= int(pc.bend_grid_width)
			|| cell.y >= int(pc.bend_grid_height)) {
		return vec2(0.0);
	}
	uint index = uint(cell.y) * uint(pc.bend_grid_width) + uint(cell.x);
	return bend.cells[index].xy;
}

void main() {
	uint index = gl_GlobalInvocationID.x;
	if (index >= uint(pc.particle_count)) {
		return;
	}
	Particle p = sim.particles[index];
	float life = p.pos_life.w - pc.dt;

	if (life <= 0.0) {
		// Respawn in a disc around the emitter origin.
		uint frame_seed = index + uint(pc.time * 60.0) * 2654435761u;
		float angle = hash1(frame_seed) * 6.2831853;
		float radius = sqrt(hash1(frame_seed + 1u)) * pc.emitter_radius;
		p.pos_life = vec4(cos(angle) * radius, pc.emitter_y,
				sin(angle) * radius, 2.0 + hash1(frame_seed + 2u) * 3.0);
		p.vel_size = vec4((hash1(frame_seed + 3u) - 0.5) * 0.6,
				1.5 + hash1(frame_seed + 4u) * 1.5,
				(hash1(frame_seed + 5u) - 0.5) * 0.6,
				0.05 + hash1(frame_seed + 6u) * 0.1);
		sim.particles[index] = p;
		return;
	}

	vec3 vel = p.vel_size.xyz;
	vel.y += pc.gravity * pc.dt;
	vel *= exp(-pc.drag * pc.dt);
	// Sway with the foliage bend field at the particle position.
	vec2 sway = bend_at(p.pos_life.xz) * pc.sway;
	vel.xz += sway * pc.dt;

	p.pos_life.xyz += vel * pc.dt;
	p.pos_life.w = life;
	p.vel_size.xyz = vel;
	sim.particles[index] = p;
}
