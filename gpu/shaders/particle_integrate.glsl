#[compute]
#version 450

// TorkEngine GPU particle step — the unified SoA layout.
//
// This shader integrates exactly the buffers
// modules/tork_particle/src/descriptor.rs packs, with the step
// definition of modules/tork_particle/src/gpu_step.rs
// (step_packed, the CPU reference): age/death check, gravity +
// wind + curl-noise + point attractor + foliage bend sway
// acceleration, linear drag factor (1 - drag*dt) clamped,
// integrate, lifetime size/alpha curves, then continuous
// analytic collision (planes / spheres / sphere containers,
// restitution + Coulomb friction + rest speed, stick, kill)
// in collider list order. The 32-bit noise/respawn hashes are
// bit-identical to the Rust ones, so CPU and GPU trajectories
// match to float precision (lavapipe fixture in
// gpu/tork_gpu_selftest.gd, values locked in
// modules/tork_particle/tests/gpu_parity.rs).
//
// Pool semantics: fixed pool, dead slots respawn from the
// emitter when enabled (hash-seeded, CPU spawn distribution);
// no emission-rate accumulator. Kill-collision marks the slot
// dead for respawn next step. Bend sway is a wind-like
// acceleration sampled from the foliage bend field (binding 3,
// written by foliage_bend — the frame graph barriers between
// the two passes).
//
// Bindings: 0 position+size, 1 velocity+age,
// 2 lifetime/alpha/seed/pad, 3 bend cells (readonly),
// 4 colliders (readonly, 3 vec4 per record, max 16),
// 5 uniform block (208 bytes, descriptor::pack_uniforms).

layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(set = 0, binding = 0, std430) buffer PositionSize {
	vec4 v[];
} position_size;

layout(set = 0, binding = 1, std430) buffer VelocityAge {
	vec4 v[];
} velocity_age;

layout(set = 0, binding = 2, std430) buffer Meta {
	vec4 v[];
} meta;

layout(set = 0, binding = 3, std430) readonly buffer BendCells {
	vec4 cells[]; // xy = displacement xz, zw = velocity xz
} bend;

layout(set = 0, binding = 4, std430) readonly buffer Colliders {
	vec4 records[]; // 3 vec4 per collider, see descriptor.rs
} colliders;

layout(set = 0, binding = 5, std140) uniform Params {
	vec4 emitter_pos_rate;
	vec4 emitter_dir_speed;
	vec4 gravity_drag;
	vec4 wind_curl_strength;
	vec4 attractor_pos_strength;
	vec4 lifetime_jitter_size_spread;
	vec4 dt_time_seed_capacity;
	vec4 misc; // curl_scale, attractor_on, seed_lo16, seed_hi16
	vec4 size_curve_t;
	vec4 size_curve_v;
	vec4 alpha_curve_t;
	vec4 alpha_curve_v;
	vec4 misc2; // collision_radius_scale, collider_count, respawn, sway
} u;

layout(push_constant, std430) uniform PushConstants {
	float bend_grid_width;
	float bend_grid_height;
	float bend_origin_x;
	float bend_origin_z;
	float bend_cell_size;
	float collider_count;
} pc;

uint seed32() {
	return uint(u.misc.z) + uint(u.misc.w) * 65536u;
}

// --- canonical 32-bit hashes (identical to noise.rs/gpu_step.rs) ---

float hash_lattice(ivec3 p, uint seed) {
	uint h = seed
		^ uint(p.x) * 0x9E3779B1u
		^ uint(p.y) * 0x85EBCA77u
		^ uint(p.z) * 0xC2B2AE3Du;
	h ^= h >> 16u;
	h *= 0x7FEB352Du;
	h ^= h >> 15u;
	h *= 0x846CA68Bu;
	h ^= h >> 16u;
	return float(h >> 8u) / 16777216.0 * 2.0 - 1.0;
}

float smooth01(float t) {
	return t * t * (3.0 - 2.0 * t);
}

float value_noise(vec3 p, uint seed) {
	ivec3 base = ivec3(floor(p));
	vec3 frac = p - floor(p);
	float corners[8];
	for (int dz = 0; dz < 2; dz++) {
		for (int dy = 0; dy < 2; dy++) {
			corners[dz * 4 + dy * 2] =
				hash_lattice(base + ivec3(0, dy, dz), seed);
			corners[dz * 4 + dy * 2 + 1] =
				hash_lattice(base + ivec3(1, dy, dz), seed);
		}
	}
	float sx = smooth01(frac.x);
	float sy = smooth01(frac.y);
	float sz = smooth01(frac.z);
	float rows[4];
	for (int i = 0; i < 4; i++) {
		rows[i] = corners[i * 2] * (1.0 - sx) + corners[i * 2 + 1] * sx;
	}
	float front = rows[0] * (1.0 - sy) + rows[1] * sy;
	float back = rows[2] * (1.0 - sy) + rows[3] * sy;
	return front * (1.0 - sz) + back * sz;
}

vec3 noise_potential(vec3 q, float scale, uint seed) {
	vec3 s = q * scale;
	return vec3(
		value_noise(s, seed),
		value_noise(s + vec3(31.7, 11.3, 7.9), seed ^ 0xA5A5u),
		value_noise(s + vec3(17.1, 47.3, 23.5), seed ^ 0x5A5Au));
}

vec3 curl_flow(vec3 p, float scale, uint seed) {
	float e = 0.1;
	vec3 dx = noise_potential(p + vec3(e, 0.0, 0.0), scale, seed);
	vec3 dxn = noise_potential(p - vec3(e, 0.0, 0.0), scale, seed);
	vec3 dy = noise_potential(p + vec3(0.0, e, 0.0), scale, seed);
	vec3 dyn_ = noise_potential(p - vec3(0.0, e, 0.0), scale, seed);
	vec3 dz = noise_potential(p + vec3(0.0, 0.0, e), scale, seed);
	vec3 dzn = noise_potential(p - vec3(0.0, 0.0, e), scale, seed);
	float inv = 1.0 / (2.0 * e);
	return vec3(
		((dy.z - dyn_.z) - (dz.y - dzn.y)) * inv,
		((dz.x - dzn.x) - (dx.z - dxn.z)) * inv,
		((dx.y - dxn.y) - (dy.x - dyn_.x)) * inv);
}

float respawn_hash(uint seed, uint index, uint frame, uint salt) {
	uint h = seed
		^ index * 0x9E3779B1u
		^ frame * 0x85EBCA77u
		^ salt * 0xC2B2AE3Du;
	h ^= h >> 16u;
	h *= 0x7FEB352Du;
	h ^= h >> 15u;
	h *= 0x846CA68Bu;
	h ^= h >> 16u;
	return float(h >> 8u) / 16777216.0;
}

float curve_eval(vec4 keys_t, vec4 keys_v, float t) {
	t = clamp(t, 0.0, 1.0);
	for (int i = 0; i < 3; i++) {
		float t0 = keys_t[i];
		float t1 = keys_t[i + 1];
		if (t <= t1) {
			if (t1 - t0 < 1e-6) {
				return keys_v[i + 1];
			}
			float f = (t - t0) / (t1 - t0);
			return keys_v[i] + (keys_v[i + 1] - keys_v[i]) * f;
		}
	}
	return keys_v[3];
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

// Earliest t in [0, 1] where segment a->b enters the sphere,
// or -1. Mirrors collision::segment_sphere_hit.
float segment_sphere_hit(vec3 a, vec3 b, vec3 center, float radius) {
	vec3 f = a - center;
	vec3 delta = b - a;
	float qa = dot(delta, delta);
	if (qa < 1e-12) {
		return -1.0;
	}
	float qb = 2.0 * dot(f, delta);
	float qc = dot(f, f) - radius * radius;
	if (qc <= 0.0) {
		return -1.0;
	}
	float discriminant = qb * qb - 4.0 * qa * qc;
	if (discriminant < 0.0) {
		return -1.0;
	}
	float t = (-qb - sqrt(discriminant)) / (2.0 * qa);
	if (t >= 0.0 && t <= 1.0) {
		return t;
	}
	return -1.0;
}

// Resolve one collider record. Returns 0 none, 1 hit, 2 killed.
// Mirrors Collider::resolve in collision.rs operation for
// operation, including continuous segment tests.
int resolve_collider(uint record_index, vec3 prev, inout vec3 pos,
		inout vec3 vel, float radius) {
	vec4 a = colliders.records[record_index * 3u];
	vec4 b = colliders.records[record_index * 3u + 1u];
	vec4 c = colliders.records[record_index * 3u + 2u];
	int kind = int(a.x + 0.5);
	int response = int(a.y + 0.5);
	radius = max(radius, 0.0);
	vec3 normal;
	if (kind == 0) {
		// Plane: normal b.xyz, offset b.w.
		normal = b.xyz;
		float dist = dot(normal, pos) - b.w;
		if (dist >= radius) {
			return 0;
		}
		float prev_dist = dot(normal, prev) - b.w;
		if (prev_dist > dist) {
			float t = clamp((prev_dist - radius) / (prev_dist - dist), 0.0, 1.0);
			pos = prev + (pos - prev) * t;
		}
		float push = radius - (dot(normal, pos) - b.w);
		pos += normal * push;
	} else if (kind == 1) {
		// Solid sphere: centre b.xyz, radius b.w.
		float limit = b.w + radius;
		vec3 d = pos - b.xyz;
		float dist = length(d);
		if (dist >= limit) {
			float t = segment_sphere_hit(prev, pos, b.xyz, limit);
			if (t < 0.0) {
				return 0;
			}
			pos = prev + (pos - prev) * t;
			d = pos - b.xyz;
			dist = length(d);
		}
		if (dist > 1e-9) {
			normal = d / dist;
		} else if (length(vel) > 1e-9) {
			normal = -vel / length(vel);
		} else {
			normal = vec3(0.0, 1.0, 0.0);
		}
		pos = b.xyz + normal * limit;
	} else {
		// Sphere container: stay within b.w - radius.
		float limit = max(b.w - radius, 0.0);
		vec3 d = pos - b.xyz;
		float dist = length(d);
		if (dist <= limit) {
			return 0;
		}
		vec3 outward = dist > 1e-9 ? d / dist : vec3(0.0, 1.0, 0.0);
		pos = b.xyz + outward * limit;
		normal = -outward;
	}
	if (response == 2) {
		return 2;
	}
	if (response == 1) {
		vel = vec3(0.0);
		return 1;
	}
	float e = clamp(a.z, 0.0, 1.0);
	float friction = a.w;
	float rest_speed = c.x;
	float vn = dot(vel, normal);
	if (vn < 0.0) {
		vel -= (1.0 + e) * vn * normal;
		float vn_after = dot(vel, normal);
		vec3 tangent = vel - vn_after * normal;
		float tangent_speed = length(tangent);
		if (tangent_speed > 1e-9) {
			float reduction = min(tangent_speed,
				max(friction, 0.0) * (1.0 + e) * (-vn));
			vel -= tangent * (reduction / tangent_speed);
		}
		float vn_rest = dot(vel, normal);
		if (abs(vn_rest) < max(rest_speed, 0.0)) {
			vel -= vn_rest * normal;
		}
	}
	return 1;
}

void respawn(uint index) {
	uint seed = seed32();
	uint frame = uint(max(u.dt_time_seed_capacity.y, 0.0) * 60.0);
	float r1 = respawn_hash(seed, index, frame, 0u);
	float r2 = respawn_hash(seed, index, frame, 1u);
	float r3 = respawn_hash(seed, index, frame, 2u);
	float r4 = respawn_hash(seed, index, frame, 3u);
	float r5 = respawn_hash(seed, index, frame, 4u);
	float r6 = respawn_hash(seed, index, frame, 5u);
	vec3 rand_dir = vec3(r1, r2, r3) * 2.0 - 1.0;
	vec3 dir = u.emitter_dir_speed.xyz
		+ rand_dir * u.lifetime_jitter_size_spread.w;
	dir /= max(length(dir), 1e-6);
	float speed = u.emitter_dir_speed.w * (0.7 + 0.6 * r4);
	float lifetime = max(u.lifetime_jitter_size_spread.x
		* (1.0 + (r5 * 2.0 - 1.0) * u.lifetime_jitter_size_spread.y), 0.01);
	position_size.v[index] = vec4(u.emitter_pos_rate.xyz,
		u.lifetime_jitter_size_spread.z
			* curve_eval(u.size_curve_t, u.size_curve_v, 0.0));
	velocity_age.v[index] = vec4(dir * speed, 0.0);
	meta.v[index] = vec4(lifetime,
		curve_eval(u.alpha_curve_t, u.alpha_curve_v, 0.0), r6, 0.0);
}

void main() {
	uint index = gl_GlobalInvocationID.x;
	if (index >= uint(u.dt_time_seed_capacity.w)) {
		return;
	}
	float dt = max(u.dt_time_seed_capacity.x, 0.0);
	vec4 pos_size = position_size.v[index];
	vec4 vel_age = velocity_age.v[index];
	vec4 m = meta.v[index];
	float lifetime = m.x;
	float age = vel_age.w + dt;
	if (lifetime <= 0.0 || age >= lifetime) {
		if (u.misc2.z > 0.5) {
			respawn(index);
		} else {
			vel_age.w = max(lifetime, 0.0);
			m.y = 0.0;
			velocity_age.v[index] = vel_age;
			meta.v[index] = m;
		}
		return;
	}
	vec3 pos = pos_size.xyz;
	vec3 accel = u.gravity_drag.xyz + u.wind_curl_strength.xyz;
	if (u.wind_curl_strength.w != 0.0) {
		accel += curl_flow(pos, u.misc.x, seed32())
			* u.wind_curl_strength.w;
	}
	if (u.misc.y > 0.5) {
		vec3 d = u.attractor_pos_strength.xyz - pos;
		float dist = max(length(d), 0.1);
		float s = u.attractor_pos_strength.w / (dist * dist);
		accel += d / dist * s;
	}
	if (u.misc2.w != 0.0) {
		vec2 sway = bend_at(pos.xz) * u.misc2.w;
		accel.x += sway.x;
		accel.z += sway.y;
	}
	float drag_factor = clamp(1.0 - u.gravity_drag.w * dt, 0.0, 1.0);
	vec3 vel = (vel_age.xyz + accel * dt) * drag_factor;
	vec3 new_pos = pos + vel * dt;
	float t = age / lifetime;
	float size = u.lifetime_jitter_size_spread.z
		* curve_eval(u.size_curve_t, u.size_curve_v, t);
	float alpha = curve_eval(u.alpha_curve_t, u.alpha_curve_v, t);
	bool killed = false;
	int collider_count = clamp(int(pc.collider_count + 0.5), 0, 16);
	float radius = size * u.misc2.x;
	for (int i = 0; i < collider_count; i++) {
		int outcome = resolve_collider(uint(i), pos, new_pos, vel, radius);
		if (outcome == 2) {
			killed = true;
			break;
		}
	}
	position_size.v[index] = vec4(new_pos, size);
	if (killed) {
		velocity_age.v[index] = vec4(vel, lifetime);
		meta.v[index] = vec4(lifetime, 0.0, m.z, 0.0);
	} else {
		velocity_age.v[index] = vec4(vel, age);
		meta.v[index] = vec4(lifetime, alpha, m.z, 0.0);
	}
}
