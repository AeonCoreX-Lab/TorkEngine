// TorkEngine FSR 3.1 temporal dispatch test (own code).
//
// Creates a real Vulkan device (CI runs this on Mesa lavapipe, a
// CPU Vulkan implementation — that proves the SDK context
// creation, pipeline creation from TorkEngine-generated shader
// blobs, temporal dispatch and output readback end to end; it is
// NOT a real-GPU visual or performance proof), builds the
// FidelityFX interface through ffxGetInterfaceVK, creates an
// FSR 3.1 upscaler context, dispatches two frames
// (320x180 -> 480x270, Quality ratio) from a constant-colour
// input with zero motion vectors, and verifies the readback is
// that colour. Prints FSR_DISPATCH_OK on success.
//
// Built by .github/workflows/native-fsr.yml against the pinned
// FidelityFX SDK v1.1.4 source (MIT) with -fshort-wchar, matching
// the SDK's designed wide-char ABI (see crate README).

#include <vulkan/vulkan.h>
#include <FidelityFX/host/ffx_fsr3upscaler.h>
#include <FidelityFX/host/backends/vk/ffx_vk.h>

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

namespace {

[[noreturn]] void fail(const char* what, long long code) {
    std::fprintf(stderr, "FSR_DISPATCH_FAIL %s (%lld)\n", what, code);
    std::exit(1);
}

void checkVk(VkResult result, const char* what) {
    if (result != VK_SUCCESS) fail(what, (long long)result);
}

void checkFfx(FfxErrorCode result, const char* what) {
    if (result != FFX_OK) fail(what, (long long)result);
}

uint16_t floatToHalf(float value) {
    uint32_t bits;
    std::memcpy(&bits, &value, 4);
    uint32_t sign = (bits >> 16) & 0x8000u;
    int exponent = int((bits >> 23) & 0xFFu) - 112;
    uint32_t mantissa = bits & 0x7FFFFFu;
    if (exponent >= 31) return uint16_t(sign | 0x7C00u);
    if (exponent <= 0) return uint16_t(sign);
    return uint16_t(sign | (uint32_t(exponent) << 10) | (mantissa >> 13));
}

float halfToFloat(uint16_t half) {
    uint32_t sign = uint32_t(half & 0x8000u) << 16;
    uint32_t exponent = (half >> 10) & 0x1Fu;
    uint32_t mantissa = half & 0x3FFu;
    uint32_t bits;
    if (exponent == 0) {
        bits = sign;
    } else if (exponent == 31) {
        bits = sign | 0x7F800000u | (mantissa << 13);
    } else {
        bits = sign | ((exponent + 112) << 23) | (mantissa << 13);
    }
    float value;
    std::memcpy(&value, &bits, 4);
    return value;
}

struct Image {
    VkImage image = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
    VkImageCreateInfo info{};
};

uint32_t memoryType(VkPhysicalDevice physical, uint32_t typeBits,
                    VkMemoryPropertyFlags wanted) {
    VkPhysicalDeviceMemoryProperties props;
    vkGetPhysicalDeviceMemoryProperties(physical, &props);
    for (uint32_t i = 0; i < props.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) &&
            (props.memoryTypes[i].propertyFlags & wanted) == wanted) {
            return i;
        }
    }
    fail("no suitable memory type", (long long)wanted);
}

Image createImage(VkDevice device, VkPhysicalDevice physical, uint32_t width,
                  uint32_t height, VkFormat format, VkImageUsageFlags usage) {
    Image result;
    result.info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    result.info.imageType = VK_IMAGE_TYPE_2D;
    result.info.format = format;
    result.info.extent = {width, height, 1};
    result.info.mipLevels = 1;
    result.info.arrayLayers = 1;
    result.info.samples = VK_SAMPLE_COUNT_1_BIT;
    result.info.tiling = VK_IMAGE_TILING_OPTIMAL;
    result.info.usage = usage;
    result.info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    result.info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    checkVk(vkCreateImage(device, &result.info, nullptr, &result.image),
            "vkCreateImage");
    VkMemoryRequirements req;
    vkGetImageMemoryRequirements(device, result.image, &req);
    VkMemoryAllocateInfo alloc{};
    alloc.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    alloc.allocationSize = req.size;
    alloc.memoryTypeIndex =
        memoryType(physical, req.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    checkVk(vkAllocateMemory(device, &alloc, nullptr, &result.memory),
            "vkAllocateMemory(image)");
    checkVk(vkBindImageMemory(device, result.image, result.memory, 0),
            "vkBindImageMemory");
    return result;
}

struct Buffer {
    VkBuffer buffer = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
    VkDeviceSize size = 0;
};

Buffer createStaging(VkDevice device, VkPhysicalDevice physical,
                     VkDeviceSize size, VkBufferUsageFlags usage) {
    Buffer result;
    result.size = size;
    VkBufferCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    info.size = size;
    info.usage = usage;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    checkVk(vkCreateBuffer(device, &info, nullptr, &result.buffer),
            "vkCreateBuffer");
    VkMemoryRequirements req;
    vkGetBufferMemoryRequirements(device, result.buffer, &req);
    VkMemoryAllocateInfo alloc{};
    alloc.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    alloc.allocationSize = req.size;
    alloc.memoryTypeIndex = memoryType(
        physical, req.memoryTypeBits,
        VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    checkVk(vkAllocateMemory(device, &alloc, nullptr, &result.memory),
            "vkAllocateMemory(buffer)");
    checkVk(vkBindBufferMemory(device, result.buffer, result.memory, 0),
            "vkBindBufferMemory");
    return result;
}

void barrier(VkCommandBuffer cmd, VkImage image, VkImageLayout from,
             VkImageLayout to, VkAccessFlags srcAccess, VkAccessFlags dstAccess,
             VkPipelineStageFlags srcStage, VkPipelineStageFlags dstStage) {
    VkImageMemoryBarrier b{};
    b.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    b.oldLayout = from;
    b.newLayout = to;
    b.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    b.image = image;
    b.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    b.srcAccessMask = srcAccess;
    b.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &b);
}

void upload(VkCommandBuffer cmd, const Buffer& staging, const Image& image) {
    barrier(cmd, image.image, VK_IMAGE_LAYOUT_UNDEFINED,
            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 0, VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    VkBufferImageCopy region{};
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageExtent = image.info.extent;
    vkCmdCopyBufferToImage(cmd, staging.buffer, image.image,
                           VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    barrier(cmd, image.image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_SHADER_READ_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
}

void messageCallback(FfxMsgType type, const wchar_t* message) {
    std::fprintf(stderr, "FSR SDK message type=%u: ", unsigned(type));
    if (message) {
        for (const wchar_t* p = message; *p; ++p) {
            std::fputc(*p < 128 ? int(*p) : '?', stderr);
        }
    }
    std::fputc('\n', stderr);
}

}  // namespace

int main() {
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    constexpr uint32_t kRenderW = 320, kRenderH = 180;
    constexpr uint32_t kOutputW = 480, kOutputH = 270;
    const float kColor[4] = {0.25f, 0.5f, 0.75f, 1.0f};

    VkApplicationInfo app{};
    app.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO;
    app.pApplicationName = "tork-fsr-dispatch-test";
    app.apiVersion = VK_API_VERSION_1_2;
    // The SDK backend emits debug-utils labels whenever the
    // entry points resolve, so enable the extension properly.
    const char* instanceExtensions[] = {VK_EXT_DEBUG_UTILS_EXTENSION_NAME};
    VkInstanceCreateInfo instanceInfo{};
    instanceInfo.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
    instanceInfo.pApplicationInfo = &app;
    instanceInfo.enabledExtensionCount = 1;
    instanceInfo.ppEnabledExtensionNames = instanceExtensions;
    VkInstance instance;
    checkVk(vkCreateInstance(&instanceInfo, nullptr, &instance),
            "vkCreateInstance");

    uint32_t physicalCount = 0;
    checkVk(vkEnumeratePhysicalDevices(instance, &physicalCount, nullptr),
            "vkEnumeratePhysicalDevices(count)");
    if (physicalCount == 0) fail("no Vulkan physical device", 0);
    std::vector<VkPhysicalDevice> physicals(physicalCount);
    checkVk(vkEnumeratePhysicalDevices(instance, &physicalCount, physicals.data()),
            "vkEnumeratePhysicalDevices");

    // Prefer lavapipe (CI), else the first device with a compute queue.
    VkPhysicalDevice physical = VK_NULL_HANDLE;
    uint32_t queueFamily = 0;
    VkPhysicalDeviceProperties chosenProps{};
    for (int pass = 0; pass < 2 && physical == VK_NULL_HANDLE; ++pass) {
        for (VkPhysicalDevice candidate : physicals) {
            VkPhysicalDeviceProperties props;
            vkGetPhysicalDeviceProperties(candidate, &props);
            bool isLavapipe = std::strstr(props.deviceName, "llvmpipe") != nullptr ||
                              std::strstr(props.deviceName, "lavapipe") != nullptr;
            if ((pass == 0) != isLavapipe) continue;
            uint32_t familyCount = 0;
            vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount, nullptr);
            std::vector<VkQueueFamilyProperties> families(familyCount);
            vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount,
                                                     families.data());
            for (uint32_t i = 0; i < familyCount; ++i) {
                if (families[i].queueFlags & VK_QUEUE_COMPUTE_BIT) {
                    physical = candidate;
                    queueFamily = i;
                    chosenProps = props;
                    break;
                }
            }
            if (physical != VK_NULL_HANDLE) break;
        }
    }
    if (physical == VK_NULL_HANDLE) fail("no compute queue", 0);
    std::printf("device: %s (api %u.%u.%u)\n", chosenProps.deviceName,
                VK_API_VERSION_MAJOR(chosenProps.apiVersion),
                VK_API_VERSION_MINOR(chosenProps.apiVersion),
                VK_API_VERSION_PATCH(chosenProps.apiVersion));

    // Enable the features the FSR shaders need when supported:
    // fp16 arithmetic/storage (FFX_HALF permutations) and storage
    // image write without a format qualifier (upscaled output).
    VkPhysicalDeviceShaderFloat16Int8Features float16{};
    float16.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES;
    VkPhysicalDevice16BitStorageFeatures storage16{};
    storage16.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES;
    storage16.pNext = &float16;
    VkPhysicalDeviceFeatures2 features2{};
    features2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2;
    features2.pNext = &storage16;
    vkGetPhysicalDeviceFeatures2(physical, &features2);
    std::printf("shaderFloat16=%u storageBuffer16BitAccess=%u "
                "uniformAndStorageBuffer16BitAccess=%u "
                "shaderStorageImageWriteWithoutFormat=%u\n",
                float16.shaderFloat16, storage16.storageBuffer16BitAccess,
                storage16.uniformAndStorageBuffer16BitAccess,
                features2.features.shaderStorageImageWriteWithoutFormat);
    VkPhysicalDeviceFeatures enabled{};
    enabled.shaderStorageImageWriteWithoutFormat =
        features2.features.shaderStorageImageWriteWithoutFormat;
    enabled.shaderStorageImageReadWithoutFormat =
        features2.features.shaderStorageImageReadWithoutFormat;
    // The 16-bit permutations declare the SPIR-V Int16 capability.
    enabled.shaderInt16 = features2.features.shaderInt16;
    // Only request supported features; unsupported ones stay off and
    // the SDK then selects the 32-bit permutations itself.
    VkPhysicalDeviceShaderFloat16Int8Features enabledFloat16{};
    enabledFloat16.sType =
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES;
    enabledFloat16.shaderFloat16 = float16.shaderFloat16;
    enabledFloat16.shaderInt8 = float16.shaderInt8;
    VkPhysicalDevice16BitStorageFeatures enabledStorage16{};
    enabledStorage16.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES;
    enabledStorage16.pNext = &enabledFloat16;
    enabledStorage16.storageBuffer16BitAccess = storage16.storageBuffer16BitAccess;
    enabledStorage16.uniformAndStorageBuffer16BitAccess =
        storage16.uniformAndStorageBuffer16BitAccess;
    enabledStorage16.storagePushConstant16 = storage16.storagePushConstant16;
    enabledStorage16.storageInputOutput16 = storage16.storageInputOutput16;

    // The SDK backend decides capabilities from extension
    // *presence* and then calls the extension entry points, so
    // every backend-relevant extension the device offers must
    // actually be enabled (e.g. VK_KHR_dedicated_allocation
    // makes it call vkGetBufferMemoryRequirements2KHR).
    const char* wantedExtensions[] = {
        VK_KHR_DEDICATED_ALLOCATION_EXTENSION_NAME,
        VK_KHR_GET_MEMORY_REQUIREMENTS_2_EXTENSION_NAME,
        VK_KHR_SHADER_FLOAT16_INT8_EXTENSION_NAME,
        VK_KHR_16BIT_STORAGE_EXTENSION_NAME,
        VK_KHR_SYNCHRONIZATION_2_EXTENSION_NAME,
        VK_EXT_DESCRIPTOR_INDEXING_EXTENSION_NAME,
        VK_KHR_STORAGE_BUFFER_STORAGE_CLASS_EXTENSION_NAME,
        VK_EXT_SUBGROUP_SIZE_CONTROL_EXTENSION_NAME,
    };
    uint32_t extensionCount = 0;
    checkVk(vkEnumerateDeviceExtensionProperties(physical, nullptr,
                                                 &extensionCount, nullptr),
            "vkEnumerateDeviceExtensionProperties(count)");
    std::vector<VkExtensionProperties> extensionProps(extensionCount);
    checkVk(vkEnumerateDeviceExtensionProperties(physical, nullptr,
                                                 &extensionCount,
                                                 extensionProps.data()),
            "vkEnumerateDeviceExtensionProperties");
    std::vector<const char*> enabledExtensions;
    for (const char* wanted : wantedExtensions) {
        for (const auto& prop : extensionProps) {
            if (std::strcmp(prop.extensionName, wanted) == 0) {
                enabledExtensions.push_back(wanted);
                break;
            }
        }
    }
    std::printf("enabled %zu device extensions\n", enabledExtensions.size());

    float priority = 1.0f;
    VkDeviceQueueCreateInfo queueInfo{};
    queueInfo.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO;
    queueInfo.queueFamilyIndex = queueFamily;
    queueInfo.queueCount = 1;
    queueInfo.pQueuePriorities = &priority;
    VkDeviceCreateInfo deviceInfo{};
    deviceInfo.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO;
    deviceInfo.pNext = &enabledStorage16;
    deviceInfo.queueCreateInfoCount = 1;
    deviceInfo.pQueueCreateInfos = &queueInfo;
    deviceInfo.enabledExtensionCount = uint32_t(enabledExtensions.size());
    deviceInfo.ppEnabledExtensionNames = enabledExtensions.data();
    deviceInfo.pEnabledFeatures = &enabled;
    VkDevice device;
    checkVk(vkCreateDevice(physical, &deviceInfo, nullptr, &device),
            "vkCreateDevice");
    std::printf("device created\n");
    VkQueue queue;
    vkGetDeviceQueue(device, queueFamily, 0, &queue);

    VkCommandPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
    poolInfo.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    poolInfo.queueFamilyIndex = queueFamily;
    VkCommandPool pool;
    checkVk(vkCreateCommandPool(device, &poolInfo, nullptr, &pool),
            "vkCreateCommandPool");
    VkCommandBuffer cmd;
    VkCommandBufferAllocateInfo cmdInfo{};
    cmdInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    cmdInfo.commandPool = pool;
    cmdInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cmdInfo.commandBufferCount = 1;
    checkVk(vkAllocateCommandBuffers(device, &cmdInfo, &cmd),
            "vkAllocateCommandBuffers");

    auto submitAndWait = [&]() {
        checkVk(vkEndCommandBuffer(cmd), "vkEndCommandBuffer");
        VkSubmitInfo submit{};
        submit.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
        submit.commandBufferCount = 1;
        submit.pCommandBuffers = &cmd;
        checkVk(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE), "vkQueueSubmit");
        checkVk(vkQueueWaitIdle(queue), "vkQueueWaitIdle");
        checkVk(vkResetCommandBuffer(cmd, 0), "vkResetCommandBuffer");
    };
    auto begin = [&]() {
        VkCommandBufferBeginInfo beginInfo{};
        beginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        beginInfo.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        checkVk(vkBeginCommandBuffer(cmd, &beginInfo), "vkBeginCommandBuffer");
    };

    std::printf("command pool ready\n");
    Image color = createImage(device, physical, kRenderW, kRenderH,
                              VK_FORMAT_R16G16B16A16_SFLOAT,
                              VK_IMAGE_USAGE_SAMPLED_BIT |
                                  VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    Image depth = createImage(device, physical, kRenderW, kRenderH,
                              VK_FORMAT_R32_SFLOAT,
                              VK_IMAGE_USAGE_SAMPLED_BIT |
                                  VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    Image motion = createImage(device, physical, kRenderW, kRenderH,
                               VK_FORMAT_R16G16_SFLOAT,
                               VK_IMAGE_USAGE_SAMPLED_BIT |
                                   VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    Image output = createImage(device, physical, kOutputW, kOutputH,
                               VK_FORMAT_R16G16B16A16_SFLOAT,
                               VK_IMAGE_USAGE_STORAGE_BIT |
                                   VK_IMAGE_USAGE_TRANSFER_SRC_BIT);
    // Shared resources the SDK requires the application to
    // allocate (FfxFsr3UpscalerSharedResourceDescriptions, sized
    // at maxRenderSize): prepare-inputs writes them, later
    // passes read them. Passing null here registers empty
    // resources and the dispatch writes to null descriptors.
    const VkImageUsageFlags sharedUsage =
        VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_STORAGE_BIT |
        VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    Image dilatedDepth = createImage(device, physical, kOutputW, kOutputH,
                                     VK_FORMAT_R32_SFLOAT, sharedUsage);
    Image dilatedMotion = createImage(device, physical, kOutputW, kOutputH,
                                      VK_FORMAT_R16G16_SFLOAT, sharedUsage);
    Image reconstructedDepth = createImage(device, physical, kOutputW, kOutputH,
                                           VK_FORMAT_R32_UINT, sharedUsage);

    Buffer colorStaging = createStaging(
        device, physical, kRenderW * kRenderH * 8, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    Buffer depthStaging = createStaging(
        device, physical, kRenderW * kRenderH * 4, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    Buffer motionStaging = createStaging(
        device, physical, kRenderW * kRenderH * 4, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    Buffer readback = createStaging(
        device, physical, kOutputW * kOutputH * 8, VK_BUFFER_USAGE_TRANSFER_DST_BIT);

    {
        void* mapped = nullptr;
        checkVk(vkMapMemory(device, colorStaging.memory, 0, VK_WHOLE_SIZE, 0, &mapped),
                "vkMapMemory(color)");
        uint16_t* pixels = static_cast<uint16_t*>(mapped);
        for (uint32_t i = 0; i < kRenderW * kRenderH; ++i) {
            for (int c = 0; c < 4; ++c) pixels[i * 4 + c] = floatToHalf(kColor[c]);
        }
        vkUnmapMemory(device, colorStaging.memory);
        checkVk(vkMapMemory(device, depthStaging.memory, 0, VK_WHOLE_SIZE, 0, &mapped),
                "vkMapMemory(depth)");
        float* depths = static_cast<float*>(mapped);
        for (uint32_t i = 0; i < kRenderW * kRenderH; ++i) depths[i] = 0.5f;
        vkUnmapMemory(device, depthStaging.memory);
        checkVk(vkMapMemory(device, motionStaging.memory, 0, VK_WHOLE_SIZE, 0, &mapped),
                "vkMapMemory(motion)");
        std::memset(mapped, 0, size_t(motionStaging.size));
        vkUnmapMemory(device, motionStaging.memory);
    }

    std::printf("images created\n");
    begin();
    upload(cmd, colorStaging, color);
    upload(cmd, depthStaging, depth);
    upload(cmd, motionStaging, motion);
    barrier(cmd, output.image, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL,
            0, VK_ACCESS_SHADER_WRITE_BIT, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
    for (const Image* shared : {&dilatedDepth, &dilatedMotion, &reconstructedDepth}) {
        barrier(cmd, shared->image, VK_IMAGE_LAYOUT_UNDEFINED,
                VK_IMAGE_LAYOUT_GENERAL, 0,
                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
                VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
    }
    submitAndWait();

    std::printf("inputs uploaded\n");
    // FidelityFX interface + FSR 3.1 context.
    size_t scratchSize = ffxGetScratchMemorySizeVK(physical, 1);
    // 16-byte aligned scratch (the backend carves aligned arrays
    // out of it; see native/patches/ffx-vk-linux.patch).
    std::vector<uint64_t> scratchWords((scratchSize + 15) / 16 * 2);
    void* scratch = scratchWords.data();
    VkDeviceContext deviceContext{device, physical, vkGetDeviceProcAddr};
    FfxInterface backendInterface{};
    checkFfx(ffxGetInterfaceVK(&backendInterface, ffxGetDeviceVK(&deviceContext),
                               scratch, scratchSize, 1),
             "ffxGetInterfaceVK");

    std::vector<uint32_t> contextStorage(FFX_SDK_DEFAULT_CONTEXT_SIZE);
    FfxFsr3UpscalerContext* context =
        reinterpret_cast<FfxFsr3UpscalerContext*>(contextStorage.data());
    FfxFsr3UpscalerContextDescription contextDesc{};
    contextDesc.flags = FFX_FSR3UPSCALER_ENABLE_DEBUG_CHECKING;
    contextDesc.maxRenderSize = {kOutputW, kOutputH};
    contextDesc.maxUpscaleSize = {kOutputW, kOutputH};
    contextDesc.fpMessage = &messageCallback;
    contextDesc.backendInterface = backendInterface;
    checkFfx(ffxFsr3UpscalerContextCreate(context, &contextDesc),
             "ffxFsr3UpscalerContextCreate");
    std::printf("context created (scratch %zu bytes)\n", scratchSize);

    auto resource = [](const Image& image, FfxResourceStates state,
                       FfxResourceUsage usage) {
        return ffxGetResourceVK(
            image.image,
            ffxGetImageResourceDescriptionVK(image.image, image.info, usage),
            nullptr, state);
    };

    for (int frame = 0; frame < 2; ++frame) {
        FfxFsr3UpscalerDispatchDescription dispatch{};
        dispatch.commandList = ffxGetCommandListVK(cmd);
        dispatch.color = resource(color, FFX_RESOURCE_STATE_COMPUTE_READ,
                                  FFX_RESOURCE_USAGE_READ_ONLY);
        dispatch.depth = resource(depth, FFX_RESOURCE_STATE_COMPUTE_READ,
                                  FFX_RESOURCE_USAGE_READ_ONLY);
        dispatch.motionVectors = resource(motion, FFX_RESOURCE_STATE_COMPUTE_READ,
                                          FFX_RESOURCE_USAGE_READ_ONLY);
        dispatch.exposure = {};
        dispatch.reactive = {};
        dispatch.transparencyAndComposition = {};
        dispatch.dilatedDepth = resource(dilatedDepth,
                                         FFX_RESOURCE_STATE_UNORDERED_ACCESS,
                                         FFX_RESOURCE_USAGE_UAV);
        dispatch.dilatedMotionVectors =
            resource(dilatedMotion, FFX_RESOURCE_STATE_UNORDERED_ACCESS,
                     FFX_RESOURCE_USAGE_UAV);
        dispatch.reconstructedPrevNearestDepth =
            resource(reconstructedDepth, FFX_RESOURCE_STATE_UNORDERED_ACCESS,
                     FFX_RESOURCE_USAGE_UAV);
        dispatch.output = resource(output, FFX_RESOURCE_STATE_UNORDERED_ACCESS,
                                   FFX_RESOURCE_USAGE_UAV);
        dispatch.jitterOffset = {frame == 0 ? 0.0f : 0.25f,
                                 frame == 0 ? 0.0f : -0.25f};
        dispatch.motionVectorScale = {float(kRenderW), float(kRenderH)};
        dispatch.renderSize = {kRenderW, kRenderH};
        dispatch.upscaleSize = {kOutputW, kOutputH};
        dispatch.enableSharpening = false;
        dispatch.sharpness = 0.0f;
        dispatch.frameTimeDelta = 16.6f;
        dispatch.preExposure = 1.0f;
        dispatch.reset = frame == 0;
        dispatch.cameraNear = 0.1f;
        dispatch.cameraFar = 100.0f;
        dispatch.cameraFovAngleVertical = 1.0471976f;  // 60 degrees
        dispatch.viewSpaceToMetersFactor = 1.0f;
        dispatch.flags = 0;

        begin();
        checkFfx(ffxFsr3UpscalerContextDispatch(context, &dispatch),
                 "ffxFsr3UpscalerContextDispatch");
        barrier(cmd, output.image, VK_IMAGE_LAYOUT_GENERAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_ACCESS_SHADER_WRITE_BIT,
                VK_ACCESS_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT);
        VkBufferImageCopy region{};
        region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        region.imageExtent = {kOutputW, kOutputH, 1};
        vkCmdCopyImageToBuffer(cmd, output.image,
                               VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                               readback.buffer, 1, &region);
        barrier(cmd, output.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_GENERAL, VK_ACCESS_TRANSFER_READ_BIT,
                VK_ACCESS_SHADER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
        submitAndWait();

        void* mapped = nullptr;
        checkVk(vkMapMemory(device, readback.memory, 0, VK_WHOLE_SIZE, 0, &mapped),
                "vkMapMemory(readback)");
        const uint16_t* pixels = static_cast<const uint16_t*>(mapped);
        double mean[4] = {0, 0, 0, 0};
        double maxDeviation = 0;
        uint32_t nonZero = 0;
        for (uint32_t i = 0; i < kOutputW * kOutputH; ++i) {
            for (int c = 0; c < 4; ++c) {
                float value = halfToFloat(pixels[i * 4 + c]);
                mean[c] += value;
                double deviation = std::fabs(double(value) - kColor[c]);
                if (deviation > maxDeviation) maxDeviation = deviation;
                if (value != 0.0f) ++nonZero;
            }
        }
        vkUnmapMemory(device, readback.memory);
        for (int c = 0; c < 4; ++c) mean[c] /= double(kOutputW * kOutputH);
        std::printf("frame %d mean=(%.4f %.4f %.4f %.4f) maxDeviation=%.4f "
                    "nonZero=%u/%u\n",
                    frame, mean[0], mean[1], mean[2], mean[3], maxDeviation,
                    nonZero, kOutputW * kOutputH * 4);
        for (int c = 0; c < 4; ++c) {
            if (std::fabs(mean[c] - kColor[c]) > 0.05) {
                fail("output mean deviates from input colour", c);
            }
        }
        if (maxDeviation > 0.2) fail("output pixel deviation too large", frame);
    }

    checkFfx(ffxFsr3UpscalerContextDestroy(context),
             "ffxFsr3UpscalerContextDestroy");
    std::printf("FSR_DISPATCH_OK %ux%u -> %ux%u two frames, readback matches "
                "input colour on %s\n",
                kRenderW, kRenderH, kOutputW, kOutputH, chosenProps.deviceName);
    return 0;
}
