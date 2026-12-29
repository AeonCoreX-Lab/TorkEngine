shader_type spatial;
// TorkEngine far-impostor billboard (own implementation).
// One instanced quad per impostor object, submitted by
// tork_impostor_submit.gd (MultiMesh) from the LOD cut in
// tork_crowdvat::impostor_submit. The instance transform
// already carries the spherical billboard basis (right/up/
// toward-camera scaled by diameter), so this shader only
// samples the baked octahedral atlas tile the submission
// selected: INSTANCE_CUSTOM is the tile UV rect, COLOR.rgb
// is tint and COLOR.a the hysteresis crossfade factor.
//
// Alpha is cutout (scissor), not blended: far scenery sorts
// front-to-back for early-z and never pays transparency
// sorting. Crossfade is stochastic (hash discard), the
// standard way to blend a cutout transition without sorting.
// Lighting is not baked: the normal/depth atlas channel
// re-lights the billboard under scene lights; depth is
// available for parallax work and currently only validated
// as present by the bake contract.

render_mode cull_disabled;

uniform sampler2D albedo_texture : source_color, filter_linear_mipmap;
uniform sampler2D normal_depth_texture : filter_linear_mipmap;
uniform float alpha_threshold : hint_range(0.0, 1.0) = 0.5;
uniform float roughness : hint_range(0.0, 1.0) = 0.9;

varying vec2 atlas_uv;
varying vec3 tint;
varying float crossfade;

void vertex() {
	atlas_uv = mix(INSTANCE_CUSTOM.xy, INSTANCE_CUSTOM.zw, UV);
	tint = COLOR.rgb;
	crossfade = COLOR.a;
}

float hash12(vec2 p) {
	vec3 p3 = fract(vec3(p.xyx) * 0.1031);
	p3 += dot(p3, p3.yzx + 33.33);
	return fract((p3.x + p3.y) * p3.z);
}

void fragment() {
	vec4 albedo = texture(albedo_texture, atlas_uv);
	if (albedo.a < alpha_threshold) {
		discard;
	}
	if (crossfade < 0.999
			&& hash12(FRAGCOORD.xy) > crossfade) {
		discard;
	}
	vec4 normal_depth = texture(normal_depth_texture, atlas_uv);
	vec3 world_normal = normalize(normal_depth.rgb * 2.0 - 1.0);
	ALBEDO = albedo.rgb * tint;
	NORMAL = normalize((VIEW_MATRIX
			* vec4(world_normal, 0.0)).xyz);
	ROUGHNESS = roughness;
	SPECULAR = 0.25;
}
