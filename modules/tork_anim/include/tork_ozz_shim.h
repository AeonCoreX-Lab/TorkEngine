/* tork_ozz_shim.h — C ABI over ozz-animation for TorkEngine.
 *
 * ozz-animation (0.17.0, commit
 * 744eb9d99f606eda849acb0b1204f7a3dc20bca1, MIT) is a C++17
 * library with no C API, so TorkEngine owns this thin shim
 * (shim/tork_ozz_shim.cc, our code) and Rust binds to it.
 * Every entry point is batched: one crossing per animation
 * batch, never per joint or per character.
 *
 * Matrices are column-major float[16], translation in [12..14],
 * matching tork_anim::Transform::to_matrix.
 */
#ifndef TORK_OZZ_SHIM_H
#define TORK_OZZ_SHIM_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TorkOzzAsset TorkOzzAsset;

/* Load an ozz skeleton archive (.ozz from gltf2ozz/skeleton
 * tooling, FBX pipeline off) and optionally one animation
 * archive (anim_path may be NULL for rest-pose/IK-only use).
 * Returns 0 on success, non-zero on failure; *out is set only
 * on success. */
int tork_ozz_load(const char* skeleton_path, const char* anim_path,
                  TorkOzzAsset** out);

void tork_ozz_destroy(TorkOzzAsset* asset);

int32_t tork_ozz_joint_count(const TorkOzzAsset* asset);
/* Animation duration in seconds, 0 if no animation loaded. */
float tork_ozz_duration(const TorkOzzAsset* asset);

/* Sample `count` instances in one crossing.
 * ratios[i]        : time ratio in [0,1] for instance i
 * blend_ratios     : optional second-clip ratios (may be NULL);
 *                    the same animation is sampled twice and
 *                    blended — use for phase-offset blending.
 *                    For two different clips, load two assets and
 *                    blend matrices/poses on the Rust side, or
 *                    extend this shim; documented limit.
 * blend_weights[i] : weight of the second sample (NULL = 0)
 * out_matrices     : count * joint_count * 16 floats, model space
 * Returns 0 on success. */
int tork_ozz_sample_batch(TorkOzzAsset* asset, const float* ratios,
                          const float* blend_ratios,
                          const float* blend_weights, int32_t count,
                          float* out_matrices);

/* Two-bone IK for `count` chains in one crossing.
 * start/mid/end_matrices : count * 16 floats each, model space
 * targets/poles          : count * 3 floats each, model space
 * weights/softens/twists : count floats each (any may be NULL
 *                          for defaults 1/1/0)
 * out_corrections        : count * 8 floats: start correction
 *                          quaternion (xyzw), then mid correction.
 *                          Apply as model-space rotation
 *                          corrections to the two joints.
 * Returns 0 on success. */
int tork_ozz_ik_two_bone_batch(const float* start_matrices,
                               const float* mid_matrices,
                               const float* end_matrices,
                               const float* targets, const float* poles,
                               const float* weights, const float* softens,
                               const float* twists, int32_t count,
                               float* out_corrections);

#ifdef __cplusplus
}
#endif

#endif /* TORK_OZZ_SHIM_H */
