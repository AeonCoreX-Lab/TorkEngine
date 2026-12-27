//! TorkFsrUpscaler: GDScript-facing FSR 3.1 SDK dispatch.
//!
//! Wiring contract (patches/0002-fsr-command-buffer.patch):
//! the compositor/harness queues
//! `RenderingDevice.driver_callback_add_callable()` with the
//! pass resources and their graph usages; during graph
//! execution the callable receives the native VkCommandBuffer
//! of the frame graph's own command buffer and calls
//! `dispatch()` here, which records the FidelityFX temporal
//! upscaler dispatch into that command buffer. The graph owns
//! submission and the barriers around the callback, so the
//! declared usages must match the states declared to the SDK:
//! inputs `CALLBACK_RESOURCE_USAGE_TEXTURE_SAMPLE`
//! (SHADER_READ_ONLY_OPTIMAL = FFX COMPUTE_READ), shared/output
//! `CALLBACK_RESOURCE_USAGE_STORAGE_IMAGE_READ_WRITE`
//! (GENERAL = FFX UNORDERED_ACCESS). The SDK backend restores
//! the declared state after dispatch.
//!
//! Handles are the native Vulkan handles from
//! `RenderingDevice.get_driver_resource()`: logical/physical
//! device, texture image, texture data format (VkFormat).
//! Shared resources (dilated depth/motion, reconstructed
//! previous nearest depth) must be allocated by the caller at
//! max render size, as the SDK requires; passing null there
//! registers empty resources and the dispatch writes to null
//! descriptors (proven on lavapipe, 2026-12-27).
//!
//! FSR is the default upscale backend; XeSS is never a default
//! and is not bound here.

use godot::prelude::*;
use std::ffi::{c_char, c_void};
use std::sync::Mutex;
use tork_upscale::fsr_sdk::{
    init_flags, resource_state, resource_usage, sys, FfxContext, FfxContextDescription,
    FfxDimensions2D, FfxDispatchDescription, FfxFloatCoords2D, FfxInterface, FfxResource,
    VkDeviceContext, VkImageCreateInfo, FFX_OK,
};

struct TorkFsrExtension;

#[gdextension]
unsafe impl ExtensionLibrary for TorkFsrExtension {}

extern "C" {
    fn vkGetDeviceProcAddr(device: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// Proc-addr shim handed to the SDK instead of the raw loader
/// entry point. The FidelityFX Vulkan backend decides
/// capabilities from physical-device extension *presence* and
/// then loads the KHR/EXT-suffixed entry points; the engine
/// device enables the Vulkan 1.3 core versions of those
/// features, so the suffixed names resolve to null and the
/// backend calls through a null pointer in context creation
/// (proven in CI). Fall back to the core name for every
/// suffixed entry point the backend may request.
unsafe extern "C" fn fsr_get_device_proc_addr(
    device: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    let ptr = vkGetDeviceProcAddr(device, name);
    if !ptr.is_null() || name.is_null() {
        return ptr;
    }
    let requested = std::ffi::CStr::from_ptr(name).to_bytes();
    const ALIASES: &[(&[u8], &[u8])] = &[
        (b"vkGetBufferMemoryRequirements2KHR", b"vkGetBufferMemoryRequirements2\0"),
        (b"vkGetImageMemoryRequirements2KHR", b"vkGetImageMemoryRequirements2\0"),
        (b"vkGetImageSparseMemoryRequirements2KHR", b"vkGetImageSparseMemoryRequirements2\0"),
        (b"vkCmdPipelineBarrier2KHR", b"vkCmdPipelineBarrier2\0"),
        (b"vkQueueSubmit2KHR", b"vkQueueSubmit2\0"),
        (b"vkCmdSetEvent2KHR", b"vkCmdSetEvent2\0"),
        (b"vkCmdWaitEvents2KHR", b"vkCmdWaitEvents2\0"),
        (b"vkCmdWriteTimestamp2KHR", b"vkCmdWriteTimestamp2\0"),
        (b"vkCmdResetEvent2KHR", b"vkCmdResetEvent2\0"),
        (b"vkGetDescriptorSetLayoutSupportKHR", b"vkGetDescriptorSetLayoutSupport\0"),
        (b"vkGetBufferDeviceAddressKHR", b"vkGetBufferDeviceAddress\0"),
        (b"vkGetBufferOpaqueCaptureAddressKHR", b"vkGetBufferOpaqueCaptureAddress\0"),
        (b"vkGetDeviceMemoryOpaqueCaptureAddressKHR", b"vkGetDeviceMemoryOpaqueCaptureAddress\0"),
        (b"vkCreateRenderPass2KHR", b"vkCreateRenderPass2\0"),
        (b"vkCmdBeginRenderPass2KHR", b"vkCmdBeginRenderPass2\0"),
        (b"vkCmdNextSubpass2KHR", b"vkCmdNextSubpass2\0"),
        (b"vkCmdEndRenderPass2KHR", b"vkCmdEndRenderPass2\0"),
        (b"vkGetSemaphoreCounterValueKHR", b"vkGetSemaphoreCounterValue\0"),
        (b"vkWaitSemaphoresKHR", b"vkWaitSemaphores\0"),
        (b"vkSignalSemaphoreKHR", b"vkSignalSemaphore\0"),
        (b"vkGetPhysicalDeviceFeatures2KHR", b"vkGetPhysicalDeviceFeatures2\0"),
        (b"vkGetPhysicalDeviceProperties2KHR", b"vkGetPhysicalDeviceProperties2\0"),
    ];
    for (suffixed, core) in ALIASES {
        if requested == *suffixed {
            let ptr = vkGetDeviceProcAddr(device, core.as_ptr() as *const c_char);
            eprintln!(
                "[TorkFsr] proc-addr alias {} -> {} = {:p}",
                String::from_utf8_lossy(suffixed),
                String::from_utf8_lossy(core),
                ptr
            );
            return ptr;
        }
    }
    eprintln!(
        "[TorkFsr] proc-addr unresolved: {}",
        String::from_utf8_lossy(requested)
    );
    ptr
}

/// SDK debug-checking message sink. Required whenever the
/// DEBUG_CHECKING flag is set: the SDK calls it during context
/// creation, and a null callback segfaults (proven in CI).
unsafe extern "C" fn fsr_message(_msg_type: u32, message: *const u16) {
    if message.is_null() {
        return;
    }
    let mut units = Vec::new();
    let mut ptr = message;
    while *ptr != 0 && units.len() < 1024 {
        units.push(*ptr);
        ptr = ptr.add(1);
    }
    eprintln!("[TorkFsr] {}", String::from_utf16_lossy(&units));
}

/// Local (non-SDK) error codes, distinct from FfxErrorCode.
const ERR_NO_CONTEXT: i64 = -1000;
const ERR_BAD_PARAMS: i64 = -1001;
const ERR_BAD_HANDLE: i64 = -1002;

struct Context {
    context: Box<FfxContext>,
    // 16-byte aligned scratch for ffxGetInterfaceVK; must
    // outlive the context.
    _scratch: Vec<u64>,
    max_width: u32,
    max_height: u32,
}

// SAFETY: the context is only touched under the Mutex below,
// from the render thread (dispatch) or the thread that created
// it; the raw handles inside are opaque SDK state.
unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: context was created by
        // ffxFsr3UpscalerContextCreate and is destroyed once.
        // Callers must destroy() before the Vulkan device dies;
        // dropping after device loss is a caller bug, same as
        // any native GPU resource.
        unsafe {
            sys::ffxFsr3UpscalerContextDestroy(&mut *self.context);
        }
    }
}

#[derive(GodotClass)]
#[class(base=RefCounted, init)]
pub struct TorkFsrUpscaler {
    base: Base<RefCounted>,
    inner: Mutex<Option<Context>>,
}

fn handle(value: i64) -> *mut c_void {
    value as usize as *mut c_void
}

/// Build one SDK resource from an engine texture handle.
/// `usage` is the FfxResourceUsage; the VkImageCreateInfo usage
/// flags claim sampled+storage, which is how the engine
/// allocates these textures.
fn resource(
    image: i64,
    format: i64,
    width: u32,
    height: u32,
    usage: u32,
    state: u32,
) -> FfxResource {
    if image == 0 {
        return FfxResource::null();
    }
    let create_info = VkImageCreateInfo::texture_2d(format as u32, width, height, 0x4 | 0x8);
    // SAFETY: image is a live VkImage owned by the engine graph
    // for the duration of the callback; the description helper
    // only reads the create info.
    unsafe {
        let description =
            sys::ffxGetImageResourceDescriptionVK(handle(image), create_info, usage);
        sys::ffxGetResourceVK(handle(image), description, std::ptr::null(), state)
    }
}

#[godot_api]
impl TorkFsrUpscaler {
    /// Create the SDK context on the engine's Vulkan device.
    /// `max_width`/`max_height` bound both render and upscale
    /// size (pass the output size so dynamic resolution can
    /// scale up to Native AA without recreating the context).
    /// Returns 0 (FFX_OK) or an error code.
    #[func]
    fn create(
        &self,
        vk_device: i64,
        vk_physical_device: i64,
        max_width: i64,
        max_height: i64,
        hdr: bool,
        debug_checking: bool,
        depth_inverted: bool,
    ) -> i64 {
        if vk_device == 0 || vk_physical_device == 0 || max_width <= 0 || max_height <= 0 {
            return ERR_BAD_HANDLE;
        }
        let mut guard = self.inner.lock().unwrap();
        *guard = None; // destroy any previous context first

        // SAFETY: handles come from RenderingDevice
        // get_driver_resource on the live engine device.
        unsafe {
            eprintln!("[TorkFsr] create device={vk_device:#x} physical={vk_physical_device:#x} max={max_width}x{max_height}");
            let scratch_size = sys::ffxGetScratchMemorySizeVK(handle(vk_physical_device), 1);
            eprintln!("[TorkFsr] scratch_size={scratch_size}");
            let mut scratch = vec![0u64; (scratch_size + 15) / 16 * 2];
            let mut device_context = VkDeviceContext {
                vk_device: handle(vk_device),
                vk_physical_device: handle(vk_physical_device),
                vk_device_proc_addr: fsr_get_device_proc_addr as *mut c_void,
            };
            let mut backend_interface = FfxInterface::zeroed();
            let err = sys::ffxGetInterfaceVK(
                &mut backend_interface,
                sys::ffxGetDeviceVK(&mut device_context),
                scratch.as_mut_ptr() as *mut c_void,
                scratch_size,
                1,
            );
            eprintln!("[TorkFsr] ffxGetInterfaceVK err={err}");
            if err != FFX_OK {
                return err as i64;
            }
            let mut flags = init_flags::DYNAMIC_RESOLUTION;
            if hdr {
                flags |= init_flags::HIGH_DYNAMIC_RANGE;
            }
            if debug_checking {
                flags |= init_flags::DEBUG_CHECKING;
            }
            // Godot Forward+ depth is reverse-Z (inverted)
            // with an infinite far plane; synthetic/test depth
            // buffers pass depth_inverted=false.
            if depth_inverted {
                flags |= init_flags::DEPTH_INVERTED | init_flags::DEPTH_INFINITE;
            }
            let description = FfxContextDescription {
                flags,
                max_render_size: FfxDimensions2D {
                    width: max_width as u32,
                    height: max_height as u32,
                },
                max_upscale_size: FfxDimensions2D {
                    width: max_width as u32,
                    height: max_height as u32,
                },
                fp_message: Some(fsr_message),
                backend_interface,
            };
            let mut context = FfxContext::boxed_zeroed();
            eprintln!("[TorkFsr] calling ContextCreate flags={flags:#x}");
            let err = sys::ffxFsr3UpscalerContextCreate(&mut *context, &description);
            eprintln!("[TorkFsr] ContextCreate err={err}");
            if err != FFX_OK {
                return err as i64;
            }
            *guard = Some(Context {
                context,
                _scratch: scratch,
                max_width: max_width as u32,
                max_height: max_height as u32,
            });
            FFX_OK as i64
        }
    }

    /// Record one temporal dispatch into `command_buffer`
    /// (the native handle handed to the driver callback).
    /// Params is a Dictionary; required keys: command_buffer,
    /// color/color_format, depth/depth_format,
    /// motion/motion_format, dilated_depth/dilated_depth_format,
    /// dilated_motion/dilated_motion_format,
    /// reconstructed_depth/reconstructed_depth_format,
    /// output/output_format, render_width, render_height,
    /// output_width, output_height. Optional: reactive/
    /// reactive_format, jitter_x, jitter_y,
    /// motion_vector_scale_x/y (default render size),
    /// sharpness, frame_time_ms, reset, camera_near,
    /// camera_far, camera_fov_degrees.
    /// Returns 0 (FFX_OK) or an error code.
    #[func]
    fn dispatch(&self, params: VarDictionary) -> i64 {
        let get_i = |key: &str| -> i64 {
            params
                .get(key)
                .and_then(|v| v.try_to::<i64>().ok())
                .unwrap_or(0)
        };
        let get_f = |key: &str, default: f64| -> f64 {
            params
                .get(key)
                .and_then(|v| v.try_to::<f64>().ok())
                .unwrap_or(default)
        };
        let render_w = get_i("render_width") as u32;
        let render_h = get_i("render_height") as u32;
        let output_w = get_i("output_width") as u32;
        let output_h = get_i("output_height") as u32;
        if render_w == 0 || render_h == 0 || output_w == 0 || output_h == 0 {
            return ERR_BAD_PARAMS;
        }
        let mut guard = self.inner.lock().unwrap();
        let Some(ctx) = guard.as_mut() else {
            return ERR_NO_CONTEXT;
        };
        if output_w > ctx.max_width || output_h > ctx.max_height {
            return ERR_BAD_PARAMS;
        }
        let command_buffer = get_i("command_buffer");
        if command_buffer == 0 {
            return ERR_BAD_HANDLE;
        }
        let input = |name: &str| {
            resource(
                get_i(name),
                get_i(&format!("{name}_format")),
                render_w,
                render_h,
                resource_usage::READ_ONLY,
                resource_state::COMPUTE_READ,
            )
        };
        let shared = |name: &str| {
            resource(
                get_i(name),
                get_i(&format!("{name}_format")),
                output_w,
                output_h,
                resource_usage::UAV,
                resource_state::UNORDERED_ACCESS,
            )
        };
        let description = FfxDispatchDescription {
            // SAFETY: command_buffer is the graph's live
            // VkCommandBuffer, currently recording.
            command_list: unsafe { sys::ffxGetCommandListVK(handle(command_buffer)) },
            color: input("color"),
            depth: input("depth"),
            motion_vectors: input("motion"),
            exposure: FfxResource::null(),
            reactive: input("reactive"),
            transparency_and_composition: FfxResource::null(),
            dilated_depth: shared("dilated_depth"),
            dilated_motion_vectors: shared("dilated_motion"),
            reconstructed_prev_nearest_depth: shared("reconstructed_depth"),
            output: shared("output"),
            jitter_offset: FfxFloatCoords2D {
                x: get_f("jitter_x", 0.0) as f32,
                y: get_f("jitter_y", 0.0) as f32,
            },
            motion_vector_scale: FfxFloatCoords2D {
                x: get_f("motion_vector_scale_x", render_w as f64) as f32,
                y: get_f("motion_vector_scale_y", render_h as f64) as f32,
            },
            render_size: FfxDimensions2D {
                width: render_w,
                height: render_h,
            },
            upscale_size: FfxDimensions2D {
                width: output_w,
                height: output_h,
            },
            enable_sharpening: get_f("sharpness", 0.0) > 0.0,
            sharpness: get_f("sharpness", 0.0) as f32,
            frame_time_delta_ms: get_f("frame_time_ms", 16.6) as f32,
            pre_exposure: 1.0,
            reset: params
                .get("reset")
                .and_then(|v| v.try_to::<bool>().ok())
                .unwrap_or(false),
            camera_near: get_f("camera_near", 0.1) as f32,
            camera_far: get_f("camera_far", 100.0) as f32,
            camera_fov_angle_vertical: (get_f("camera_fov_degrees", 60.0) as f32).to_radians(),
            view_space_to_meters_factor: 1.0,
            flags: 0,
        };
        for (name, res) in [
            ("color", &description.color),
            ("depth", &description.depth),
            ("motion", &description.motion_vectors),
            ("dilated_depth", &description.dilated_depth),
            ("dilated_motion", &description.dilated_motion_vectors),
            (
                "reconstructed_depth",
                &description.reconstructed_prev_nearest_depth,
            ),
            ("output", &description.output),
        ] {
            if res.is_null() {
                godot_error!("TorkFsrUpscaler.dispatch: missing {name} handle");
                return ERR_BAD_HANDLE;
            }
        }
        // SAFETY: context and command buffer are live; the
        // graph barriers declared for the callback put every
        // resource in the state declared above.
        unsafe { sys::ffxFsr3UpscalerContextDispatch(&mut *ctx.context, &description) as i64 }
    }

    /// Destroy the SDK context. Call before the RenderingDevice
    /// (and its Vulkan device) is freed.
    #[func]
    fn destroy(&self) {
        *self.inner.lock().unwrap() = None;
    }

    #[func]
    fn is_created(&self) -> bool {
        self.inner.lock().unwrap().is_some()
    }
}
