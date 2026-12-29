// TorkEngine deformation stamp — compute shader (own code).
// Godot RenderingDevice: compile as RDShaderFile (GLSL), bind the
// deformation image (RG32F: r = height offset, g = darkening) as a
// storage image, dispatch over the stamp bounding box.
// Same cosine falloff + clamping as the CPU reference in
// modules/tork_deform/src/field.rs.
#[compute]
#version 450

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(rg32f, binding = 0) uniform restrict image2D deform_image;

layout(push_constant, std430) uniform Params {
    vec2 center_texel;   // stamp centre in texels
    vec2 radius_texel;   // stamp radius in texels (x, z)
    float depth;         // signed height change at centre
    float darken;        // darkening at centre 0..1
    float max_depth;     // clamp
    float _pad;
    vec2 bbox_origin;    // texel of dispatch (0,0); the harness
                         // dispatches only the stamp bounding box
} params;

void main() {
    ivec2 texel = ivec2(params.bbox_origin) + ivec2(gl_GlobalInvocationID.xy);
    ivec2 size = imageSize(deform_image);
    if (texel.x >= size.x || texel.y >= size.y) {
        return;
    }
    vec2 d = (vec2(texel) - params.center_texel)
            / max(params.radius_texel, vec2(1e-4));
    float d2 = dot(d, d);
    if (d2 > 1.0) {
        return;
    }
    float fall = 0.5 + 0.5 * cos(sqrt(d2) * 3.14159265);
    vec4 v = imageLoad(deform_image, texel);
    v.r = clamp(v.r + params.depth * fall, -params.max_depth, params.max_depth);
    v.g = clamp(v.g + params.darken * fall, 0.0, 1.0);
    imageStore(deform_image, texel, v);
}
