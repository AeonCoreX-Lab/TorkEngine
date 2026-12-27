// TorkEngine Linux stub for one FidelityFX Vulkan-backend
// symbol (own code).
//
// ffx_vk.cpp unconditionally references
// ffxSetFrameGenerationConfigToSwapchainVK from its interface
// table, but the upstream implementation lives in
// FrameInterpolationSwapchainVK.cpp, whose helpers include
// <Windows.h>/<synchapi.h> unguarded — that part of the pinned
// SDK v1.1.4 backend is Windows-only. TorkEngine uses the
// FSR 3.1 upscaler only (no frame generation, no FI swapchain),
// so on Linux this entry point is an explicit error, never a
// silent success. If frame generation is ever adopted, this
// file is replaced by a real implementation.

#include <FidelityFX/host/backends/vk/ffx_vk.h>

extern "C" FfxErrorCode ffxSetFrameGenerationConfigToSwapchainVK(
    FfxFrameGenerationConfig const* /*config*/) {
    return FFX_ERROR_INVALID_ARGUMENT;
}
