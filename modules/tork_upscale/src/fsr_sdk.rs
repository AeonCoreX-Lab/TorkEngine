//! AMD FidelityFX FSR 3.1 SDK dispatch: FFI declarations and the
//! descriptor builder that turns a validated
//! [`CompositorPassDescriptor`] into the SDK's own structs.
//!
//! Pin: **FidelityFX SDK v1.1.4** (FSR upscaler 3.1.4), MIT
//! licence — verified 2026-12-26 against the upstream
//! `LICENSE.txt` and headers at tag `v1.1.4`
//! (`sdk/include/FidelityFX/host/ffx_fsr3upscaler.h`,
//! `ffx_types.h`, `ffx_interface.h`,
//! `backends/vk/ffx_vk.h`). The 1.1.x line is the MIT,
//! build-from-source SDK with a Vulkan backend; the later
//! FidelityFX API (SDK 2.x) is a prebuilt signed DLL route and is
//! deliberately not used here — TorkEngine builds its upscaler
//! from source, on Linux/Android as well as Windows.
//!
//! Struct layouts below are `#[repr(C)]` mirrors of the pinned
//! headers, verified by compiling a layout probe against those
//! exact headers (x86_64 Linux, `wchar_t` = 4 bytes):
//! `FfxResource` 304 B, `FfxInterface` 232 B,
//! `FfxFsr3UpscalerContextDescription` 264 B,
//! `FfxFsr3UpscalerDispatchDescription` 3120 B with `output` at
//! offset 2744 and `flags` at 3116, context 512 KiB. The test
//! suite asserts the same numbers on Unix; on Windows `wchar_t`
//! is 2 bytes and the name array shrinks accordingly (cfg below).
//!
//! What this module does **not** do: link or call the SDK. The
//! `extern` declarations sit behind the off-by-default `fsr-sdk`
//! Cargo feature, and actually dispatching needs the native
//! Vulkan handles (device, command buffer, images) that only a
//! GDExtension/upstream patch can extract from Godot's
//! RenderingDevice. No GPU run is claimed. See the crate README.

use crate::descriptor::{Backend, CompositorPassDescriptor, DescriptorError};
use crate::params::Exposure;
use crate::quality::QualityMode;
use std::ffi::c_void;

/// Pinned SDK version (FidelityFX SDK release tag).
pub const SDK_PIN: &str = "v1.1.4";
/// FSR upscaler version inside the pinned SDK
/// (`FFX_FSR3UPSCALER_VERSION_*` in the pinned header).
pub const UPSCALER_VERSION: (u32, u32, u32) = (3, 1, 4);

/// `FfxErrorCode` (`ffx_error.h`): `FFX_OK = 0`, negatives are
/// errors.
pub type FfxErrorCode = i32;
pub const FFX_OK: FfxErrorCode = 0;

/// Context creation flags (`FfxFsr3UpscalerInitializationFlags` in
/// the pinned header; values verified against it).
pub mod init_flags {
    pub const HIGH_DYNAMIC_RANGE: u32 = 1 << 0;
    pub const DISPLAY_RESOLUTION_MOTION_VECTORS: u32 = 1 << 1;
    pub const MOTION_VECTORS_JITTER_CANCELLATION: u32 = 1 << 2;
    pub const DEPTH_INVERTED: u32 = 1 << 3;
    pub const DEPTH_INFINITE: u32 = 1 << 4;
    pub const AUTO_EXPOSURE: u32 = 1 << 5;
    pub const DYNAMIC_RESOLUTION: u32 = 1 << 6;
    /// Deprecated upstream; kept so the value is never reused.
    pub const TEXTURE1D_USAGE_DEPRECATED: u32 = 1 << 7;
    pub const DEBUG_CHECKING: u32 = 1 << 8;
}

/// Dispatch flags (`FfxFsr3UpscalerDispatchFlags`).
pub mod dispatch_flags {
    pub const DRAW_DEBUG_VIEW: u32 = 1 << 0;
}

/// `FfxDimensions2D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfxDimensions2D {
    pub width: u32,
    pub height: u32,
}

/// `FfxFloatCoords2D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfxFloatCoords2D {
    pub x: f32,
    pub y: f32,
}

/// `FfxResourceDescription`: type/format enums and dimensions, all
/// 32-bit fields in the pinned header (32 bytes total). The enum
/// values are the SDK's; the Vulkan backend helper
/// `ffxGetImageResourceDescriptionVK` fills this in, so callers
/// normally treat it as opaque-but-sized.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfxResourceDescription {
    pub resource_type: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_count: u32,
    pub flags: u32,
    pub usage: u32,
}

/// Wide-char element of `FfxResource::name[64]`: 4 bytes on
/// Unix, 2 on Windows — the one platform-dependent layout field.
#[cfg(windows)]
pub type FfxWChar = u16;
#[cfg(not(windows))]
pub type FfxWChar = u32;

/// `FfxResource`: native handle + description + state + debug name.
/// Constructed by the SDK's Vulkan helper `ffxGetResourceVK`; a
/// null `resource` pointer is the SDK's "absent optional input".
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfxResource {
    pub resource: *mut c_void,
    pub description: FfxResourceDescription,
    pub state: u32,
    pub name: [FfxWChar; 64],
}

impl FfxResource {
    /// The absent-optional-input value (null handle, zeroed rest).
    pub fn null() -> Self {
        FfxResource {
            resource: std::ptr::null_mut(),
            description: FfxResourceDescription::default(),
            state: 0,
            name: [0; 64],
        }
    }

    pub fn is_null(&self) -> bool {
        self.resource.is_null()
    }
}

/// `FfxInterface`: 26 backend callback pointers (filled by
/// `ffxGetInterfaceVK`), then scratch buffer + device. The
/// callbacks are opaque here — only the SDK calls them.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfxInterface {
    pub callbacks: [usize; 26],
    pub scratch_buffer: *mut c_void,
    pub scratch_buffer_size: usize,
    pub device: *mut c_void,
}

impl FfxInterface {
    pub fn zeroed() -> Self {
        FfxInterface {
            callbacks: [0; 26],
            scratch_buffer: std::ptr::null_mut(),
            scratch_buffer_size: 0,
            device: std::ptr::null_mut(),
        }
    }
}

/// Message callback (`FfxFsr3UpscalerMessage`): type + wide string.
/// Only used with `DEBUG_CHECKING`.
pub type FfxMessageCallback =
    Option<unsafe extern "C" fn(msg_type: u32, message: *const FfxWChar)>;

/// `FfxFsr3UpscalerContextDescription`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfxContextDescription {
    pub flags: u32,
    pub max_render_size: FfxDimensions2D,
    pub max_upscale_size: FfxDimensions2D,
    pub fp_message: FfxMessageCallback,
    pub backend_interface: FfxInterface,
}

/// `FfxFsr3UpscalerContext`: 512 KiB of opaque state
/// (`FFX_SDK_DEFAULT_CONTEXT_SIZE` = 1024*128 u32s). Always heap
/// allocate it ([`FfxContext::boxed_zeroed`]); never put it on a
/// thread stack.
#[repr(C)]
pub struct FfxContext {
    pub data: [u32; 1024 * 128],
}

impl FfxContext {
    pub fn boxed_zeroed() -> Box<Self> {
        // SAFETY: FfxContext is plain data; an all-zero bit pattern
        // is the SDK's expected pre-create state.
        unsafe {
            let layout = std::alloc::Layout::new::<FfxContext>();
            let ptr = std::alloc::alloc_zeroed(layout) as *mut FfxContext;
            assert!(!ptr.is_null(), "FfxContext allocation failed");
            Box::from_raw(ptr)
        }
    }
}

/// `FfxFsr3UpscalerDispatchDescription`, field order and offsets
/// verified against the pinned header (see module docs).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfxDispatchDescription {
    pub command_list: *mut c_void,
    pub color: FfxResource,
    pub depth: FfxResource,
    pub motion_vectors: FfxResource,
    pub exposure: FfxResource,
    pub reactive: FfxResource,
    pub transparency_and_composition: FfxResource,
    pub dilated_depth: FfxResource,
    pub dilated_motion_vectors: FfxResource,
    pub reconstructed_prev_nearest_depth: FfxResource,
    pub output: FfxResource,
    pub jitter_offset: FfxFloatCoords2D,
    pub motion_vector_scale: FfxFloatCoords2D,
    pub render_size: FfxDimensions2D,
    pub upscale_size: FfxDimensions2D,
    pub enable_sharpening: bool,
    pub sharpness: f32,
    pub frame_time_delta_ms: f32,
    pub pre_exposure: f32,
    pub reset: bool,
    pub camera_near: f32,
    pub camera_far: f32,
    /// Vertical FOV in **radians** (the SDK's unit; our params
    /// carry degrees and the builder converts).
    pub camera_fov_angle_vertical: f32,
    pub view_space_to_meters_factor: f32,
    pub flags: u32,
}

/// Quality mode values (`FfxFsr3UpscalerQualityMode`), matching
/// [`QualityMode`]'s declaration order.
pub fn quality_mode_value(mode: QualityMode) -> u32 {
    match mode {
        QualityMode::NativeAa => 0,
        QualityMode::Quality => 1,
        QualityMode::Balanced => 2,
        QualityMode::Performance => 3,
        QualityMode::UltraPerformance => 4,
    }
}

/// The native resources one dispatch consumes. `color`, `depth`,
/// `motion_vectors` and `output` are required by the SDK;
/// `exposure`, `reactive` and `transparency_and_composition` are
/// optional (null = absent). The dilated/reconstructed shared
/// resources stay null unless frame generation shares them.
#[derive(Clone, Copy)]
pub struct FsrResources {
    pub command_list: *mut c_void,
    pub color: FfxResource,
    pub depth: FfxResource,
    pub motion_vectors: FfxResource,
    pub exposure: FfxResource,
    pub reactive: FfxResource,
    pub transparency_and_composition: FfxResource,
    pub output: FfxResource,
}

/// Why an SDK dispatch could not be built from a descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchBuildError {
    /// The compositor descriptor itself failed validation.
    Descriptor(DescriptorError),
    /// Descriptor selects XeSS; this builder is FSR-only (XeSS has
    /// its own descriptor in [`crate::xess`], never a default).
    NotFsrBackend,
    /// A required native resource handle is null.
    MissingResource(&'static str),
    /// Frame time must be finite and positive (milliseconds).
    BadFrameTime,
    /// Pre-exposure must be finite and > 0 (SDK requirement).
    BadPreExposure,
    /// View-space-to-meters factor must be finite and > 0.
    BadViewSpaceFactor,
}

impl From<DescriptorError> for DispatchBuildError {
    fn from(e: DescriptorError) -> Self {
        DispatchBuildError::Descriptor(e)
    }
}

/// Build the SDK context-creation description for a descriptor.
/// `max_render_size` is the largest render size the context will
/// see (the display size, so DRS can scale up to Native AA without
/// recreating the context); `hdr` and `dynamic_resolution` are
/// engine-level choices the descriptor does not carry.
pub fn context_description(
    pass: &CompositorPassDescriptor,
    backend_interface: FfxInterface,
    hdr: bool,
    dynamic_resolution: bool,
    debug_checking: bool,
) -> Result<FfxContextDescription, DispatchBuildError> {
    if pass.backend != Backend::Fsr31 {
        return Err(DispatchBuildError::NotFsrBackend);
    }
    pass.validate()?;
    let mut flags = 0u32;
    if hdr {
        flags |= init_flags::HIGH_DYNAMIC_RANGE;
    }
    if dynamic_resolution {
        flags |= init_flags::DYNAMIC_RESOLUTION;
    }
    if debug_checking {
        flags |= init_flags::DEBUG_CHECKING;
    }
    if pass.params.depth.inverted {
        flags |= init_flags::DEPTH_INVERTED;
    }
    if pass.params.depth.infinite_far {
        flags |= init_flags::DEPTH_INFINITE;
    }
    if matches!(pass.params.exposure, Exposure::Auto) {
        flags |= init_flags::AUTO_EXPOSURE;
    }
    Ok(FfxContextDescription {
        flags,
        max_render_size: FfxDimensions2D {
            width: pass.output_size.0,
            height: pass.output_size.1,
        },
        max_upscale_size: FfxDimensions2D {
            width: pass.output_size.0,
            height: pass.output_size.1,
        },
        fp_message: None,
        backend_interface,
    })
}

/// Build one frame's SDK dispatch description from a validated
/// compositor descriptor plus native resources. Every field is
/// filled from the descriptor — jitter, motion-vector scale,
/// sharpness, reset, camera planes, FOV (degrees → radians) — so
/// the CPU-side validation in this crate is the only gate before
/// the SDK sees the frame.
pub fn dispatch_description(
    pass: &CompositorPassDescriptor,
    resources: &FsrResources,
    frame_time_delta_ms: f32,
    view_space_to_meters_factor: f32,
) -> Result<FfxDispatchDescription, DispatchBuildError> {
    if pass.backend != Backend::Fsr31 {
        return Err(DispatchBuildError::NotFsrBackend);
    }
    pass.validate()?;
    if resources.command_list.is_null() {
        return Err(DispatchBuildError::MissingResource("command_list"));
    }
    for (name, res) in [
        ("color", &resources.color),
        ("depth", &resources.depth),
        ("motion_vectors", &resources.motion_vectors),
        ("output", &resources.output),
    ] {
        if res.is_null() {
            return Err(DispatchBuildError::MissingResource(name));
        }
    }
    if !frame_time_delta_ms.is_finite() || frame_time_delta_ms <= 0.0 {
        return Err(DispatchBuildError::BadFrameTime);
    }
    let pre_exposure = match pass.params.exposure {
        Exposure::Auto => 1.0,
        Exposure::Manual(v) => v,
    };
    if !pre_exposure.is_finite() || pre_exposure <= 0.0 {
        return Err(DispatchBuildError::BadPreExposure);
    }
    if !view_space_to_meters_factor.is_finite() || view_space_to_meters_factor <= 0.0 {
        return Err(DispatchBuildError::BadViewSpaceFactor);
    }
    Ok(FfxDispatchDescription {
        command_list: resources.command_list,
        color: resources.color,
        depth: resources.depth,
        motion_vectors: resources.motion_vectors,
        exposure: resources.exposure,
        reactive: resources.reactive,
        transparency_and_composition: resources.transparency_and_composition,
        dilated_depth: FfxResource::null(),
        dilated_motion_vectors: FfxResource::null(),
        reconstructed_prev_nearest_depth: FfxResource::null(),
        output: resources.output,
        jitter_offset: FfxFloatCoords2D {
            x: pass.jitter_offset.0,
            y: pass.jitter_offset.1,
        },
        motion_vector_scale: FfxFloatCoords2D {
            x: pass.params.motion_vector_scale.0,
            y: pass.params.motion_vector_scale.1,
        },
        render_size: FfxDimensions2D {
            width: pass.input_size.0,
            height: pass.input_size.1,
        },
        upscale_size: FfxDimensions2D {
            width: pass.output_size.0,
            height: pass.output_size.1,
        },
        enable_sharpening: pass.params.sharpness > 0.0,
        sharpness: pass.params.sharpness,
        frame_time_delta_ms,
        pre_exposure,
        reset: pass.params.reset_history,
        camera_near: pass.params.depth.near,
        camera_far: pass.params.depth.far,
        camera_fov_angle_vertical: pass.params.camera_fov_y_degrees.to_radians(),
        view_space_to_meters_factor,
        flags: 0,
    })
}

/// Symbol names a dynamic loader (or the link step) must resolve
/// from the SDK build. Kept as data so the boundary is testable
/// without linking anything.
pub const SDK_SYMBOLS: [&str; 10] = [
    "ffxFsr3UpscalerContextCreate",
    "ffxFsr3UpscalerContextDestroy",
    "ffxFsr3UpscalerContextDispatch",
    "ffxFsr3UpscalerContextGenerateReactiveMask",
    "ffxFsr3UpscalerGetUpscaleRatioFromQualityMode",
    "ffxFsr3UpscalerGetRenderResolutionFromQualityMode",
    "ffxFsr3UpscalerGetJitterPhaseCount",
    "ffxFsr3UpscalerGetJitterOffset",
    // Vulkan backend helpers (ffx_vk.h).
    "ffxGetInterfaceVK",
    "ffxGetResourceVK",
];

/// Direct `extern` declarations, only with the `fsr-sdk` feature.
/// The caller links the SDK static libraries built from the pinned
/// source (MIT); nothing here links by default and no GPU call has
/// been made from this crate.
#[cfg(feature = "fsr-sdk")]
pub mod sys {
    use super::{
        FfxContext, FfxContextDescription, FfxDispatchDescription, FfxErrorCode,
        FfxInterface, FfxResource, FfxResourceDescription,
    };
    use std::ffi::c_void;

    extern "C" {
        pub fn ffxFsr3UpscalerContextCreate(
            context: *mut FfxContext,
            description: *const FfxContextDescription,
        ) -> FfxErrorCode;
        pub fn ffxFsr3UpscalerContextDestroy(context: *mut FfxContext) -> FfxErrorCode;
        pub fn ffxFsr3UpscalerContextDispatch(
            context: *mut FfxContext,
            description: *const FfxDispatchDescription,
        ) -> FfxErrorCode;
        pub fn ffxFsr3UpscalerGetUpscaleRatioFromQualityMode(quality_mode: u32) -> f32;
        pub fn ffxFsr3UpscalerGetJitterPhaseCount(
            render_width: i32,
            display_width: i32,
        ) -> i32;
        pub fn ffxFsr3UpscalerGetJitterOffset(
            out_x: *mut f32,
            out_y: *mut f32,
            index: i32,
            phase_count: i32,
        ) -> FfxErrorCode;
        // Vulkan backend (ffx_vk.h). VkDevice/VkCommandBuffer are
        // opaque handles here.
        pub fn ffxGetScratchMemorySizeVK(
            physical_device: *mut c_void,
            max_contexts: usize,
        ) -> usize;
        pub fn ffxGetInterfaceVK(
            backend_interface: *mut FfxInterface,
            device: *mut c_void,
            scratch_buffer: *mut c_void,
            scratch_buffer_size: usize,
            max_contexts: usize,
        ) -> FfxErrorCode;
        pub fn ffxGetCommandListVK(command_buffer: *mut c_void) -> *mut c_void;
        pub fn ffxGetResourceVK(
            vk_resource: *mut c_void,
            description: FfxResourceDescription,
            name: *const super::FfxWChar,
            state: u32,
        ) -> FfxResource;
    }
}
