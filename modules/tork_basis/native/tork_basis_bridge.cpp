// TorkEngine bridge to upstream Basis Universal (pinned tag in
// build.rs / README; Apache-2.0, Binomial LLC). Original code
// written against the upstream pure C API (bu_*/bt_*); no
// upstream code is copied into this repository. The encoder
// and transcoder static libraries are built from the pinned
// source; a NOTICE must ship with binaries that link them.

#include "tork_basis.h"

// Upstream pure C API headers (paths relative to the pinned
// source root, which build.rs puts on the include path).
#include "encoder/basisu_wasm_api.h"
#include "encoder/basisu_wasm_transcoder_api.h"

#include <cstdlib>
#include <cstring>
#include <mutex>

namespace {

std::once_flag g_init_once;
void ensure_initialized() {
    std::call_once(g_init_once, [] {
        bu_init();
        bt_init();
        bu_enable_debug_printf(0);
    });
}

uint8_t* copy_out(const void* data, size_t len, size_t* out_len) {
    auto* buf = static_cast<uint8_t*>(std::malloc(len));
    if (!buf) return nullptr;
    std::memcpy(buf, data, len);
    *out_len = len;
    return buf;
}

}  // namespace

extern "C" {

int32_t tork_basis_encode_rgba8(const uint8_t* pixels, uint32_t width,
                                uint32_t height, int32_t uastc,
                                int32_t srgb, int32_t generate_mips,
                                uint8_t** out, size_t* out_len) {
    if (!pixels || !out || !out_len || width == 0 || height == 0) return -1;
    *out = nullptr;
    *out_len = 0;
    ensure_initialized();

    const uint64_t comp_params = bu_new_comp_params();
    if (!comp_params) return -2;
    const size_t img_bytes = static_cast<size_t>(width) * height * 4;
    const uint64_t img_ofs = bu_alloc(static_cast<uint32_t>(img_bytes));
    if (!img_ofs) {
        bu_delete_comp_params(comp_params);
        return -3;
    }
    std::memcpy(reinterpret_cast<void*>(img_ofs), pixels, img_bytes);
    const bool set_ok = bu_comp_params_set_image_rgba32(
        comp_params, 0, img_ofs, width, height, width * 4);
    bu_free(img_ofs);
    if (!set_ok) {
        bu_delete_comp_params(comp_params);
        return -4;
    }

    uint32_t flags = BU_COMP_FLAGS_KTX2_OUTPUT;
    if (srgb) flags |= BU_COMP_FLAGS_SRGB;
    if (generate_mips) flags |= BU_COMP_FLAGS_GEN_MIPS_CLAMP;
    const uint32_t format = uastc ? BTF_UASTC_LDR_4X4 : BTF_ETC1S;
    // Quality/effort: ETC1S quality 128 (mid), UASTC effort is
    // the meaningful knob; both are cook-time choices a project
    // can revisit, not correctness parameters.
    const uint32_t quality = uastc ? 100 : 128;
    const uint32_t effort = 2;
    if (!bu_compress_texture(comp_params, format, quality, effort, flags, 0.0f)) {
        bu_delete_comp_params(comp_params);
        return -5;
    }
    const uint64_t comp_size = bu_comp_params_get_comp_data_size(comp_params);
    const uint64_t comp_ofs = bu_comp_params_get_comp_data_ofs(comp_params);
    if (!comp_size || !comp_ofs) {
        bu_delete_comp_params(comp_params);
        return -6;
    }
    *out = copy_out(reinterpret_cast<const void*>(comp_ofs),
                    static_cast<size_t>(comp_size), out_len);
    bu_delete_comp_params(comp_params);
    return *out ? 0 : -7;
}

int32_t tork_basis_transcode_level(const uint8_t* ktx2, size_t ktx2_len,
                                   uint32_t level, int32_t target,
                                   uint8_t** out, size_t* out_len) {
    if (!ktx2 || !out || !out_len || ktx2_len == 0) return -1;
    *out = nullptr;
    *out_len = 0;
    ensure_initialized();

    const uint64_t data_ofs = bt_alloc(static_cast<uint32_t>(ktx2_len));
    if (!data_ofs) return -2;
    std::memcpy(reinterpret_cast<void*>(data_ofs), ktx2, ktx2_len);
    const uint64_t handle =
        bt_ktx2_open(data_ofs, static_cast<uint32_t>(ktx2_len));
    if (!handle) {
        bt_free(data_ofs);
        return -3;
    }
    int32_t rc = 0;
    uint64_t state = 0;
    do {
        if (!bt_ktx2_start_transcoding(handle)) { rc = -4; break; }
        if (level >= bt_ktx2_get_levels(handle)) { rc = -5; break; }
        const uint32_t orig_w =
            bt_ktx2_get_level_orig_width(handle, level, 0, 0);
        const uint32_t orig_h =
            bt_ktx2_get_level_orig_height(handle, level, 0, 0);
        const uint32_t buf_size = bt_basis_compute_transcoded_image_size_in_bytes(
            static_cast<uint32_t>(target), orig_w, orig_h);
        if (!buf_size) { rc = -6; break; }
        const uint64_t buf_ofs = bt_alloc(buf_size);
        if (!buf_ofs) { rc = -7; break; }
        state = bt_ktx2_create_transcode_state();
        // The API wants blocks or pixels, not bytes.
        const uint32_t bytes_per_unit =
            target == TORK_BASIS_TF_RGBA32 ? 4
            : target == TORK_BASIS_TF_BC1_RGB ? 8 : 16;
        const uint32_t blocks_or_pixels = buf_size / bytes_per_unit;
        const bool ok = bt_ktx2_transcode_image_level(
            handle, level, 0, 0, buf_ofs, blocks_or_pixels,
            static_cast<uint32_t>(target), 0, 0, 0, -1, -1, state);
        if (!ok) {
            bt_free(buf_ofs);
            rc = -8;
            break;
        }
        *out = copy_out(reinterpret_cast<const void*>(buf_ofs), buf_size,
                        out_len);
        bt_free(buf_ofs);
        if (!*out) rc = -9;
    } while (false);
    if (state) bt_ktx2_destroy_transcode_state(state);
    bt_ktx2_close(handle);
    bt_free(data_ofs);
    return rc;
}

uint32_t tork_basis_version(void) {
    ensure_initialized();
    return bu_get_version();
}

void tork_basis_free(uint8_t* ptr) { std::free(ptr); }

}  // extern "C"
