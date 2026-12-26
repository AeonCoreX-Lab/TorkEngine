// tork_ozz_shim.cc — TorkEngine's own C-ABI shim over the
// ozz-animation runtime (0.17.0, MIT; see README for the pin).
// Compiled by build.rs only when the `ozz` cargo feature is on.
// No ozz code is copied here; this calls its public runtime jobs
// (SamplingJob, BlendingJob, LocalToModelJob, IKTwoBoneJob).

#include "tork_ozz_shim.h"

#include <cstring>
#include <memory>
#include <vector>

#include "ozz/animation/runtime/animation.h"
#include "ozz/animation/runtime/blending_job.h"
#include "ozz/animation/runtime/ik_two_bone_job.h"
#include "ozz/animation/runtime/local_to_model_job.h"
#include "ozz/animation/runtime/sampling_job.h"
#include "ozz/animation/runtime/skeleton.h"
#include "ozz/base/io/archive.h"
#include "ozz/base/io/stream.h"
#include "ozz/base/maths/simd_quaternion.h"
#include "ozz/base/maths/soa_transform.h"

struct TorkOzzAsset {
  ozz::animation::Skeleton skeleton;
  ozz::animation::Animation animation;
  bool has_animation = false;
  ozz::animation::SamplingJob::Context context;
  // Scratch reused across batches (sized on load).
  std::vector<ozz::math::SoaTransform> local_a;
  std::vector<ozz::math::SoaTransform> local_b;
  std::vector<ozz::math::SoaTransform> local;
  std::vector<ozz::math::Float4x4> model;
};

namespace {

template <typename T>
bool LoadArchive(const char* path, T* out) {
  ozz::io::File file(path, "rb");
  if (!file.opened()) {
    return false;
  }
  ozz::io::IArchive archive(&file);
  if (!archive.TestTag<T>()) {
    return false;
  }
  archive >> *out;
  return true;
}

void StoreMatrix(const ozz::math::Float4x4& m, float* out) {
  for (int c = 0; c < 4; ++c) {
    ozz::math::StorePtrU(m.cols[c], out + c * 4);
  }
}

ozz::math::Float4x4 LoadMatrix(const float* in) {
  ozz::math::Float4x4 m;
  for (int c = 0; c < 4; ++c) {
    m.cols[c] = ozz::math::simd_float4::LoadPtrU(in + c * 4);
  }
  return m;
}

template <typename T>
ozz::span<T> MakeSpan(std::vector<std::remove_const_t<T>>& v) {
  return ozz::span<T>(v.data(), v.size());
}

}  // namespace

extern "C" {

int tork_ozz_load(const char* skeleton_path, const char* anim_path,
                  TorkOzzAsset** out) {
  if (!skeleton_path || !out) {
    return 1;
  }
  *out = nullptr;
  auto asset = std::make_unique<TorkOzzAsset>();
  if (!LoadArchive(skeleton_path, &asset->skeleton)) {
    return 2;
  }
  if (anim_path) {
    if (!LoadArchive(anim_path, &asset->animation)) {
      return 3;
    }
    asset->has_animation = true;
    asset->context.Resize(asset->animation.num_tracks());
  }
  const int soa = asset->skeleton.num_soa_joints();
  asset->local_a.resize(soa);
  asset->local_b.resize(soa);
  asset->local.resize(soa);
  asset->model.resize(asset->skeleton.num_joints());
  *out = asset.release();
  return 0;
}

void tork_ozz_destroy(TorkOzzAsset* asset) { delete asset; }

int32_t tork_ozz_joint_count(const TorkOzzAsset* asset) {
  return asset ? asset->skeleton.num_joints() : 0;
}

float tork_ozz_duration(const TorkOzzAsset* asset) {
  return (asset && asset->has_animation) ? asset->animation.duration() : 0.f;
}

int tork_ozz_sample_batch(TorkOzzAsset* asset, const float* ratios,
                          const float* blend_ratios,
                          const float* blend_weights, int32_t count,
                          float* out_matrices) {
  if (!asset || !ratios || !out_matrices || count < 0) {
    return 1;
  }
  const int joints = asset->skeleton.num_joints();
  for (int32_t i = 0; i < count; ++i) {
    // Sample A (or rest pose when no animation is loaded).
    if (asset->has_animation) {
      ozz::animation::SamplingJob job;
      job.animation = &asset->animation;
      job.context = &asset->context;
      job.ratio = ratios[i];
      job.output = MakeSpan<ozz::math::SoaTransform>(asset->local_a);
      if (!job.Run()) {
        return 2;
      }
    } else {
      std::memcpy(asset->local_a.data(),
                  asset->skeleton.joint_rest_poses().data(),
                  asset->local_a.size() * sizeof(ozz::math::SoaTransform));
    }

    const float blend_w = blend_weights ? blend_weights[i] : 0.f;
    if (blend_ratios && blend_w > 0.f && asset->has_animation) {
      ozz::animation::SamplingJob job_b;
      job_b.animation = &asset->animation;
      job_b.context = &asset->context;
      job_b.ratio = blend_ratios[i];
      job_b.output = MakeSpan<ozz::math::SoaTransform>(asset->local_b);
      if (!job_b.Run()) {
        return 2;
      }
      ozz::animation::BlendingJob::Layer layers[2];
      layers[0].weight = 1.f - blend_w;
      layers[0].transform =
          MakeSpan<const ozz::math::SoaTransform>(asset->local_a);
      layers[1].weight = blend_w;
      layers[1].transform =
          MakeSpan<const ozz::math::SoaTransform>(asset->local_b);
      ozz::animation::BlendingJob blend;
      blend.threshold = 0.1f;
      blend.layers = ozz::span<const ozz::animation::BlendingJob::Layer>(
          layers, 2);
      blend.rest_pose = asset->skeleton.joint_rest_poses();
      blend.output = MakeSpan<ozz::math::SoaTransform>(asset->local);
      if (!blend.Run()) {
        return 3;
      }
    } else {
      asset->local = asset->local_a;
    }

    ozz::animation::LocalToModelJob l2m;
    l2m.skeleton = &asset->skeleton;
    l2m.input = MakeSpan<const ozz::math::SoaTransform>(asset->local);
    l2m.output = MakeSpan<ozz::math::Float4x4>(asset->model);
    if (!l2m.Run()) {
      return 4;
    }
    float* dst = out_matrices + static_cast<size_t>(i) * joints * 16;
    for (int j = 0; j < joints; ++j) {
      StoreMatrix(asset->model[j], dst + j * 16);
    }
  }
  return 0;
}

int tork_ozz_ik_two_bone_batch(const float* start_matrices,
                               const float* mid_matrices,
                               const float* end_matrices,
                               const float* targets, const float* poles,
                               const float* weights, const float* softens,
                               const float* twists, int32_t count,
                               float* out_corrections) {
  if (!start_matrices || !mid_matrices || !end_matrices || !targets ||
      !poles || !out_corrections || count < 0) {
    return 1;
  }
  for (int32_t i = 0; i < count; ++i) {
    ozz::math::Float4x4 start = LoadMatrix(start_matrices + i * 16);
    ozz::math::Float4x4 mid = LoadMatrix(mid_matrices + i * 16);
    ozz::math::Float4x4 end = LoadMatrix(end_matrices + i * 16);
    ozz::math::SimdQuaternion start_correction;
    ozz::math::SimdQuaternion mid_correction;

    ozz::animation::IKTwoBoneJob job;
    // 3-float stride: load component-wise, never a 4-float read
    // past the caller's array.
    job.target = ozz::math::simd_float4::Load(
        targets[i * 3], targets[i * 3 + 1], targets[i * 3 + 2], 0.f);
    job.pole_vector = ozz::math::simd_float4::Load(
        poles[i * 3], poles[i * 3 + 1], poles[i * 3 + 2], 0.f);
    job.weight = weights ? weights[i] : 1.f;
    job.soften = softens ? softens[i] : 1.f;
    job.twist_angle = twists ? twists[i] : 0.f;
    job.start_joint = &start;
    job.mid_joint = &mid;
    job.end_joint = &end;
    job.start_joint_correction = &start_correction;
    job.mid_joint_correction = &mid_correction;
    if (!job.Run()) {
      return 2;
    }
    float* dst = out_corrections + i * 8;
    ozz::math::StorePtrU(start_correction.xyzw, dst);
    ozz::math::StorePtrU(mid_correction.xyzw, dst + 4);
  }
  return 0;
}

}  // extern "C"
