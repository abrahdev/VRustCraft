//! OpenXR swapchain creation and wrapping of its `VkImage`s as
//! [`wgpu::Texture`]s.
//!
//! OpenXR owns the swapchain images and their memory. Each image is wrapped
//! once with `wgpu-hal`'s `texture_from_raw` using a no-op drop callback and
//! [`wgpu::hal::vulkan::TextureMemory::External`], then adopted by wgpu with
//! `Device::create_texture_from_hal::<Vulkan>(..., TextureUses::UNINITIALIZED)`.
//! The no-op callback ensures wgpu never destroys an OpenXR-owned image.

use std::ptr;
use std::time::{Duration, Instant};

use ash::vk::{self, Handle as _};
use wgpu::hal::vulkan::{Api as Vulkan, TextureMemory};
use wgpu::{Texture, TextureView, TextureViewDimension};

use crate::XrGpuError;

const VK_FORMAT_R8G8B8A8_UNORM: u32 = vk::Format::R8G8B8A8_UNORM.as_raw() as u32;
const VK_FORMAT_R8G8B8A8_SRGB: u32 = vk::Format::R8G8B8A8_SRGB.as_raw() as u32;
const VK_FORMAT_B8G8R8A8_UNORM: u32 = vk::Format::B8G8R8A8_UNORM.as_raw() as u32;
const VK_FORMAT_B8G8R8A8_SRGB: u32 = vk::Format::B8G8R8A8_SRGB.as_raw() as u32;
const VK_FORMAT_R16G16B16A16_UNORM: u32 = vk::Format::R16G16B16A16_UNORM.as_raw() as u32;
const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = vk::Format::R16G16B16A16_SFLOAT.as_raw() as u32;
const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = vk::Format::R32G32B32A32_SFLOAT.as_raw() as u32;
const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 =
    vk::Format::A2B10G10R10_UNORM_PACK32.as_raw() as u32;
const VK_FORMAT_A2B10G10R10_UINT_PACK32: u32 = vk::Format::A2B10G10R10_UINT_PACK32.as_raw() as u32;

/// Convert a wgpu texture format to the Vulkan `VkFormat` value used by
/// OpenXR swapchains (the same mapping wgpu-hal's Vulkan backend uses).
pub fn wgpu_format_to_vk(format: wgpu::TextureFormat) -> Option<u32> {
    use wgpu::TextureFormat::*;
    Some(match format {
        Rgba8Unorm => VK_FORMAT_R8G8B8A8_UNORM,
        Rgba8UnormSrgb => VK_FORMAT_R8G8B8A8_SRGB,
        Bgra8Unorm => VK_FORMAT_B8G8R8A8_UNORM,
        Bgra8UnormSrgb => VK_FORMAT_B8G8R8A8_SRGB,
        Rgba16Unorm => VK_FORMAT_R16G16B16A16_UNORM,
        Rgba16Float => VK_FORMAT_R16G16B16A16_SFLOAT,
        Rgba32Float => VK_FORMAT_R32G32B32A32_SFLOAT,
        Rgb10a2Unorm => VK_FORMAT_A2B10G10R10_UNORM_PACK32,
        Rgb10a2Uint => VK_FORMAT_A2B10G10R10_UINT_PACK32,
        _ => return None,
    })
}

/// Convert a Vulkan `VkFormat` value to the matching wgpu texture format.
pub fn vk_format_to_wgpu(vk_format: u32) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat::*;
    Some(match vk_format {
        VK_FORMAT_R8G8B8A8_UNORM => Rgba8Unorm,
        VK_FORMAT_R8G8B8A8_SRGB => Rgba8UnormSrgb,
        VK_FORMAT_B8G8R8A8_UNORM => Bgra8Unorm,
        VK_FORMAT_B8G8R8A8_SRGB => Bgra8UnormSrgb,
        VK_FORMAT_R16G16B16A16_UNORM => Rgba16Unorm,
        VK_FORMAT_R16G16B16A16_SFLOAT => Rgba16Float,
        VK_FORMAT_R32G32B32A32_SFLOAT => Rgba32Float,
        VK_FORMAT_A2B10G10R10_UNORM_PACK32 => Rgb10a2Unorm,
        VK_FORMAT_A2B10G10R10_UINT_PACK32 => Rgb10a2Uint,
        _ => return None,
    })
}

/// Map wgpu texture usages to wgpu-hal's `TextureUses` resource state flags
/// (mirroring wgpu-core's `map_texture_usage` for colour swapchain images).
///
/// VR swapchains wrapped by this crate only request `RENDER_ATTACHMENT` and
/// `TEXTURE_BINDING` (OpenXR swapchain usage flags `COLOR_ATTACHMENT` and
/// `SAMPLED`), whose mapping is exact: `COLOR_TARGET` and `RESOURCE`.
/// `COPY_SRC`/`COPY_DST` map directly. This helper intentionally only covers
/// colour textures: unlike wgpu-core, it does not have the format's feature
/// flags or aspects, so `STORAGE_BINDING` is conservatively mapped to
/// `STORAGE_READ_WRITE` (rather than splitting read-only/write-only) and
/// `RENDER_ATTACHMENT` always maps to `COLOR_TARGET`, never depth/stencil.
pub fn map_texture_usage_to_hal(usage: wgpu::TextureUsages) -> wgpu::wgt::TextureUses {
    use wgpu::TextureUsages as U;
    use wgpu::wgt::TextureUses as H;

    let mut hal = H::empty();
    if usage.contains(U::COPY_SRC) {
        hal |= H::COPY_SRC;
    }
    if usage.contains(U::COPY_DST) {
        hal |= H::COPY_DST;
    }
    if usage.contains(U::TEXTURE_BINDING) {
        hal |= H::RESOURCE;
    }
    if usage.contains(U::STORAGE_BINDING) {
        hal |= H::STORAGE_READ_WRITE;
    }
    if usage.contains(U::RENDER_ATTACHMENT) {
        hal |= H::COLOR_TARGET;
    }
    if usage.contains(U::STORAGE_ATOMIC) {
        hal |= H::STORAGE_ATOMIC;
    }
    if usage.contains(U::TRANSIENT_ATTACHMENT) {
        hal |= H::TRANSIENT;
    }
    hal
}

/// Choose the `VkFormat` for a swapchain from the runtime's supported formats.
///
/// Prefers `requested` (mapped to Vulkan) when the runtime offers it;
/// otherwise falls back to the first runtime format this crate can wrap and
/// logs a warning.
fn negotiate_vk_format(
    requested: wgpu::TextureFormat,
    runtime_formats: &[u32],
) -> Result<u32, XrGpuError> {
    if let Some(vk_format) = wgpu_format_to_vk(requested)
        && runtime_formats.contains(&vk_format)
    {
        return Ok(vk_format);
    }
    let fallback = runtime_formats
        .iter()
        .copied()
        .find(|&vk_format| vk_format_to_wgpu(vk_format).is_some())
        .ok_or(XrGpuError::NoCompatibleFormat)?;
    if fallback != wgpu_format_to_vk(requested).unwrap_or(u32::MAX) {
        log::warn!(
            "OpenXR runtime does not offer {requested:?}; using fallback format {:?} (VkFormat {fallback})",
            vk_format_to_wgpu(fallback)
        );
    }
    Ok(fallback)
}

/// Non-sRGB UNORM formats the renderer can draw its SDR frame in, in default
/// preference order. `Renderer::render_eye` requires
/// `target.format() == output.frame.format == config.format`; for SDR the
/// frame format is the swapchain format without its sRGB suffix.
const VR_UNORM_FORMATS: [wgpu::TextureFormat; 2] = [
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgba8Unorm,
];

fn is_vr_unorm_format(format: wgpu::TextureFormat) -> bool {
    VR_UNORM_FORMATS.contains(&format)
}

/// Negotiate a VR swapchain format from the runtime's supported formats for
/// `Renderer::render_eye` rendering.
///
/// Only non-sRGB UNORM formats are returned (`Bgra8Unorm` or `Rgba8Unorm`):
/// `render_eye` requires `target.format() == output.frame.format ==
/// config.format`, and for SDR that format is the swapchain format without
/// the sRGB suffix. `preferred` (with any sRGB suffix removed) is chosen
/// first when offered, then `Bgra8Unorm`, then `Rgba8Unorm`. sRGB formats are
/// never returned while a UNORM format is offered; if the runtime offers
/// only sRGB (or unknown) formats, [`XrGpuError::NoVrUnormFormat`] is
/// returned explaining that `render_eye` validation/format would have to
/// accept sRGB or convert.
///
/// Returns `(vk_format, wgpu_format)`: the Vulkan `VkFormat` value from
/// `runtime_formats` and the matching wgpu texture format for both the
/// swapchain and the renderer's `VrGpuInit::format`.
pub fn negotiate_vr_format(
    runtime_formats: &[u32],
    preferred: wgpu::TextureFormat,
) -> Result<(u32, wgpu::TextureFormat), XrGpuError> {
    let preferred_unorm = preferred.remove_srgb_suffix();
    for format in [
        preferred_unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
    ] {
        if !is_vr_unorm_format(format) {
            continue;
        }
        let Some(vk_format) = wgpu_format_to_vk(format) else {
            continue;
        };
        if runtime_formats.contains(&vk_format) {
            if format != preferred_unorm {
                log::warn!(
                    "OpenXR runtime does not offer preferred VR format {preferred:?}; using {format:?} (VkFormat {vk_format})"
                );
            }
            return Ok((vk_format, format));
        }
    }
    Err(XrGpuError::NoVrUnormFormat {
        preferred,
        offered: runtime_formats.to_vec(),
    })
}

fn validate_swapchain_geometry(
    width: u32,
    height: u32,
    array_size: u32,
    limits: &wgpu::Limits,
) -> Result<(), XrGpuError> {
    if width == 0 || height == 0 || array_size == 0 {
        return Err(XrGpuError::InvalidSwapchainGeometry {
            width,
            height,
            array_size,
        });
    }
    if width > limits.max_texture_dimension_2d || height > limits.max_texture_dimension_2d {
        return Err(XrGpuError::SwapchainGeometryUnsupported {
            width,
            height,
            array_size,
            reason: format!(
                "width/height exceed device max_texture_dimension_2d ({})",
                limits.max_texture_dimension_2d
            ),
        });
    }
    if array_size > limits.max_texture_array_layers {
        return Err(XrGpuError::SwapchainGeometryUnsupported {
            width,
            height,
            array_size,
            reason: format!(
                "array_size exceeds device max_texture_array_layers ({})",
                limits.max_texture_array_layers
            ),
        });
    }
    let max_i32 = i32::MAX as u32;
    if width > max_i32 || height > max_i32 || array_size > max_i32 {
        return Err(XrGpuError::SwapchainGeometryUnsupported {
            width,
            height,
            array_size,
            reason: format!(
                "width/height/array_size exceed the i32 driver/OpenXR limit (i32::MAX = {max_i32})"
            ),
        });
    }
    Ok(())
}

/// Reject formats the wgpu device cannot use for an OpenXR swapchain image
/// (`RENDER_ATTACHMENT | TEXTURE_BINDING`).
///
/// When `use_adapter_format_features` is true (because
/// `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` is enabled on the device, or
/// wgpu is running downlevel without WebGPU format guarantees), validation
/// uses the adapter's actual `TextureFormatFeatures` instead of skipping the
/// usage check: enabling the feature broadens what wgpu-core accepts to what
/// the adapter reports, it does not make unsupported formats valid.
fn validate_swapchain_format_with_features(
    format: wgpu::TextureFormat,
    device_features: wgpu::Features,
    adapter_format_features: wgpu::TextureFormatFeatures,
    use_adapter_format_features: bool,
) -> Result<(), XrGpuError> {
    let required = format.required_features();
    if !device_features.contains(required) {
        return Err(XrGpuError::SwapchainFormatUnsupported {
            format,
            reason: format!("requires wgpu feature(s) {required:?} which are not enabled"),
        });
    }
    let needed = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let (allowed_usages, source) = if use_adapter_format_features {
        (
            adapter_format_features.allowed_usages,
            "the adapter's actual format features",
        )
    } else {
        (
            format
                .guaranteed_format_features(device_features)
                .allowed_usages,
            "guaranteed WebGPU format features",
        )
    };
    if !allowed_usages.contains(needed) {
        return Err(XrGpuError::SwapchainFormatUnsupported {
            format,
            reason: format!(
                "does not support required usages {needed:?} according to {source} (allowed: {allowed_usages:?})"
            ),
        });
    }
    Ok(())
}

fn validate_swapchain_format(
    adapter: &wgpu::Adapter,
    device_features: wgpu::Features,
    format: wgpu::TextureFormat,
) -> Result<(), XrGpuError> {
    let adapter_format_features = adapter.get_texture_format_features(format);
    let use_adapter_format_features = device_features
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || !adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::WEBGPU_TEXTURE_FORMAT_SUPPORT);
    validate_swapchain_format_with_features(
        format,
        device_features,
        adapter_format_features,
        use_adapter_format_features,
    )
}

fn swapchain_create_info(
    vk_format: u32,
    width: u32,
    height: u32,
    array_size: u32,
) -> openxr::SwapchainCreateInfo<openxr::Vulkan> {
    openxr::SwapchainCreateInfo {
        create_flags: openxr::SwapchainCreateFlags::EMPTY,
        usage_flags: openxr::SwapchainUsageFlags::COLOR_ATTACHMENT
            | openxr::SwapchainUsageFlags::SAMPLED,
        format: vk_format,
        sample_count: 1,
        width,
        height,
        face_count: 1,
        array_size,
        mip_count: 1,
    }
}

/// Wrap a raw `VkImage` owned by someone else as a [`wgpu::Texture`].
///
/// The image is given a no-op drop callback and
/// [`TextureMemory::External`](wgpu::hal::vulkan::TextureMemory::External), so
/// dropping the returned texture never destroys the underlying `VkImage` or
/// its memory. It is wrapped with initial state
/// [`wgpu::wgt::TextureUses::UNINITIALIZED`] because OpenXR hands images over
/// with undefined contents/layout on each acquire.
///
/// # Safety
///
/// - `device` must be a Vulkan-backed wgpu device whose `VkDevice` created
///   (or can legally reference) `raw_image`.
/// - `raw_image` must be a valid `VkImage` with the given dimensions,
///   `array_size` layers and `format`; it must remain alive until every wgpu
///   resource that wraps it (textures and views) has been dropped.
pub unsafe fn wrap_vk_image(
    device: &wgpu::Device,
    raw_image: u64,
    width: u32,
    height: u32,
    array_size: u32,
    format: wgpu::TextureFormat,
) -> Result<Texture, XrGpuError> {
    // SAFETY: caller guarantees `device` is Vulkan-backed.
    let hal_device = unsafe { device.as_hal::<Vulkan>() }.ok_or_else(|| {
        XrGpuError::GraphicsUnavailable("wgpu device is not backed by the Vulkan backend".into())
    })?;

    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let descriptor = wgpu::TextureDescriptor {
        label: Some("OpenXR Swapchain Image"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: array_size,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    };
    let hal_descriptor = wgpu::hal::TextureDescriptor {
        label: descriptor.label,
        size: descriptor.size,
        mip_level_count: descriptor.mip_level_count,
        sample_count: descriptor.sample_count,
        dimension: descriptor.dimension,
        format: descriptor.format,
        usage: map_texture_usage_to_hal(descriptor.usage),
        memory_flags: wgpu::hal::MemoryFlags::empty(),
        view_formats: Vec::new(),
    };

    // SAFETY: `raw_image` is a valid VkImage created for this device and
    // matches `hal_descriptor`. The no-op drop callback and External memory
    // keep OpenXR as the sole owner of the image and its memory.
    let hal_texture = unsafe {
        hal_device.texture_from_raw(
            vk::Image::from_raw(raw_image),
            &hal_descriptor,
            Some(Box::new(|| {})),
            TextureMemory::External,
        )
    };

    // SAFETY: `hal_texture` was just created from this device and respects
    // `descriptor`; OpenXR provides the image contents/layout as undefined,
    // hence UNINITIALIZED.
    let texture = unsafe {
        device.create_texture_from_hal::<Vulkan>(
            hal_texture,
            &descriptor,
            wgpu::wgt::TextureUses::UNINITIALIZED,
        )
    };
    Ok(texture)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcquireState {
    Idle,
    Acquired(u32),
    Waited(u32),
    /// A wait/release call failed; this swapchain must not be reused.
    Broken,
}

/// Result of [`XrStereoSwapchain::wait_image`].
///
/// `openxr`'s safe wrapper treats every non-negative `XrResult` as success, so
/// a positive `XR_TIMEOUT_EXPIRED` would look like a completed wait. This
/// crate calls `xrWaitSwapchainImage` directly and reports a timeout
/// explicitly while keeping the image in the acquired (not waited) state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitImageOutcome {
    /// The image is ready for rendering (state is now `Waited`).
    Ready,
    /// `XR_TIMEOUT_EXPIRED`: the image is still only acquired and
    /// `wait_image` may be called again to retry.
    TimeoutExpired,
}

/// Maximum number of consecutive `XR_TIMEOUT_EXPIRED` results accepted while
/// waiting for one acquired swapchain image before it is marked unusable.
/// Shared by [`XrStereoSwapchain::acquire`] and the frame driver.
pub(crate) const MAX_WAIT_IMAGE_TIMEOUTS: u32 = 256;
/// Wall-clock budget for retrying `XR_TIMEOUT_EXPIRED` results for one image.
/// Shared by [`XrStereoSwapchain::acquire`] and the frame driver.
pub(crate) const WAIT_IMAGE_TIMEOUT_BUDGET: Duration = Duration::from_secs(5);

/// Pure timeout-budget decision shared by `acquire()` and the frame driver.
pub(crate) fn wait_timeout_exhausted(attempts: u32, elapsed: Duration) -> bool {
    attempts >= MAX_WAIT_IMAGE_TIMEOUTS || elapsed >= WAIT_IMAGE_TIMEOUT_BUDGET
}

/// Pure state transition for a raw `xrWaitSwapchainImage` result.
fn wait_state_transition(
    state: AcquireState,
    index: u32,
    result: openxr::sys::Result,
) -> Result<(AcquireState, WaitImageOutcome), openxr::sys::Result> {
    if result == openxr::sys::Result::SUCCESS {
        Ok((AcquireState::Waited(index), WaitImageOutcome::Ready))
    } else if result == openxr::sys::Result::TIMEOUT_EXPIRED {
        // Keep Acquired(index) so the caller can retry the wait.
        Ok((state, WaitImageOutcome::TimeoutExpired))
    } else {
        Err(result)
    }
}

/// Mark the swapchain broken and build the recoverable `SwapchainState` error
/// returned for the first failed wait or release.
///
/// Callers (the frame driver and the game runtime) recreate the swapchain only
/// on [`XrGpuError::SwapchainState`], so failures that poison the swapchain
/// must not be surfaced as a raw OpenXR error.
fn mark_broken_after_failure(
    state: &mut AcquireState,
    operation: &str,
    result: openxr::sys::Result,
) -> XrGpuError {
    *state = AcquireState::Broken;
    XrGpuError::SwapchainState(format!(
        "{operation} failed with {result}; swapchain is unusable and must be recreated"
    ))
}

fn raw_acquire_swapchain_image(
    swapchain: &mut openxr::Swapchain<openxr::Vulkan>,
) -> Result<u32, openxr::sys::Result> {
    let info = openxr::sys::SwapchainImageAcquireInfo {
        ty: openxr::sys::SwapchainImageAcquireInfo::TYPE,
        next: ptr::null(),
    };
    let mut index = 0u32;
    let raw_swapchain = swapchain.as_raw();
    let fp = *swapchain.instance().fp();
    // SAFETY: `swapchain` is live, `fp` belongs to its instance, `info` is a
    // valid XrSwapchainImageAcquireInfo and `index` points to writable storage.
    let result = unsafe { (fp.acquire_swapchain_image)(raw_swapchain, &info, &mut index) };
    if result == openxr::sys::Result::SUCCESS {
        Ok(index)
    } else {
        Err(result)
    }
}

fn raw_wait_swapchain_image(
    swapchain: &mut openxr::Swapchain<openxr::Vulkan>,
    timeout: openxr::Duration,
) -> openxr::sys::Result {
    let info = openxr::sys::SwapchainImageWaitInfo {
        ty: openxr::sys::SwapchainImageWaitInfo::TYPE,
        next: ptr::null(),
        timeout,
    };
    let raw_swapchain = swapchain.as_raw();
    let fp = *swapchain.instance().fp();
    // SAFETY: `swapchain` is live, `fp` belongs to its instance, and `info`
    // is a valid XrSwapchainImageWaitInfo for the duration of the call.
    unsafe { (fp.wait_swapchain_image)(raw_swapchain, &info) }
}

fn raw_release_swapchain_image(
    swapchain: &mut openxr::Swapchain<openxr::Vulkan>,
) -> openxr::sys::Result {
    let info = openxr::sys::SwapchainImageReleaseInfo {
        ty: openxr::sys::SwapchainImageReleaseInfo::TYPE,
        next: ptr::null(),
    };
    let raw_swapchain = swapchain.as_raw();
    let fp = *swapchain.instance().fp();
    // SAFETY: `swapchain` is live, `fp` belongs to its instance, and `info`
    // is a valid XrSwapchainImageReleaseInfo for the duration of the call.
    unsafe { (fp.release_swapchain_image)(raw_swapchain, &info) }
}

/// An OpenXR swapchain whose images are wrapped as wgpu textures and views.
///
/// All swapchain images are enumerated and wrapped up front; the `VkImage`
/// handles remain stable for the swapchain's lifetime. Use [`Self::acquire_image`],
/// [`Self::wait_image`] and [`Self::release_image`] (or the combined
/// [`Self::acquire`]/[`Self::release`]) to drive the image lifecycle.
///
/// Field drop order matters: the wgpu textures/views are declared before
/// `swapchain`, so they are released before OpenXR destroys the images. A
/// cloned [`wgpu::Device`] is declared *after* `swapchain` so the underlying
/// `VkDevice` stays alive until OpenXR has finished destroying the swapchain
/// and its images, even if the caller dropped its own device handle first.
///
/// If `wait_image` or `release_image` fails, the swapchain transitions to an
/// unusable state (see [`Self::is_usable`]) and all later acquire/wait/release
/// calls return [`XrGpuError::SwapchainState`] until the caller destroys and
/// recreates it.
///
/// Dropping the swapchain waits for all submitted GPU work to complete with
/// `Device::poll(PollType::Wait)` before any wgpu texture/view or the OpenXR
/// swapchain is destroyed, even if a per-eye callback left work in flight.
pub struct XrStereoSwapchain {
    /// One wgpu texture per OpenXR swapchain image.
    textures: Vec<Texture>,
    /// One `D2Array` view per swapchain image (multiview render target).
    array_views: Vec<TextureView>,
    /// One `D2` view per (image, array layer), image-major.
    layer_views: Vec<TextureView>,
    /// The underlying OpenXR swapchain (declared after the views so it is
    /// destroyed after them). Private: the raw wait/release calls keep the
    /// wrapper's `waited` flag off, so callers must go through
    /// [`Self::acquire_image`]/[`Self::wait_image`]/[`Self::release_image`] and
    /// [`Self::handle`].
    swapchain: openxr::Swapchain<openxr::Vulkan>,
    /// Keeps the Vulkan device alive through the OpenXR swapchain drop; must
    /// remain declared after `swapchain` (Rust drops fields in declaration
    /// order).
    _device: wgpu::Device,
    /// Actual wgpu format of the wrapped textures.
    pub format: wgpu::TextureFormat,
    /// Width of each swapchain image.
    pub width: u32,
    /// Height of each swapchain image.
    pub height: u32,
    /// Number of array layers per image (2 for multiview, 1 for per-eye).
    pub array_size: u32,
    /// Number of swapchain images.
    pub image_count: u32,
    state: AcquireState,
}

impl XrStereoSwapchain {
    /// Create an OpenXR swapchain on `session` and wrap every image as a wgpu
    /// texture with `array_view` (`D2Array`) and per-layer (`D2`) views.
    ///
    /// `format` is the preferred wgpu format; if the runtime does not offer
    /// its Vulkan equivalent, the first runtime format this crate knows is
    /// used and [`Self::format`] reports the actual format.
    ///
    /// `array_size` is requested verbatim from the runtime (2 for multiview
    /// stereo, 1 for a single-layer swapchain). The runtime may reject a
    /// layer count it does not support; that error is returned to the caller.
    /// Zero or out-of-limit `width`, `height` or `array_size` is rejected
    /// with [`XrGpuError::InvalidSwapchainGeometry`] or
    /// [`XrGpuError::SwapchainGeometryUnsupported`].
    ///
    /// The negotiated format is validated against `device.features()` and,
    /// when `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` is enabled (or the
    /// device is downlevel), against `adapter.get_texture_format_features`:
    /// formats lacking required features or support for
    /// `RENDER_ATTACHMENT | TEXTURE_BINDING` fail with
    /// [`XrGpuError::SwapchainFormatUnsupported`] before any OpenXR swapchain
    /// is created. Geometry is checked against `device.limits()`
    /// (`max_texture_dimension_2d`, `max_texture_array_layers`) and i32
    /// driver/OpenXR limits.
    ///
    /// For VR rendering through `Renderer::render_eye`, use [`Self::create_vr`]
    /// instead: it negotiates a non-sRGB UNORM format that matches the
    /// renderer's frame format, while this constructor keeps its historical
    /// fallback to any known runtime format.
    ///
    /// # Safety
    ///
    /// `session` must be a live OpenXR Vulkan session, and `device`/`adapter`
    /// must be the wgpu device/adapter created on (wrapping) the exact same
    /// `VkDevice` as `session` (same physical device and queue family). The
    /// OpenXR swapchain images are wrapped into `device`; wrapping them into a
    /// different Vulkan device is undefined behaviour. `device` and `adapter`
    /// must outlive the returned swapchain.
    pub unsafe fn create(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        array_size: u32,
    ) -> Result<Self, XrGpuError> {
        let runtime_formats = session.enumerate_swapchain_formats()?;
        let vk_format = negotiate_vk_format(format, &runtime_formats)?;
        let actual_format =
            vk_format_to_wgpu(vk_format).ok_or(XrGpuError::UnsupportedFormat(format))?;
        // SAFETY: caller guarantees `session` and `device` share the VkDevice.
        unsafe {
            Self::create_with_format(
                session,
                device,
                adapter,
                width,
                height,
                array_size,
                vk_format,
                actual_format,
            )
        }
    }

    /// Create a VR swapchain using [`negotiate_vr_format`], guaranteeing a
    /// non-sRGB UNORM format (`Bgra8Unorm` or `Rgba8Unorm`) that
    /// `Renderer::render_eye` accepts for its SDR frame and output formats.
    ///
    /// `preferred_format` is tried first (with any sRGB suffix removed), then
    /// `Bgra8Unorm`, then `Rgba8Unorm`. sRGB is never accepted as the result.
    /// If the runtime only offers formats that cannot match `render_eye`,
    /// creation fails with [`XrGpuError::NoVrUnormFormat`].
    ///
    /// `array_size` and geometry follow [`Self::create`]. For a stereo frame
    /// driver each eye needs its own layer, so pass `array_size >= 2` for
    /// `PRIMARY_STEREO` (1 layer is enough for `PRIMARY_MONO`).
    /// [`Self::format`] reports the negotiated wgpu format; pass it to
    /// `VrGpuInit::format`.
    ///
    /// # Safety
    ///
    /// Same contract as [`Self::create`]: `session` must be a live OpenXR
    /// Vulkan session and `device`/`adapter` must wrap the same `VkDevice` as
    /// `session`, staying alive for the lifetime of the returned swapchain.
    pub unsafe fn create_vr(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
        preferred_format: wgpu::TextureFormat,
        array_size: u32,
    ) -> Result<Self, XrGpuError> {
        let runtime_formats = session.enumerate_swapchain_formats()?;
        let (vk_format, actual_format) = negotiate_vr_format(&runtime_formats, preferred_format)?;
        if actual_format.is_srgb() {
            return Err(XrGpuError::NoVrUnormFormat {
                preferred: preferred_format,
                offered: runtime_formats,
            });
        }
        // SAFETY: caller guarantees `session` and `device` share the VkDevice.
        unsafe {
            Self::create_with_format(
                session,
                device,
                adapter,
                width,
                height,
                array_size,
                vk_format,
                actual_format,
            )
        }
    }

    /// # Safety
    ///
    /// `session` must be a live Vulkan OpenXR session and `device`/`adapter`
    /// must wrap the same `VkDevice` as `session`.
    unsafe fn create_with_format(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
        array_size: u32,
        vk_format: u32,
        actual_format: wgpu::TextureFormat,
    ) -> Result<Self, XrGpuError> {
        validate_swapchain_geometry(width, height, array_size, &device.limits())?;
        validate_swapchain_format(adapter, device.features(), actual_format)?;
        let swapchain = session
            .create_swapchain(&swapchain_create_info(vk_format, width, height, array_size))?;
        let images = swapchain.enumerate_images()?;
        if images.is_empty() {
            return Err(XrGpuError::EmptySwapchain);
        }
        let image_count = images.len() as u32;

        let mut textures = Vec::with_capacity(images.len());
        let mut array_views = Vec::with_capacity(images.len());
        let mut layer_views = Vec::with_capacity(images.len() * array_size as usize);
        for (image_index, &raw_image) in images.iter().enumerate() {
            // SAFETY: `raw_image` is owned by `swapchain` (kept alive in
            // `Self` after the textures/views), was created for the Vulkan
            // device backing `device`, and matches the geometry/format given
            // to `create_swapchain`.
            let texture = unsafe {
                wrap_vk_image(device, raw_image, width, height, array_size, actual_format)
            }?;
            let array_view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("OpenXR Swapchain Array View"),
                dimension: Some(TextureViewDimension::D2Array),
                base_array_layer: 0,
                array_layer_count: Some(array_size),
                ..Default::default()
            });
            for layer in 0..array_size {
                layer_views.push(texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("OpenXR Swapchain Layer View"),
                    dimension: Some(TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                }));
            }
            log::debug!("wrapped OpenXR swapchain image {image_index} as a wgpu texture");
            textures.push(texture);
            array_views.push(array_view);
        }

        Ok(Self {
            textures,
            array_views,
            layer_views,
            swapchain,
            // Declared after `swapchain`: dropped after OpenXR destroys the
            // swapchain, keeping the VkDevice alive through that call.
            _device: device.clone(),
            format: actual_format,
            width,
            height,
            array_size,
            image_count,
            state: AcquireState::Idle,
        })
    }

    /// The underlying OpenXR swapchain handle.
    pub fn handle(&self) -> &openxr::Swapchain<openxr::Vulkan> {
        &self.swapchain
    }

    /// Number of array layers per swapchain image (2 for multiview, 1 for
    /// per-eye).
    pub fn array_size(&self) -> u32 {
        self.array_size
    }

    /// Width and height of each swapchain image, in pixels.
    pub fn resolution(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Wrap every image as a wgpu texture, one per swapchain image.
    pub fn textures(&self) -> &[Texture] {
        &self.textures
    }

    /// The `D2Array` view of every image (multiview render targets).
    pub fn array_views(&self) -> &[TextureView] {
        &self.array_views
    }

    /// The per-layer `D2` views, flattened image-major:
    /// `layer_views()[image * array_size + layer]`.
    pub fn layer_views(&self) -> &[TextureView] {
        &self.layer_views
    }

    /// The texture for an acquired image index.
    pub fn texture(&self, image_index: u32) -> Result<&Texture, XrGpuError> {
        self.textures
            .get(image_index as usize)
            .ok_or(XrGpuError::ImageIndexOutOfRange {
                index: image_index,
                count: self.image_count,
            })
    }

    /// The `D2Array` view for an image index.
    pub fn array_view(&self, image_index: u32) -> Result<&TextureView, XrGpuError> {
        self.array_views
            .get(image_index as usize)
            .ok_or(XrGpuError::ImageIndexOutOfRange {
                index: image_index,
                count: self.image_count,
            })
    }

    /// The `D2` view for an image index and array layer.
    pub fn layer_view(&self, image_index: u32, layer: u32) -> Result<&TextureView, XrGpuError> {
        if image_index >= self.image_count || layer >= self.array_size {
            return Err(XrGpuError::ImageIndexOutOfRange {
                index: image_index,
                count: self.image_count,
            });
        }
        let slot = image_index as usize * self.array_size as usize + layer as usize;
        self.layer_views
            .get(slot)
            .ok_or(XrGpuError::ImageIndexOutOfRange {
                index: image_index,
                count: self.image_count,
            })
    }

    /// The index of the currently acquired (or waited) image, if any.
    pub fn image_index(&self) -> Option<u32> {
        match self.state {
            AcquireState::Idle | AcquireState::Broken => None,
            AcquireState::Acquired(index) | AcquireState::Waited(index) => Some(index),
        }
    }

    /// Whether this swapchain can still be used for acquire/wait/release.
    ///
    /// Becomes `false` after a failed `wait_image` or `release_image`; the
    /// caller must then destroy and recreate the swapchain.
    pub fn is_usable(&self) -> bool {
        !matches!(self.state, AcquireState::Broken)
    }

    pub(crate) fn broken_error(&self) -> XrGpuError {
        XrGpuError::SwapchainState(
            "swapchain is unusable after a failed wait_image/release_image or wait timeout; recreate it".into(),
        )
    }

    /// Mark the swapchain unusable without touching the OpenXR swapchain.
    ///
    /// Used by the frame driver when an acquired image cannot be waited for or
    /// safely released (for example repeated `XR_TIMEOUT_EXPIRED` while the
    /// image is still only acquired); all later acquire/wait/release calls
    /// return [`XrGpuError::SwapchainState`] until the caller recreates it.
    pub(crate) fn mark_broken(&mut self) {
        self.state = AcquireState::Broken;
    }

    /// Acquire the next swapchain image without waiting for the compositor.
    ///
    /// Returns the image index into [`Self::textures`] /
    /// [`Self::array_views`] / [`Self::layer_views`].
    pub fn acquire_image(&mut self) -> Result<u32, XrGpuError> {
        match self.state {
            AcquireState::Idle => {}
            AcquireState::Acquired(_) | AcquireState::Waited(_) => {
                return Err(XrGpuError::SwapchainState(
                    "acquire_image called while an image is already acquired".into(),
                ));
            }
            AcquireState::Broken => return Err(self.broken_error()),
        }
        let index = raw_acquire_swapchain_image(&mut self.swapchain)?;
        let count = self.image_count;
        if index >= count {
            // OpenXR should never hand back an out-of-range index; try to
            // wait and release it before surfacing the error so the swapchain
            // is not wedged. Never release without a successful wait.
            match raw_wait_swapchain_image(&mut self.swapchain, openxr::Duration::INFINITE) {
                openxr::sys::Result::SUCCESS => {
                    if raw_release_swapchain_image(&mut self.swapchain)
                        != openxr::sys::Result::SUCCESS
                    {
                        self.state = AcquireState::Broken;
                    }
                }
                _ => self.state = AcquireState::Broken,
            }
            return Err(XrGpuError::ImageIndexOutOfRange { index, count });
        }
        self.state = AcquireState::Acquired(index);
        Ok(index)
    }

    /// Wait for the acquired image to become available for rendering.
    ///
    /// Calls `xrWaitSwapchainImage` directly instead of `openxr`'s wrapper,
    /// because that wrapper treats every non-negative `XrResult` as success
    /// and would mark a positive `XR_TIMEOUT_EXPIRED` result as waited. On
    /// `XR_TIMEOUT_EXPIRED` the swapchain stays in the acquired state and
    /// returns [`WaitImageOutcome::TimeoutExpired`], so the caller may retry
    /// `wait_image`. On any other error the swapchain is marked unusable (the
    /// image cannot be released without a successful wait) and the first
    /// failure is reported as [`XrGpuError::SwapchainState`] so callers know to
    /// recreate it; the underlying OpenXR result is included in the message.
    pub fn wait_image(
        &mut self,
        timeout: openxr::Duration,
    ) -> Result<WaitImageOutcome, XrGpuError> {
        match self.state {
            AcquireState::Acquired(index) => {
                let result = raw_wait_swapchain_image(&mut self.swapchain, timeout);
                match wait_state_transition(self.state, index, result) {
                    Ok((next_state, outcome)) => {
                        self.state = next_state;
                        Ok(outcome)
                    }
                    Err(error) => Err(mark_broken_after_failure(
                        &mut self.state,
                        "xrWaitSwapchainImage",
                        error,
                    )),
                }
            }
            AcquireState::Idle => Err(XrGpuError::SwapchainState(
                "wait_image called before acquire_image".into(),
            )),
            AcquireState::Waited(_) => Err(XrGpuError::SwapchainState(
                "wait_image called while the acquired image is already waited".into(),
            )),
            AcquireState::Broken => Err(self.broken_error()),
        }
    }

    /// Release the waited image back to the compositor.
    ///
    /// If OpenXR reports an error, the swapchain is marked unusable and the
    /// first failure is reported as [`XrGpuError::SwapchainState`] so callers
    /// know to recreate it; the underlying OpenXR result is included in the
    /// message. Uses the raw `xrReleaseSwapchainImage` entry point to match the
    /// raw wait/acquire path (no `openxr` wrapper `waited` flag).
    pub fn release_image(&mut self) -> Result<(), XrGpuError> {
        match self.state {
            AcquireState::Waited(_) => {
                let result = raw_release_swapchain_image(&mut self.swapchain);
                if result == openxr::sys::Result::SUCCESS {
                    self.state = AcquireState::Idle;
                    Ok(())
                } else {
                    Err(mark_broken_after_failure(
                        &mut self.state,
                        "xrReleaseSwapchainImage",
                        result,
                    ))
                }
            }
            AcquireState::Idle => Err(XrGpuError::SwapchainState(
                "release_image called before acquire_image".into(),
            )),
            AcquireState::Acquired(_) => Err(XrGpuError::SwapchainState(
                "release_image called before wait_image".into(),
            )),
            AcquireState::Broken => Err(self.broken_error()),
        }
    }

    /// Acquire the next image and wait for it.
    ///
    /// Repeated `XR_TIMEOUT_EXPIRED` results with `Duration::INFINITE` are
    /// bounded by [`MAX_WAIT_IMAGE_TIMEOUTS`] attempts and
    /// [`WAIT_IMAGE_TIMEOUT_BUDGET`], yielding between retries. If the budget
    /// is exhausted the image was never waited, so it is not released: the
    /// swapchain is marked `Broken` and [`XrGpuError::SwapchainState`] is
    /// returned for the caller to recreate it.
    pub fn acquire(&mut self) -> Result<u32, XrGpuError> {
        let index = self.acquire_image()?;
        let wait_started = Instant::now();
        let mut timeout_count = 0u32;
        loop {
            match self.wait_image(openxr::Duration::INFINITE)? {
                WaitImageOutcome::Ready => return Ok(index),
                WaitImageOutcome::TimeoutExpired => {
                    timeout_count = timeout_count.saturating_add(1);
                    let elapsed = wait_started.elapsed();
                    if wait_timeout_exhausted(timeout_count, elapsed) {
                        return Err(mark_broken_after_failure(
                            &mut self.state,
                            "xrWaitSwapchainImage (acquire)",
                            openxr::sys::Result::TIMEOUT_EXPIRED,
                        ));
                    }
                    std::thread::yield_now();
                }
            }
        }
    }

    /// Release the currently waited image back to the compositor.
    pub fn release(&mut self) -> Result<(), XrGpuError> {
        self.release_image()
    }

    /// Wait for all GPU work submitted to this swapchain's device to finish.
    ///
    /// This is a fence/idle barrier (`Device::poll(PollType::Wait)`) over the
    /// wgpu device that owns the swapchain images. The frame driver calls it
    /// after `wait_image` and before sampling input/views; [`Drop`] calls it
    /// before destroying OpenXR resources, so a callback that left GPU work in
    /// flight can never outlive the OpenXR swapchain or its images.
    pub fn wait_gpu_idle(&self) -> Result<(), XrGpuError> {
        self._device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|error| XrGpuError::Hal(format!("wgpu Device::poll(Wait): {error}")))
    }

    /// The raw Vulkan `VkImage` handle wrapped at `image_index`.
    ///
    /// # Safety
    ///
    /// The image belongs to OpenXR and is only valid while this swapchain
    /// lives; it must not be used outside the acquire/wait/release window
    /// required by OpenXR.
    pub unsafe fn raw_vk_image(&self, image_index: u32) -> Result<vk::Image, XrGpuError> {
        let texture = self.texture(image_index)?;
        // SAFETY: caller guarantees `texture` is a valid wrapped texture.
        let hal_texture = unsafe { texture.as_hal::<Vulkan>() }.ok_or_else(|| {
            XrGpuError::GraphicsUnavailable("wrapped swapchain texture is not Vulkan-backed".into())
        })?;
        // SAFETY: the hal texture was created from an OpenXR VkImage and is
        // kept alive by `self.textures`.
        Ok(unsafe { hal_texture.raw_handle() })
    }
}

impl Drop for XrStereoSwapchain {
    fn drop(&mut self) {
        // Make sure any GPU work submitted against these images (for example
        // by a per-eye callback that returned without draining) completes
        // before Rust drops the textures/views, then the OpenXR swapchain,
        // then `_device` (field declaration order). Waiting here while all
        // fields are still alive guarantees the device cannot be destroyed
        // before the swapchain.
        if let Err(error) = self.wait_gpu_idle() {
            log::error!("failed to wait for GPU idle while dropping XR swapchain: {error}");
        }
    }
}

impl std::fmt::Debug for XrStereoSwapchain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XrStereoSwapchain")
            .field("format", &self.format)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("array_size", &self.array_size)
            .field("image_count", &self.image_count)
            .field("image_index", &self.image_index())
            .finish()
    }
}

#[cfg(test)]
mod vr_format_tests {
    use super::*;
    use wgpu::TextureFormat::*;

    // Raw Vulkan VkFormat values from the Vulkan specification.
    const VK_RGBA8_UNORM: u32 = 37;
    const VK_BGRA8_UNORM: u32 = 44;
    const VK_RGBA8_SRGB: u32 = 43;
    const VK_BGRA8_SRGB: u32 = 50;

    #[test]
    fn picks_bgra8_unorm_when_offered_and_preferred() {
        assert_eq!(
            negotiate_vr_format(&[VK_RGBA8_UNORM, VK_BGRA8_UNORM], Bgra8Unorm).unwrap(),
            (VK_BGRA8_UNORM, Bgra8Unorm)
        );
    }

    #[test]
    fn respects_a_supported_unorm_preference() {
        assert_eq!(
            negotiate_vr_format(&[VK_BGRA8_UNORM, VK_RGBA8_UNORM], Rgba8Unorm).unwrap(),
            (VK_RGBA8_UNORM, Rgba8Unorm)
        );
    }

    #[test]
    fn falls_back_to_rgba8_unorm_when_bgra_is_absent() {
        assert_eq!(
            negotiate_vr_format(&[VK_BGRA8_SRGB, VK_RGBA8_UNORM], Bgra8Unorm).unwrap(),
            (VK_RGBA8_UNORM, Rgba8Unorm)
        );
    }

    #[test]
    fn never_returns_srgb_while_unorm_is_offered() {
        assert_eq!(
            negotiate_vr_format(
                &[VK_BGRA8_SRGB, VK_RGBA8_SRGB, VK_BGRA8_UNORM],
                Bgra8UnormSrgb
            )
            .unwrap(),
            (VK_BGRA8_UNORM, Bgra8Unorm)
        );
        assert_eq!(
            negotiate_vr_format(&[VK_RGBA8_SRGB, VK_RGBA8_UNORM], Rgba8UnormSrgb).unwrap(),
            (VK_RGBA8_UNORM, Rgba8Unorm)
        );
    }

    #[test]
    fn ignores_unknown_formats_around_a_valid_one() {
        assert_eq!(
            negotiate_vr_format(&[9999, VK_RGBA8_SRGB, VK_RGBA8_UNORM, u32::MAX], Bgra8Unorm)
                .unwrap(),
            (VK_RGBA8_UNORM, Rgba8Unorm)
        );
    }

    #[test]
    fn srgb_only_runtime_reports_that_render_eye_must_change() {
        let error = negotiate_vr_format(&[VK_BGRA8_SRGB, VK_RGBA8_SRGB], Bgra8Unorm)
            .expect_err("sRGB-only runtime cannot satisfy render_eye's non-sRGB frame format");
        assert!(matches!(
            error,
            XrGpuError::NoVrUnormFormat {
                preferred: Bgra8Unorm,
                ..
            }
        ));
        let message = error.to_string();
        assert!(message.contains("render_eye"), "{message}");
        assert!(message.contains("sRGB"), "{message}");
        assert!(message.contains("convert"), "{message}");
    }

    #[test]
    fn unknown_only_or_empty_runtime_formats_are_rejected() {
        assert!(matches!(
            negotiate_vr_format(&[9999, 12345], Bgra8Unorm),
            Err(XrGpuError::NoVrUnormFormat { .. })
        ));
        assert!(matches!(
            negotiate_vr_format(&[], Bgra8Unorm),
            Err(XrGpuError::NoVrUnormFormat { .. })
        ));
    }

    #[test]
    fn srgb_preference_is_normalized_to_unorm_and_never_returned() {
        let (vk, format) = negotiate_vr_format(
            &[VK_RGBA8_SRGB, VK_RGBA8_UNORM, VK_BGRA8_UNORM],
            Bgra8UnormSrgb,
        )
        .unwrap();
        assert_eq!((vk, format), (VK_BGRA8_UNORM, Bgra8Unorm));
        assert!(!format.is_srgb());
    }
}

#[cfg(test)]
mod geometry_and_format_tests {
    use super::*;
    use wgpu::Features;
    use wgpu::TextureFormat::*;

    fn adapter_features(allowed_usages: wgpu::TextureUsages) -> wgpu::TextureFormatFeatures {
        wgpu::TextureFormatFeatures {
            allowed_usages,
            flags: wgpu::TextureFormatFeatureFlags::empty(),
        }
    }

    #[test]
    fn geometry_rejects_zero_and_out_of_limit_sizes() {
        let limits = wgpu::Limits {
            max_texture_dimension_2d: 4096,
            max_texture_array_layers: 4,
            ..Default::default()
        };
        for (w, h, array) in [(0, 64, 2), (64, 0, 2), (64, 64, 0), (0, 0, 0)] {
            let error = validate_swapchain_geometry(w, h, array, &limits)
                .expect_err("zero swapchain geometry must be rejected");
            assert!(matches!(
                error,
                XrGpuError::InvalidSwapchainGeometry {
                    width,
                    height,
                    array_size,
                } if width == w && height == h && array_size == array
            ));
        }
        validate_swapchain_geometry(1024, 2048, 2, &limits).unwrap();

        let too_wide = validate_swapchain_geometry(4097, 64, 1, &limits)
            .expect_err("width above max_texture_dimension_2d must be rejected");
        assert!(matches!(
            too_wide,
            XrGpuError::SwapchainGeometryUnsupported { width: 4097, .. }
        ));
        assert!(too_wide.to_string().contains("max_texture_dimension_2d"));

        let too_tall = validate_swapchain_geometry(64, 4097, 1, &limits)
            .expect_err("height above max_texture_dimension_2d must be rejected");
        assert!(matches!(
            too_tall,
            XrGpuError::SwapchainGeometryUnsupported { height: 4097, .. }
        ));

        let too_many_layers = validate_swapchain_geometry(64, 64, 5, &limits)
            .expect_err("array_size above max_texture_array_layers must be rejected");
        assert!(matches!(
            too_many_layers,
            XrGpuError::SwapchainGeometryUnsupported { array_size: 5, .. }
        ));
        assert!(
            too_many_layers
                .to_string()
                .contains("max_texture_array_layers")
        );
    }

    #[test]
    fn geometry_rejects_values_outside_i32_driver_limits() {
        let huge = wgpu::Limits {
            max_texture_dimension_2d: u32::MAX,
            max_texture_array_layers: u32::MAX,
            ..Default::default()
        };
        let too_big = i32::MAX as u32 + 1;
        for (w, h, array) in [(too_big, 64, 1), (64, too_big, 1), (64, 64, too_big)] {
            let error = validate_swapchain_geometry(w, h, array, &huge)
                .expect_err("geometry above i32::MAX must be rejected");
            assert!(matches!(
                error,
                XrGpuError::SwapchainGeometryUnsupported { .. }
            ));
            assert!(error.to_string().contains("i32"), "{error}");
        }
        validate_swapchain_geometry(i32::MAX as u32, 64, 1, &huge).unwrap();
    }

    #[test]
    fn format_validation_checks_required_features_and_real_usages() {
        let both = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        for format in [Bgra8Unorm, Rgba8Unorm, Bgra8UnormSrgb] {
            let guaranteed = format.guaranteed_format_features(Features::empty());
            assert!(
                validate_swapchain_format_with_features(
                    format,
                    Features::empty(),
                    guaranteed,
                    false,
                )
                .is_ok()
            );
        }

        // 16-bit unorm needs TEXTURE_FORMAT_16BIT_NORM, and even then its
        // guaranteed WebGPU usages exclude RENDER_ATTACHMENT.
        assert!(matches!(
            validate_swapchain_format_with_features(
                Rgba16Unorm,
                Features::empty(),
                adapter_features(both),
                true,
            ),
            Err(XrGpuError::SwapchainFormatUnsupported { .. })
        ));
        assert!(matches!(
            validate_swapchain_format_with_features(
                Rgba16Unorm,
                Features::TEXTURE_FORMAT_16BIT_NORM,
                adapter_features(both),
                false,
            ),
            Err(XrGpuError::SwapchainFormatUnsupported { .. })
        ));
        // Enabling TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES uses the adapter's
        // real format features instead of skipping validation: if the adapter
        // cannot render/sample the format, it is still rejected.
        let adapter_no_color = adapter_features(wgpu::TextureUsages::TEXTURE_BINDING);
        let error = validate_swapchain_format_with_features(
            Rgba16Unorm,
            Features::TEXTURE_FORMAT_16BIT_NORM
                | Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            adapter_no_color,
            true,
        )
        .expect_err("adapter-specific features must still require RENDER_ATTACHMENT");
        assert!(matches!(
            error,
            XrGpuError::SwapchainFormatUnsupported { .. }
        ));
        assert!(error.to_string().contains("RENDER_ATTACHMENT"), "{error}");

        assert!(
            validate_swapchain_format_with_features(
                Rgba16Unorm,
                Features::TEXTURE_FORMAT_16BIT_NORM
                    | Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
                adapter_features(both),
                true,
            )
            .is_ok()
        );
    }

    #[test]
    fn wait_timeout_keeps_image_acquired_and_success_marks_waited() {
        let state = AcquireState::Acquired(3);

        // XR_TIMEOUT_EXPIRED is a positive result; unlike openxr's wrapper it
        // must not mark the image waited.
        let (next, outcome) =
            wait_state_transition(state, 3, openxr::sys::Result::TIMEOUT_EXPIRED).unwrap();
        assert_eq!(next, AcquireState::Acquired(3));
        assert_eq!(outcome, WaitImageOutcome::TimeoutExpired);

        // Retrying and succeeding transitions to Waited.
        let (next, outcome) =
            wait_state_transition(state, 3, openxr::sys::Result::SUCCESS).unwrap();
        assert_eq!(next, AcquireState::Waited(3));
        assert_eq!(outcome, WaitImageOutcome::Ready);

        // Errors are reported (caller marks the swapchain Broken).
        assert_eq!(
            wait_state_transition(state, 3, openxr::sys::Result::ERROR_SESSION_LOST),
            Err(openxr::sys::Result::ERROR_SESSION_LOST)
        );
    }

    #[test]
    fn first_wait_or_release_failure_marks_broken_and_returns_swapchain_state() {
        let mut state = AcquireState::Acquired(4);
        let failure = wait_state_transition(state, 4, openxr::sys::Result::ERROR_SESSION_LOST)
            .expect_err("session loss must fail the wait");
        let error = mark_broken_after_failure(&mut state, "xrWaitSwapchainImage", failure);
        assert_eq!(state, AcquireState::Broken);
        assert!(matches!(error, XrGpuError::SwapchainState(_)));
        assert!(error.to_string().contains("xrWaitSwapchainImage"));
        assert!(error.to_string().contains("recreate"));

        let mut state = AcquireState::Waited(2);
        let error = mark_broken_after_failure(
            &mut state,
            "xrReleaseSwapchainImage",
            openxr::sys::Result::ERROR_SESSION_LOST,
        );
        assert_eq!(state, AcquireState::Broken);
        assert!(matches!(error, XrGpuError::SwapchainState(_)));
        assert!(error.to_string().contains("xrReleaseSwapchainImage"));
    }

    #[test]
    fn acquire_timeout_budget_is_bounded_and_returns_swapchain_state() {
        assert!(!wait_timeout_exhausted(0, Duration::ZERO));
        assert!(!wait_timeout_exhausted(
            MAX_WAIT_IMAGE_TIMEOUTS - 1,
            Duration::from_millis(1)
        ));
        assert!(wait_timeout_exhausted(
            MAX_WAIT_IMAGE_TIMEOUTS,
            Duration::ZERO
        ));
        assert!(wait_timeout_exhausted(1, WAIT_IMAGE_TIMEOUT_BUDGET));

        let mut state = AcquireState::Acquired(0);
        let error = mark_broken_after_failure(
            &mut state,
            "xrWaitSwapchainImage (acquire)",
            openxr::sys::Result::TIMEOUT_EXPIRED,
        );
        assert_eq!(state, AcquireState::Broken);
        assert!(matches!(error, XrGpuError::SwapchainState(_)));
        assert!(error.to_string().contains("acquire"));
    }

    #[test]
    fn maps_vr_colour_usages_to_hal() {
        use wgpu::TextureUsages as U;
        use wgpu::wgt::TextureUses as H;

        let hal = map_texture_usage_to_hal(
            U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST,
        );
        assert_eq!(
            hal,
            H::COLOR_TARGET | H::RESOURCE | H::COPY_SRC | H::COPY_DST
        );
        assert_eq!(
            map_texture_usage_to_hal(U::RENDER_ATTACHMENT | U::TEXTURE_BINDING),
            H::COLOR_TARGET | H::RESOURCE
        );
        assert!(map_texture_usage_to_hal(U::empty()).is_empty());
    }
}
