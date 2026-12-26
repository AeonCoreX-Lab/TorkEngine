/* tork_basis.h — C ABI for the TorkEngine <-> Basis Universal
 * bridge. Implemented by native/tork_basis_bridge.cpp against
 * the upstream Basis Universal pure C API (bu_ and bt_ in
 * encoder/basisu_wasm_api.h and basisu_wasm_transcoder_api.h;
 * Binomial LLC, Apache-2.0; pin in the crate README). Without
 * the `basis-ffi` feature nothing is linked and Rust entry
 * points return a typed CodecQueued error — no silent fallback.
 * Output buffers are malloc'd by the bridge and released with
 * tork_basis_free. */
#ifndef TORK_BASIS_H
#define TORK_BASIS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Transcoder target formats (basist::transcoder_texture_format
 * values, verified against the pinned header). */
typedef enum tork_basis_target {
    TORK_BASIS_TF_ETC2_RGBA = 1,
    TORK_BASIS_TF_BC1_RGB = 2,
    TORK_BASIS_TF_BC3_RGBA = 3,
    TORK_BASIS_TF_BC7_RGBA = 6,
    TORK_BASIS_TF_ASTC_LDR_4X4_RGBA = 10,
    TORK_BASIS_TF_RGBA32 = 13
} tork_basis_target;

/* Encode RGBA8 pixels into a KTX2 file (ETC1S when uastc==0,
 * UASTC LDR 4x4 otherwise). On success returns 0 and sets
 * *out/*out_len to a malloc'd buffer. */
int32_t tork_basis_encode_rgba8(const uint8_t *pixels, uint32_t width,
                                uint32_t height, int32_t uastc,
                                int32_t srgb, int32_t generate_mips,
                                uint8_t **out, size_t *out_len);

/* Transcode one mip level of a KTX2/Basis file in memory into
 * the target GPU format. On success returns 0 and sets
 * *out/*out_len to a malloc'd buffer. */
int32_t tork_basis_transcode_level(const uint8_t *ktx2, size_t ktx2_len,
                                   uint32_t level, int32_t target,
                                   uint8_t **out, size_t *out_len);

/* Upstream codec version (bu_get_version). */
uint32_t tork_basis_version(void);

void tork_basis_free(uint8_t *ptr);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* TORK_BASIS_H */
