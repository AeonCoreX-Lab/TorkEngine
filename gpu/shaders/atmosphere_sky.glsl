#[compute]
#version 450

// TorkEngine Hillaire-style atmosphere (own implementation of
// Hillaire, EGSR 2020 — see modules/tork_postfx/src/atmosphere.rs
// for the CPU reference this shader mirrors, and
// atmosphere_gpu.rs for the dispatch contract).
//
// One shader, four modes selected by push constant, dispatched
// by gpu/tork_gpu_harness.gd in dependency order with barriers:
//   mode 0: build the transmittance LUT (x = zenith cosine,
//           y = altitude fraction) into work_img.
//   mode 3: build the multiple-scattering LUT (x = sun-zenith
//           cosine, y = altitude fraction) sampling the
//           transmittance LUT — the directional-integral +
//           geometric-series estimate of the CPU reference,
//           same 64 Fibonacci directions x 12 march steps.
//   mode 1: build the sky-view LUT for the current camera
//           altitude + sun direction, sampling transmittance
//           and multi-scatter LUTs per march step.
//   mode 2: apply aerial perspective + sky to a frame:
//           color_tex = scene colour, depth_tex = linear
//           ray distance in km in .r (0 = sky, produced by
//           linear_depth.glsl from Godot reverse-Z depth),
//           gi_tex = sky-view LUT; writes work_img, blitted
//           back into the colour buffer by the harness. Sun
//           disc is composited here from a transmittance
//           fetch, not stored in the sky-view LUT (Hillaire
//           section 5.3). March steps ride the push block
//           (apply_steps; 0 = parity default 16, tier
//           budgets use 8/12).
//
// All LUTs use texel-centre mapping and manual bilinear
// fetches with the CPU reference's weights, so readback
// texels match the Rust fixture values to half-float
// precision. Earth parameters match AtmosphereParams::default
// (compiled in; non-Earth sets are CPU-only for now).
// Units: km.
//
// Bindings: 0 scene colour, 1 sky-view, 2 linear depth,
// 3 work image, 4 transmittance, 5 multi-scatter.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D gi_tex;
layout(set = 0, binding = 2) uniform texture2D depth_tex;
layout(set = 0, binding = 3, rgba16f) uniform restrict writeonly image2D work_img;
layout(set = 0, binding = 4) uniform texture2D transmittance_tex;
layout(set = 0, binding = 5) uniform texture2D multi_scatter_tex;

layout(push_constant, std430) uniform PushConstants {
	vec2 size;            // output size in texels
	float mode;           // 0 transmittance, 1 sky-view, 2 apply, 3 multi-scatter
	float camera_alt_km;
	vec3 sun_dir;         // normalised, y-up
	float sun_intensity;
	vec3 multi_scatter;   // legacy constant, unused (LUT texture now)
	float apply_steps;    // mode 2 march steps, 0 = 16
	// mode 2 camera basis (rows: right, up, forward) + tan(fov/2)
	vec3 cam_right;
	float tan_half_fov;
	vec3 cam_up;
	float aspect;
	vec3 cam_forward;
	float _pad1;
} pc;

const float GROUND_R = 6360.0;
const float TOP_R = 6460.0;
const vec3 RAYLEIGH = vec3(0.005802, 0.013558, 0.033100);
const float MIE_SCAT = 0.003996;
const float MIE_EXT = 0.004440;
const float MIE_G = 0.8;
const vec3 OZONE = vec3(0.000650, 0.001881, 0.000085);
const float PI = 3.14159265359;

vec3 extinction(float alt_km) {
	float r = exp(-max(alt_km, 0.0) / 8.0);
	float m = exp(-max(alt_km, 0.0) / 1.2);
	float o = clamp(1.0 - abs(alt_km - 25.0) / 15.0, 0.0, 1.0);
	return RAYLEIGH * r + vec3(MIE_EXT * m) + OZONE * o;
}

// Returns (t_near, t_far) or (-1, -1).
vec2 ray_sphere(vec3 origin, vec3 dir, float radius) {
	float b = dot(origin, dir);
	float c = dot(origin, origin) - radius * radius;
	float disc = b * b - c;
	if (disc < 0.0) return vec2(-1.0);
	float s = sqrt(disc);
	return vec2(-b - s, -b + s);
}

vec3 transmittance_to_space(vec3 origin, vec3 dir, int steps) {
	vec2 ground = ray_sphere(origin, dir, GROUND_R);
	if (ground.x > 0.0) return vec3(0.0);
	vec2 top = ray_sphere(origin, dir, TOP_R);
	if (top.y <= 0.0) return vec3(1.0);
	float dt = top.y / float(steps);
	vec3 optical = vec3(0.0);
	for (int i = 0; i < steps; i++) {
		vec3 p = origin + dir * ((float(i) + 0.5) * dt);
		optical += extinction(length(p) - GROUND_R) * dt;
	}
	return exp(-optical);
}

// Manual bilinear fetch with texel-centre coordinates,
// identical weights to the CPU bilinear() (samplerless
// texelFetch only; no sampler state to drift).
vec3 bilinear_lut(texture2D tex, vec2 texel_coord) {
	ivec2 tex_size = textureSize(tex, 0);
	vec2 clamped = clamp(texel_coord, vec2(0.0), vec2(tex_size - 1));
	ivec2 p0 = ivec2(floor(clamped));
	ivec2 p1 = min(p0 + 1, tex_size - 1);
	vec2 f = clamped - vec2(p0);
	vec3 a = texelFetch(tex, p0, 0).rgb * (1.0 - f.x)
		+ texelFetch(tex, ivec2(p1.x, p0.y), 0).rgb * f.x;
	vec3 b = texelFetch(tex, ivec2(p0.x, p1.y), 0).rgb * (1.0 - f.x)
		+ texelFetch(tex, p1, 0).rgb * f.x;
	return a * (1.0 - f.y) + b * f.y;
}

// LUT sample by altitude + zenith cosine: texel centres map
// x: mu in [-1, 1], y: altitude fraction in [0, 1]
// (atmosphere::lut_sample_coords).
vec3 sample_lut(texture2D tex, float alt_km, float mu) {
	ivec2 tex_size = textureSize(tex, 0);
	vec2 coord = vec2(
		(clamp(mu, -1.0, 1.0) + 1.0) * 0.5 * float(tex_size.x) - 0.5,
		clamp(alt_km / (TOP_R - GROUND_R), 0.0, 1.0)
			* float(tex_size.y) - 0.5);
	return bilinear_lut(tex, coord);
}

vec3 sample_transmittance(float alt_km, float mu) {
	return sample_lut(transmittance_tex, alt_km, mu);
}

vec3 sample_multi_scatter(float alt_km, float mu_sun) {
	return sample_lut(multi_scatter_tex, alt_km, mu_sun);
}

float rayleigh_phase(float cos_theta) {
	return 3.0 / (16.0 * PI) * (1.0 + cos_theta * cos_theta);
}

float mie_phase(float cos_theta) {
	float g2 = MIE_G * MIE_G;
	float denom = max(1.0 + g2 - 2.0 * MIE_G * cos_theta, 1e-6);
	return (1.0 - g2) / (4.0 * PI * denom * sqrt(denom));
}

// March single scattering (+ multi-scatter LUT term when
// use_ms) from origin along dir for at most max_dist km.
// Returns radiance; transmittance through the inout parameter.
// Mirrors atmosphere::march_scattering with LUT sun visibility.
vec3 march(vec3 origin, vec3 dir, vec3 sun_dir, float max_dist,
		int steps, bool use_ms, inout vec3 throughput) {
	float t_max = max_dist;
	bool hit_ground = false;
	vec2 ground = ray_sphere(origin, dir, GROUND_R);
	if (ground.x > 0.0 && ground.x < t_max) {
		t_max = ground.x;
		hit_ground = true;
	}
	vec2 top = ray_sphere(origin, dir, TOP_R);
	if (top.y > 0.0 && top.y < t_max) t_max = top.y;
	throughput = vec3(1.0);
	if (t_max <= 0.0) return vec3(0.0);
	float dt = t_max / float(steps);
	float cos_theta = clamp(dot(dir, sun_dir), -1.0, 1.0);
	float phase_r = rayleigh_phase(cos_theta);
	float phase_m = mie_phase(cos_theta);
	vec3 radiance = vec3(0.0);
	for (int i = 0; i < steps; i++) {
		vec3 p = origin + dir * ((float(i) + 0.5) * dt);
		float r = length(p);
		float alt = r - GROUND_R;
		vec3 up = p / r;
		float mu_sun = dot(up, sun_dir);
		vec3 sun_t = sample_transmittance(alt, mu_sun);
		float dens_r = exp(-max(alt, 0.0) / 8.0);
		float dens_m = exp(-max(alt, 0.0) / 1.2);
		vec3 ext = extinction(alt);
		vec3 seg_t = exp(-ext * dt);
		vec3 scat_r = RAYLEIGH * dens_r;
		vec3 scat_m = vec3(MIE_SCAT * dens_m);
		vec3 single = (scat_r * phase_r + scat_m * phase_m) * sun_t * pc.sun_intensity;
		vec3 multi = use_ms
			? (scat_r + scat_m) * sample_multi_scatter(alt, mu_sun)
			: vec3(0.0);
		vec3 integral = mix(vec3(dt), (vec3(1.0) - seg_t) / max(ext, vec3(1e-9)),
			step(vec3(1e-9), ext));
		radiance += throughput * (single + multi) * integral;
		throughput *= seg_t;
	}
	if (hit_ground) {
		vec3 p = origin + dir * t_max;
		vec3 up = normalize(p);
		float n_dot_l = max(dot(up, sun_dir), 0.0);
		vec3 sun_t = sample_transmittance(0.0, dot(up, sun_dir));
		radiance += throughput * vec3(0.3) * n_dot_l * sun_t
			* pc.sun_intensity / PI;
	}
	return radiance;
}

vec3 sky_view_dir(vec2 uv) {
	float azimuth = uv.x * 2.0 * PI;
	float s = uv.y * 2.0 - 1.0;
	float latitude = sign(s) * s * s * (PI * 0.5);
	return vec3(cos(latitude) * sin(azimuth), sin(latitude),
		cos(latitude) * cos(azimuth));
}

vec2 sky_view_uv(vec3 dir) {
	float latitude = asin(clamp(dir.y, -1.0, 1.0));
	float s = sign(latitude) * sqrt(abs(latitude) / (PI * 0.5));
	// atan(0, 0) is undefined in GLSL (zenith/nadir dirs);
	// the CPU reference resolves it to azimuth 0.
	float azimuth = (abs(dir.x) < 1e-6 && abs(dir.z) < 1e-6)
		? 0.0 : atan(dir.x, dir.z);
	if (azimuth < 0.0) azimuth += 2.0 * PI;
	return vec2(azimuth / (2.0 * PI), 0.5 + 0.5 * s);
}

// Sky-view sample with azimuth wrap, bilinear like the CPU
// SkyViewLut::sample.
vec3 sample_sky_view(vec3 dir) {
	ivec2 tex_size = textureSize(gi_tex, 0);
	vec2 uv = sky_view_uv(dir);
	vec2 coord = vec2(uv.x * float(tex_size.x) - 0.5,
		clamp(uv.y * float(tex_size.y) - 0.5, 0.0, float(tex_size.y - 1)));
	float x = mod(coord.x, float(tex_size.x));
	int x0 = int(floor(x)) % tex_size.x;
	int x1 = (x0 + 1) % tex_size.x;
	int y0 = min(int(floor(coord.y)), tex_size.y - 1);
	int y1 = min(y0 + 1, tex_size.y - 1);
	float fx = x - floor(x);
	float fy = coord.y - float(y0);
	vec3 a = texelFetch(gi_tex, ivec2(x0, y0), 0).rgb * (1.0 - fx)
		+ texelFetch(gi_tex, ivec2(x1, y0), 0).rgb * fx;
	vec3 b = texelFetch(gi_tex, ivec2(x0, y1), 0).rgb * (1.0 - fx)
		+ texelFetch(gi_tex, ivec2(x1, y1), 0).rgb * fx;
	return a * (1.0 - fy) + b * fy;
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	if (pos.x >= int(pc.size.x) || pos.y >= int(pc.size.y)) return;
	vec2 uv = (vec2(pos) + 0.5) / pc.size;

	if (pc.mode < 0.5) {
		// Transmittance LUT (40 steps, parity contract).
		float mu = uv.x * 2.0 - 1.0;
		float alt = uv.y * (TOP_R - GROUND_R);
		vec3 origin = vec3(0.0, GROUND_R + alt, 0.0);
		vec3 dir = vec3(sqrt(max(1.0 - mu * mu, 0.0)), mu, 0.0);
		vec3 t = transmittance_to_space(origin, dir, 40);
		imageStore(work_img, pos, vec4(t, 1.0));
		return;
	}

	if (pc.mode > 2.5) {
		// Multi-scatter LUT: directional integral of single
		// scattering over 64 Fibonacci directions, geometric
		// series sum — MultiScatterLut::build in the CPU
		// reference, same directions and 12 march steps.
		float mu_sun = uv.x * 2.0 - 1.0;
		float alt = uv.y * (TOP_R - GROUND_R);
		vec3 origin = vec3(0.0, GROUND_R + alt, 0.0);
		vec3 sun_dir = vec3(sqrt(max(1.0 - mu_sun * mu_sun, 0.0)), mu_sun, 0.0);
		int n_dir = 64;
		float golden = PI * (3.0 - sqrt(5.0));
		vec3 l2 = vec3(0.0);
		vec3 f_ms = vec3(0.0);
		for (int i = 0; i < n_dir; i++) {
			float y = 1.0 - (float(i) + 0.5) / float(n_dir) * 2.0;
			float r = sqrt(max(1.0 - y * y, 0.0));
			float theta = golden * float(i);
			vec3 dir = vec3(r * cos(theta), y, r * sin(theta));
			vec3 throughput;
			vec3 radiance = march(origin, dir, sun_dir, 1e9, 12, false, throughput);
			l2 += radiance / float(n_dir);
			f_ms += (vec3(1.0) - throughput) * 0.9 / float(n_dir);
		}
		vec3 psi = l2 / (vec3(1.0) - clamp(f_ms, vec3(0.0), vec3(0.95)));
		imageStore(work_img, pos, vec4(psi, 1.0));
		return;
	}

	vec3 origin = vec3(0.0, GROUND_R + max(pc.camera_alt_km, 0.0), 0.0);

	if (pc.mode < 1.5) {
		// Sky-view LUT (32 steps, parity contract).
		vec3 dir = sky_view_dir(uv);
		vec3 throughput;
		vec3 radiance = march(origin, dir, pc.sun_dir, 1e9, 32, true, throughput);
		imageStore(work_img, pos, vec4(radiance, 1.0));
		return;
	}

	// Apply: aerial perspective on geometry, sky-view +
	// sun disc where depth marks sky (<= 0). March steps
	// from the push block (0 = parity default 16).
	// ndc.y is up-positive: uv.y = 0 is the top row, so the
	// top of frame must tilt toward cam_up, not away.
	vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
	int apply_steps = pc.apply_steps > 0.5
		? clamp(int(pc.apply_steps + 0.5), 1, 64) : 16;
	vec3 dir = normalize(pc.cam_forward
		+ pc.cam_right * (ndc.x * pc.aspect * pc.tan_half_fov)
		+ pc.cam_up * (ndc.y * pc.tan_half_fov));
	float depth_km = texelFetch(depth_tex, pos, 0).r;
	vec4 scene4 = texelFetch(color_tex, pos, 0);
	vec3 colour;
	float alpha = scene4.a;
	if (depth_km <= 0.0) {
		alpha = 1.0;
		colour = sample_sky_view(dir);
		// Sun disc (angular radius ~0.00465 rad), attenuated
		// by atmospheric transmittance toward the sun.
		if (dot(dir, pc.sun_dir) > cos(0.00465)) {
			colour += sample_transmittance(pc.camera_alt_km, pc.sun_dir.y)
				* pc.sun_intensity;
		}
	} else {
		vec3 throughput;
		vec3 inscatter = march(origin, dir, pc.sun_dir, depth_km,
			apply_steps, true, throughput);
		colour = scene4.rgb * throughput + inscatter;
	}
	imageStore(work_img, pos, vec4(colour, alpha));
}
