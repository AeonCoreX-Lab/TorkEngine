// temporal_upscale.glsl — TorkEngine own temporal accumulation /
// reprojection compute shader (FSR-path core, not AMD FSR 3.1).
//
// This is the GPU implementation of the math contract in
// src/temporal/ (kernel.rs + accumulator.rs). Every function
// below mirrors its Rust counterpart formula-for-formula; the
// CPU reference is the specification and tests/temporal.rs pins
// the binding / push-constant contract between the two.
//
// Technique sources (ideas, not copied code): AMD FidelityFX
// FSR2 manual (reconstruct & dilate, depth clip, reproject &
// accumulate, Lanczos upsample, YCoCg box, reactive mask),
// Karis 2014 temporal supersampling, Salvi 2016 variance
// clipping, Akeley & Su 2006 depth separation.
//
// Dispatch: one invocation per output pixel,
//   groups = (ceil(output.x/8), ceil(output.y/8), 1).
// History surfaces ping-pong: bind last frame's history as
// bindings 5/6 and the other pair as 8/9, swap each frame.
// Binding 7 is the presentation output (exposure applied);
// binding 8 stores exposure-normalised colour + sample weight
// in alpha, binding 9 linear view depth.
//
// All bindings must be bound every dispatch, including the
// first frame (history contents are ignored until the
// HISTORY_VALID flag is set).
//
// Binding contract:
//   0 sampler2D u_color         render res, linear HDR.
//                               texelFetch only: filtering off.
//   1 sampler2D u_depth         render res, device depth [0,1]
//                               in .r. texelFetch only.
//   2 sampler2D u_motion        render res, motion vectors
//                               current -> previous in .rg,
//                               pre-motion_vector_scale units.
//   3 sampler2D u_reactive      render res, [0,1] in .r. When
//                               absent, bind any render-res
//                               texture and set reactive_scale
//                               = 0 (texelFetch coordinates are
//                               render-res, so a 1x1 dummy
//                               would be out of bounds).
//   4 sampler2D u_transparency  same contract as binding 3.
//   5 sampler2D u_history_color output res, rgb = normalised
//                               history, a = sample weight.
//                               MUST be linear-filtered,
//                               clamp-to-edge: bilinear
//                               reprojection reads through
//                               texture().
//   6 sampler2D u_history_depth output res, linear depth in .r.
//                               texelFetch only.
//   7 image2D   o_output        output res, rgba16f storage.
//   8 image2D   o_history_color output res, rgba16f storage
//                               (rgba32f if weight precision at
//                               the cap matters; keep 7/8/9
//                               formats consistent with the
//                               harness, shader is format-
//                               agnostic apart from qualifiers).
//   9 image2D   o_history_depth output res, r32f storage.
//
// Conventions match the CPU reference: pixel centres at integer
// coordinates, jitter moves scene content by +jitter render
// pixels in the colour buffer, motion vectors point current ->
// previous. Inputs must be finite; depth/masks in [0,1] (the CPU
// path validates and rejects, the GPU path trusts the renderer).
//
// Honest status: SPIR-V compilation and GPU execution are
// verified by the Godot RenderingDevice harness, not by this
// crate; see the crate README limit list.

#version 450

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(set = 0, binding = 0) uniform sampler2D u_color;
layout(set = 0, binding = 1) uniform sampler2D u_depth;
layout(set = 0, binding = 2) uniform sampler2D u_motion;
layout(set = 0, binding = 3) uniform sampler2D u_reactive;
layout(set = 0, binding = 4) uniform sampler2D u_transparency;
layout(set = 0, binding = 5) uniform sampler2D u_history_color;
layout(set = 0, binding = 6) uniform sampler2D u_history_depth;
layout(set = 0, binding = 7, rgba16f) uniform writeonly image2D o_output;
layout(set = 0, binding = 8, rgba16f) uniform writeonly image2D o_history_color;
layout(set = 0, binding = 9, r32f) uniform writeonly image2D o_history_depth;

// Mirrors TemporalPushConstants in src/temporal/mod.rs (96 B).
layout(push_constant) uniform Push {
    uvec2 input_size;
    uvec2 output_size;
    vec2 jitter;
    vec2 prev_jitter;
    vec2 motion_vector_scale;
    float reactive_scale;
    float transparency_scale;
    float exposure;
    float near_plane;
    float far_plane;
    float clamp_gamma;
    float max_history_samples;
    float depth_near_full_reject_ratio;
    float depth_near_start_ratio;
    float depth_far_start_ratio;
    float depth_far_full_reject_ratio;
    uint flags;
    uint pad0;
    uint pad1;
} pc;

const uint FLAG_RESET_HISTORY = 1u;
const uint FLAG_DEPTH_INVERTED = 2u;
const uint FLAG_DEPTH_INFINITE_FAR = 4u;
const uint FLAG_MOTION_VECTORS_INCLUDE_JITTER = 8u;
const uint FLAG_HISTORY_VALID = 16u;

float lanczos2(float x) {
    float ax = abs(x);
    if (ax >= 2.0) {
        return 0.0;
    }
    if (ax < 1e-6) {
        return 1.0;
    }
    float px = 3.141592653589793 * x;
    return (sin(px) / px) * (sin(px * 0.5) / (px * 0.5));
}

vec3 rgb_to_ycocg(vec3 c) {
    return vec3(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * (c.r - c.b),
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b);
}

vec3 ycocg_to_rgb(vec3 c) {
    return vec3(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

float linearize_depth(float device_depth) {
    float d = clamp(device_depth, 0.0, 1.0);
    bool inverted = (pc.flags & FLAG_DEPTH_INVERTED) != 0u;
    bool infinite_far = (pc.flags & FLAG_DEPTH_INFINITE_FAR) != 0u;
    float cap = infinite_far ? pc.near_plane * 1.0e6 : pc.far_plane;
    if (inverted && d >= 1.0) return pc.near_plane;
    if (!inverted && d <= 0.0) return pc.near_plane;
    if (inverted && d <= 0.0) return cap;
    if (!inverted && d >= 1.0) return cap;
    float z;
    if (inverted) {
        z = infinite_far
            ? pc.near_plane / max(d, 1e-6)
            : pc.near_plane * pc.far_plane
                / (pc.near_plane + d * (pc.far_plane - pc.near_plane));
    } else {
        z = infinite_far
            ? pc.near_plane / max(1.0 - d, 1e-6)
            : pc.near_plane * pc.far_plane
                / (pc.far_plane - d * (pc.far_plane - pc.near_plane));
    }
    return min(z, cap);
}

float depth_confidence(float current, float history) {
    if (!(current > 0.0 && history > 0.0)) {
        return 0.0;
    }
    float ratio = history / current;
    float near_factor = smoothstep(
        pc.depth_near_full_reject_ratio,
        pc.depth_near_start_ratio,
        ratio);
    float far_factor = 1.0 - smoothstep(
        pc.depth_far_start_ratio,
        pc.depth_far_full_reject_ratio,
        ratio);
    return min(near_factor, far_factor);
}

vec2 corrected_motion_vector(vec2 mv) {
    if ((pc.flags & FLAG_MOTION_VECTORS_INCLUDE_JITTER) != 0u) {
        return mv + pc.jitter - pc.prev_jitter;
    }
    return mv;
}

ivec2 clamp_texel(ivec2 p, uvec2 size) {
    return clamp(p, ivec2(0), ivec2(size) - ivec2(1));
}

vec3 upsample_lanczos(vec2 pos) {
    ivec2 base = ivec2(floor(pos)) - ivec2(1);
    float wx[4];
    float wy[4];
    float sum_x = 0.0;
    float sum_y = 0.0;
    for (int i = 0; i < 4; i++) {
        wx[i] = lanczos2(pos.x - float(base.x + i));
        wy[i] = lanczos2(pos.y - float(base.y + i));
        sum_x += wx[i];
        sum_y += wy[i];
    }
    float inv_norm = 1.0 / (sum_x * sum_y * pc.exposure);
    vec3 acc = vec3(0.0);
    for (int j = 0; j < 4; j++) {
        for (int i = 0; i < 4; i++) {
            ivec2 t = clamp_texel(base + ivec2(i, j), pc.input_size);
            vec3 c = texelFetch(u_color, t, 0).rgb;
            acc += c * (wx[i] * wy[j] * inv_norm);
        }
    }
    return max(acc, vec3(0.0));
}

struct DilatedSample {
    float depth;
    vec2 motion_vector;
    float reactive;
    float transparency;
};

DilatedSample dilated_sample(ivec2 centre) {
    bool inverted = (pc.flags & FLAG_DEPTH_INVERTED) != 0u;
    ivec2 c = clamp_texel(centre, pc.input_size);
    DilatedSample s;
    s.depth = texelFetch(u_depth, c, 0).r;
    s.motion_vector = texelFetch(u_motion, c, 0).rg;
    s.reactive = 0.0;
    s.transparency = 0.0;
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            ivec2 t = clamp_texel(centre + ivec2(dx, dy), pc.input_size);
            s.reactive = max(s.reactive, texelFetch(u_reactive, t, 0).r);
            s.transparency =
                max(s.transparency, texelFetch(u_transparency, t, 0).r);
            if (dx == 0 && dy == 0) {
                continue;
            }
            float d = texelFetch(u_depth, t, 0).r;
            bool nearer = inverted ? (d > s.depth) : (d < s.depth);
            if (nearer) {
                s.depth = d;
                s.motion_vector = texelFetch(u_motion, t, 0).rg;
            }
        }
    }
    return s;
}

void neighbourhood_box(ivec2 centre, out vec3 lo, out vec3 hi) {
    vec3 mean = vec3(0.0);
    vec3 mean_sq = vec3(0.0);
    vec3 box_min = vec3(1e30);
    vec3 box_max = vec3(-1e30);
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            ivec2 t = clamp_texel(centre + ivec2(dx, dy), pc.input_size);
            vec3 c = max(texelFetch(u_color, t, 0).rgb / pc.exposure, vec3(0.0));
            vec3 y = rgb_to_ycocg(c);
            mean += y;
            mean_sq += y * y;
            box_min = min(box_min, y);
            box_max = max(box_max, y);
        }
    }
    mean /= 9.0;
    mean_sq /= 9.0;
    vec3 var = max(mean_sq - mean * mean, vec3(0.0));
    vec3 extent = pc.clamp_gamma * sqrt(var) + vec3(1e-4) + 0.01 * abs(mean);
    lo = min(mean - extent, box_min);
    hi = max(mean + extent, box_max);
}

vec3 clamp_history(vec3 history, vec3 lo, vec3 hi, out float excess) {
    vec3 y = rgb_to_ycocg(history);
    vec3 clamped = clamp(y, lo, hi);
    vec3 d = y - clamped;
    vec3 extent = hi - lo;
    excess = sqrt(dot(d, d) / (dot(extent, extent) + 1e-12));
    return max(ycocg_to_rgb(clamped), vec3(0.0));
}

float sample_weight(vec2 jittered_pos) {
    vec2 d = jittered_pos - round(jittered_pos);
    return clamp(lanczos2(d.x) * lanczos2(d.y), 0.0, 1.0);
}

void main() {
    ivec2 out_px = ivec2(gl_GlobalInvocationID.xy);
    if (out_px.x >= int(pc.output_size.x)
        || out_px.y >= int(pc.output_size.y)) {
        return;
    }
    vec2 scale = vec2(pc.input_size) / vec2(pc.output_size);
    vec2 rp = (vec2(out_px) + 0.5) * scale - 0.5;
    vec2 sp = rp + pc.jitter;
    vec3 current = upsample_lanczos(sp);
    float kw = sample_weight(sp);
    ivec2 centre = ivec2(round(rp));
    DilatedSample dilated = dilated_sample(centre);
    float current_depth = linearize_depth(dilated.depth);
    float reactivity = clamp(
        dilated.reactive * pc.reactive_scale
            + dilated.transparency * pc.transparency_scale,
        0.0, 1.0);

    vec2 mv = corrected_motion_vector(
        dilated.motion_vector * pc.motion_vector_scale);
    vec2 hist_pos = vec2(out_px) + mv / scale;
    bool use_history = (pc.flags & FLAG_HISTORY_VALID) != 0u
        && (pc.flags & FLAG_RESET_HISTORY) == 0u
        && hist_pos.x >= 0.0
        && hist_pos.x <= float(pc.output_size.x - 1u)
        && hist_pos.y >= 0.0
        && hist_pos.y <= float(pc.output_size.y - 1u);

    vec3 result;
    float new_weight;
    if (use_history) {
        ivec2 hist_texel = clamp_texel(
            ivec2(round(hist_pos)), pc.output_size);
        vec2 hist_uv = (hist_pos + 0.5) / vec2(pc.output_size);
        vec3 hist_color = texture(u_history_color, hist_uv).rgb;
        float hist_weight = texelFetch(u_history_color, hist_texel, 0).a;
        float hist_depth = texelFetch(u_history_depth, hist_texel, 0).r;
        float hist_samples = min(hist_weight, pc.max_history_samples);
        float depth_conf = depth_confidence(current_depth, hist_depth);
        vec3 lo;
        vec3 hi;
        neighbourhood_box(centre, lo, hi);
        float excess;
        vec3 clamped = clamp_history(hist_color, lo, hi, excess);
        float confidence = depth_conf * (1.0 - reactivity) / (1.0 + excess);
        float alpha = kw / (hist_samples * confidence + kw);
        result = max(mix(clamped, current, alpha), vec3(0.0));
        new_weight = min(
            hist_samples * confidence + kw, pc.max_history_samples);
    } else {
        result = current;
        new_weight = kw;
    }

    imageStore(o_output, out_px, vec4(result * pc.exposure, 1.0));
    imageStore(o_history_color, out_px, vec4(result, new_weight));
    imageStore(o_history_depth, out_px, vec4(current_depth, 0.0, 0.0, 0.0));
}
