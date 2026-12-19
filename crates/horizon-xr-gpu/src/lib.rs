//! Unsafe bridge between OpenXR and wgpu 30.0.1 on Vulkan.
//!
//! A headset session requires the Vulkan instance and logical device to be
//! created *through* OpenXR (`XR_KHR_vulkan_enable2`) so the runtime can inject
//! its required extensions and select the GPU driving the HMD. This crate keeps
//! every raw `ash` / `openxr` / `wgpu::hal` call in one place and exposes:
//!
//! - [`context::create_wgpu_instance`] — a [`wgpu::Instance`] wrapping the
//!   OpenXR-created `VkInstance`;
//! - [`context::create_wgpu_device`] / [`context::create_wgpu_device_for_views`]
//!   — adapter, device, queue and [`context::DeviceHandles`] for the
//!   OpenXR-selected physical device, optionally without requiring
//!   `Features::MULTIVIEW` for per-layer `D2`/mono rendering;
//! - [`session::XrRuntime`] — OpenXR entry, instance, system and view
//!   configuration, plus session creation with `openxr::vulkan::SessionCreateInfo`;
//! - [`swapchain::XrStereoSwapchain`] — an OpenXR swapchain whose images are
//!   wrapped as [`wgpu::Texture`]s (multiview `D2Array` and per-layer `D2`
//!   views) without transferring ownership of the Vulkan images from OpenXR.
//!   It keeps a clone of the wgpu device alive until after the OpenXR
//!   swapchain is destroyed, so the `VkDevice` always outlives its images.
//!   Constructors are `unsafe` because the wgpu device must wrap the same
//!   `VkDevice` as the OpenXR session.
//! - [`driver::XrFrameDriver`] — the per-frame OpenXR loop joining session
//!   events, reference space, stereo or mono view location, swapchain
//!   lifecycle and the caller's per-eye draw callback, which receives the
//!   single-layer [`wgpu::TextureView`] for each eye.
//!
//! See `crates/horizon-xr-gpu/README.md` and `docs/vr/INTEGRATION.md` for the
//! intended integration order. Nothing here has been exercised on a headset
//! yet; host compilation only proves the API surface against the local crates.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod context;
pub mod driver;
pub mod session;
pub mod swapchain;
pub mod ui_layer;

use thiserror::Error;

/// Errors produced while creating or driving the OpenXR <-> wgpu bridge.
#[derive(Debug, Error)]
pub enum XrGpuError {
    /// An OpenXR call returned a negative `XrResult`.
    #[error("OpenXR call failed: {0}")]
    OpenXr(#[from] openxr::sys::Result),
    /// Loading or initialising the OpenXR loader failed.
    #[error("failed to load OpenXR: {0}")]
    OpenXrEntry(#[from] openxr::EntryError),
    /// The Vulkan loader or one of its entry points is unavailable.
    #[error("Vulkan loader error: {0}")]
    VulkanLoader(String),
    /// A raw Vulkan/OpenXR Vulkan call failed.
    #[error("Vulkan call failed: {0}")]
    Vulkan(String),
    /// A wgpu-hal operation failed.
    #[error("wgpu-hal error: {0}")]
    Hal(String),
    /// `wgpu::Adapter::create_device_from_hal` failed.
    #[error("wgpu device creation failed: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    /// Graphics prerequisites are missing (wrong backend, no multiview, ...).
    #[error("graphics unavailable: {0}")]
    GraphicsUnavailable(String),
    /// The caller asked for a swapchain format that cannot be bridged.
    #[error("unsupported swapchain format: {0:?}")]
    UnsupportedFormat(wgpu::TextureFormat),
    /// The runtime offers no swapchain format known to this crate.
    #[error("no OpenXR swapchain format is compatible with wgpu")]
    NoCompatibleFormat,
    /// The runtime offers no non-sRGB UNORM swapchain format for VR rendering.
    #[error(
        "OpenXR runtime offers no non-sRGB UNORM swapchain format (preferred {preferred:?}, offered VkFormats {offered:?}); render_eye requires target.format() == frame_format == config.format without sRGB, so render_eye must accept sRGB/convert or the runtime must offer a UNORM format"
    )]
    NoVrUnormFormat {
        preferred: wgpu::TextureFormat,
        offered: Vec<u32>,
    },
    /// Width, height or array size cannot describe a swapchain image (each
    /// must be non-zero).
    #[error("invalid swapchain geometry: {width}x{height}, array_size={array_size}")]
    InvalidSwapchainGeometry {
        width: u32,
        height: u32,
        array_size: u32,
    },
    /// Width, height or array size exceeds the device limits or the i32 range
    /// used by OpenXR/Vulkan swapchain rects and driver limits.
    #[error(
        "swapchain geometry {width}x{height}, array_size={array_size} is unsupported: {reason}"
    )]
    SwapchainGeometryUnsupported {
        width: u32,
        height: u32,
        array_size: u32,
        reason: String,
    },
    /// A runtime-reported view configuration is unsupported, has an unexpected
    /// number of views, or cannot satisfy the requested rendering mode.
    #[error("invalid view configuration {view_config:?}: {reason}")]
    InvalidViewConfiguration {
        view_config: openxr::ViewConfigurationType,
        reason: String,
    },
    /// A swapchain format cannot be used with the wgpu device's features.
    #[error("swapchain format {format:?} is not supported by the device: {reason}")]
    SwapchainFormatUnsupported {
        format: wgpu::TextureFormat,
        reason: String,
    },
    /// OpenXR enumerated zero images for a swapchain.
    #[error("OpenXR swapchain has no images")]
    EmptySwapchain,
    /// A swapchain image index does not address one of the wrapped textures.
    #[error("swapchain image index {index} is out of range (image count {count})")]
    ImageIndexOutOfRange { index: u32, count: u32 },
    /// An acquire/wait/release call was made in the wrong order.
    #[error("swapchain state error: {0}")]
    SwapchainState(String),
    /// The runtime offers neither `PRIMARY_STEREO` nor `PRIMARY_MONO`.
    #[error("OpenXR runtime offers no supported view configuration")]
    NoViewConfiguration,
    /// The caller's per-eye draw callback returned an error.
    #[error("per-eye draw failed: {0}")]
    EyeDraw(String),
    /// The caller's per-frame input hook failed for a rendered frame.
    #[error("OpenXR input hook failed: {0}")]
    Input(String),
    /// A UI quad layer descriptor, swapchain size, pose or sub-image is invalid.
    #[error(transparent)]
    UiLayer(#[from] ui_layer::UiLayerError),
    /// A UI quad layer was installed for a reference space the frame driver
    /// does not own (`Stage`/`Local` must match the driver's STAGE space or
    /// its LOCAL fallback; `View` is always accepted and gets a dedicated VIEW
    /// space).
    #[error(
        "UI quad layer space {requested:?} does not match the frame driver's reference space {driver:?}"
    )]
    UiSpaceMismatch {
        requested: ui_layer::UiQuadSpace,
        driver: ui_layer::UiQuadSpace,
    },
}

pub use context::{
    DeviceHandles, create_wgpu_device, create_wgpu_device_for_views, create_wgpu_instance,
};
pub use driver::{EyeFrame, EyeTarget, FrameOutcome, UiTarget, XrFrameDriver};
pub use session::{XrRuntime, XrSession, create_vulkan_session, fov_from_openxr, pose_from_openxr};
pub use swapchain::{
    WaitImageOutcome, XrStereoSwapchain, map_texture_usage_to_hal, negotiate_vr_format,
    vk_format_to_wgpu, wgpu_format_to_vk,
};
pub use ui_layer::{
    DEFAULT_UI_ASPECT_TOLERANCE, DEFAULT_UI_FORMAT, MAX_UI_PIXEL_DIMENSION, MAX_UI_QUAD_SIZE_M,
    MIN_UI_QUAD_SIZE_M, UiLayerError, UiQuadLayer, UiQuadSpace, UiSubImage, XrUiSwapchain,
    build_ui_quad_layer, validate_quad_aspect, validate_ui_image_rect,
};
