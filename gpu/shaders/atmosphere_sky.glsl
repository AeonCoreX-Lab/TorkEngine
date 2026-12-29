#[compute]
#version 450

// TorkEngine Hillaire-style atmosphere (own implementation of
// Hillaire, EGSR 2020 — see modules/tork_postfx/src/atmosphere.rs
// for the CPU reference this shader mirrors).
//
// One shader, three modes selected by push constant:
//   mode 0: build the transmittance LUT (x = zenith cosine,
//           y = altitude fraction) into work_img.
//   mode 1: build the sky-view LUT for the current camera
//           altitude + sun direction, sampling the
//           transmittance LUT (color_tex) and a multiple-
//           scattering factor passed as a push constant
//           (the CPU reference computes the full MS LUT; the
//           shader path uses its camera-altitude value).
//   mode 2: apply aerial perspective + sky to a frame:
//           color_tex = scene colour, depth_tex = linear
//           depth in km in .r (0 = sky), gi_tex = sky-view
//           LUT; writes work_img. Sun disc is composited
//           here from a transmittance fetch, not stored in
//           the sky-view LUT (Hillaire §5.3).
//
// Units: km. Earth parameters match AtmosphereParams::default.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform texture2D color_tex;
layout(set = 0, binding = 1) uniform texture2D gi_tex;
layout(set = 0, binding = 2) uniform texture2D depth_tex;
layout(set = 0, binding = 3, rgba16f) uniform restrict writeonly image2D work_img;

layout(push_constant, std430) uniform PushConstants {
	vec2 size;            // output size in texels
	float mode;           // 0 transmittance, 1 sky-view, 2 apply
	float camera_alt_km;
	vec3 sun_dir;         // normalised, y-up
	float sun_intensity;
	vec3 multi_scatter;   // MS factor at camera altitude
	float _pad0;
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

vec3 sample_transmittance(float alt_km, float mu) {
	ivec2 tex_size = textureSize(color_tex, 0);
	vec2 uv = vec2((clamp(mu, -1.0, 1.0) + 1.0) * 0.5,
		clamp(alt_km / (TOP_R - GROUND_R), 0.0, 1.0));
	ivec2 pos = clamp(ivec2(uv * vec2(tex_size)), ivec2(0), tex_size - 1);
	return texelFetch(color_tex, pos, 0).rgb;
}

float rayleigh_phase(float cos_theta) {
	return 3.0 / (16.0 * PI) * (1.0 + cos_theta * cos_theta);
}

float mie_phase(float cos_theta) {
	float g2 = MIE_G * MIE_G;
	float denom = max(1.0 + g2 - 2.0 * MIE_G * cos_theta, 1e-6);
	return (1.0 - g2) / (4.0 * PI * denom * sqrt(denom));
}

// March single scattering (+ MS factor) from origin along dir
// for at most max_dist km. Returns radiance; transmittance
// is returned through the inout parameter.
vec3 march(vec3 origin, vec3 dir, float max_dist, int steps, inout vec3 throughput) {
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
	float cos_theta = clamp(dot(dir, pc.sun_dir), -1.0, 1.0);
	float phase_r = rayleigh_phase(cos_theta);
	float phase_m = mie_phase(cos_theta);
	vec3 radiance = vec3(0.0);
	for (int i = 0; i < steps; i++) {
		vec3 p = origin + dir * ((float(i) + 0.5) * dt);
		float r = length(p);
		float alt = r - GROUND_R;
		vec3 up = p / r;
		vec3 sun_t = sample_transmittance(alt, dot(up, pc.sun_dir));
		float dens_r = exp(-max(alt, 0.0) / 8.0);
		float dens_m = exp(-max(alt, 0.0) / 1.2);
		vec3 ext = extinction(alt);
		vec3 seg_t = exp(-ext * dt);
		vec3 scat_r = RAYLEIGH * dens_r;
		vec3 scat_m = vec3(MIE_SCAT * dens_m);
		vec3 single = (scat_r * phase_r + scat_m * phase_m) * sun_t * pc.sun_intensity;
		vec3 multi = (scat_r + scat_m) * pc.multi_scatter;
		vec3 integral = mix(vec3(dt), (vec3(1.0) - seg_t) / max(ext, vec3(1e-9)),
			step(vec3(1e-9), ext));
		radiance += throughput * (single + multi) * integral;
		throughput *= seg_t;
	}
	if (hit_ground) {
		vec3 p = origin + dir * t_max;
		vec3 up = normalize(p);
		float n_dot_l = max(dot(up, pc.sun_dir), 0.0);
		vec3 sun_t = sample_transmittance(0.0, dot(up, pc.sun_dir));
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
	float azimuth = atan(dir.x, dir.z);
	if (azimuth < 0.0) azimuth += 2.0 * PI;
	return vec2(azimuth / (2.0 * PI), 0.5 + 0.5 * s);
}

void main() {
	ivec2 pos = ivec2(gl_GlobalInvocationID.xy);
	if (pos.x >= int(pc.size.x) || pos.y >= int(pc.size.y)) return;
	vec2 uv = (vec2(pos) + 0.5) / pc.size;

	if (pc.mode < 0.5) {
		// Transmittance LUT.
		float mu = uv.x * 2.0 - 1.0;
		float alt = uv.y * (TOP_R - GROUND_R);
		vec3 origin = vec3(0.0, GROUND_R + alt, 0.0);
		vec3 dir = vec3(sqrt(max(1.0 - mu * mu, 0.0)), mu, 0.0);
		vec3 t = transmittance_to_space(origin, dir, 40);
		imageStore(work_img, pos, vec4(t, 1.0));
		return;
	}

	vec3 origin = vec3(0.0, GROUND_R + max(pc.camera_alt_km, 0.0), 0.0);

	if (pc.mode < 1.5) {
		// Sky-view LUT.
		vec3 dir = sky_view_dir(uv);
		vec3 throughput;
		vec3 radiance = march(origin, dir, 1e9, 32, throughput);
		imageStore(work_img, pos, vec4(radiance, 1.0));
		return;
	}

	// Apply: aerial perspective on geometry, sky-view +
	// sun disc where depth marks sky (<= 0).
	vec2 ndc = uv * 2.0 - 1.0;
	vec3 dir = normalize(pc.cam_forward
		+ pc.cam_right * (ndc.x * pc.aspect * pc.tan_half_fov)
		+ pc.cam_up * (ndc.y * pc.tan_half_fov));
	float depth_km = texelFetch(depth_tex, pos, 0).r;
	vec3 colour;
	if (depth_km <= 0.0) {
		ivec2 sky_size = textureSize(gi_tex, 0);
		ivec2 sky_pos = clamp(ivec2(sky_view_uv(dir) * vec2(sky_size)),
			ivec2(0), sky_size - 1);
		colour = texelFetch(gi_tex, sky_pos, 0).rgb;
		// Sun disc (angular radius ~0.00465 rad), attenuated
		// by atmospheric transmittance toward the sun.
		if (dot(dir, pc.sun_dir) > cos(0.00465)) {
			colour += sample_transmittance(pc.camera_alt_km, pc.sun_dir.y)
				* pc.sun_intensity;
		}
	} else {
		vec3 throughput;
		vec3 inscatter = march(origin, dir, depth_km, 16, throughput);
		vec3 scene = texelFetch(color_tex, pos, 0).rgb;
		colour = scene * throughput + inscatter;
	}
	imageStore(work_img, pos, vec4(colour, 1.0));
}
