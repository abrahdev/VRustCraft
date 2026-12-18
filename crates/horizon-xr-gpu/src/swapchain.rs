//! OpenXR swapchain creation and wrapping of its `VkImage`s as
//! [`wgpu::Texture`]s.
//!
//! OpenXR owns the swapchain images and their memory. Each image is wrapped
//! once with `wgpu-hal`'s `texture_from_raw` using a no-op drop callback and
//! [`wgpu::hal::vulkan::TextureMemory::External`], then adopted by wgpu with
//! `Device::create_texture_from_hal::<Vulkan>(..., TextureUses::UNINITIALIZED)`.
//! The no-op callback ensures wgpu never destroys an OpenXR-owned image.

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

fn validated_geometry(width: u32, height: u32, array_size: u32) -> Result<(u32, u32), XrGpuError> {
    if width == 0 || height == 0 || array_size == 0 {
        return Err(XrGpuError::InvalidSwapchainGeometry {
            width,
            height,
            array_size,
        });
    }
    Ok((width, height))
}

/// Reject formats the wgpu device cannot use for an OpenXR swapchain image
/// (`RENDER_ATTACHMENT | TEXTURE_BINDING`).
fn validate_swapchain_format(
    format: wgpu::TextureFormat,
    features: wgpu::Features,
) -> Result<(), XrGpuError> {
    let required = format.required_features();
    if !features.contains(required) {
        return Err(XrGpuError::SwapchainFormatUnsupported {
            format,
            reason: format!("requires wgpu feature(s) {required:?} which are not enabled"),
        });
    }
    let needed = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let guaranteed = format.guaranteed_format_features(features);
    if !guaranteed.allowed_usages.contains(needed)
        && !features.contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
    {
        return Err(XrGpuError::SwapchainFormatUnsupported {
            format,
            reason: format!(
                "does not guarantee {needed:?} (guaranteed usages: {:?}); enable TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES if the adapter supports rendering to it",
                guaranteed.allowed_usages
            ),
        });
    }
    Ok(())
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
pub struct XrStereoSwapchain {
    /// One wgpu texture per OpenXR swapchain image.
    textures: Vec<Texture>,
    /// One `D2Array` view per swapchain image (multiview render target).
    array_views: Vec<TextureView>,
    /// One `D2` view per (image, array layer), image-major.
    layer_views: Vec<TextureView>,
    /// The underlying OpenXR swapchain (declared after the views so it is
    /// destroyed after them).
    pub swapchain: openxr::Swapchain<openxr::Vulkan>,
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
    /// Zero `width`, `height` or `array_size` is rejected with
    /// [`XrGpuError::InvalidSwapchainGeometry`].
    ///
    /// The negotiated format is validated against `device.features()`: a
    /// format whose required features (for example `TEXTURE_FORMAT_16BIT_NORM`
    /// for `Rgba16Unorm`) are not enabled, or that does not guarantee
    /// `RENDER_ATTACHMENT | TEXTURE_BINDING` on this device, fails with
    /// [`XrGpuError::SwapchainFormatUnsupported`] instead of returning a
    /// swapchain whose textures wgpu would later reject.
    ///
    /// For VR rendering through `Renderer::render_eye`, use [`Self::create_vr`]
    /// instead: it negotiates a non-sRGB UNORM format that matches the
    /// renderer's frame format, while this constructor keeps its historical
    /// fallback to any known runtime format.
    pub fn create(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        array_size: u32,
    ) -> Result<Self, XrGpuError> {
        let (width, height) = validated_geometry(width, height, array_size)?;
        let runtime_formats = session.enumerate_swapchain_formats()?;
        let vk_format = negotiate_vk_format(format, &runtime_formats)?;
        let actual_format =
            vk_format_to_wgpu(vk_format).ok_or(XrGpuError::UnsupportedFormat(format))?;
        Self::create_with_format(
            session,
            device,
            width,
            height,
            array_size,
            vk_format,
            actual_format,
        )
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
    pub fn create_vr(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        preferred_format: wgpu::TextureFormat,
        array_size: u32,
    ) -> Result<Self, XrGpuError> {
        let (width, height) = validated_geometry(width, height, array_size)?;
        let runtime_formats = session.enumerate_swapchain_formats()?;
        let (vk_format, actual_format) = negotiate_vr_format(&runtime_formats, preferred_format)?;
        if actual_format.is_srgb() {
            return Err(XrGpuError::NoVrUnormFormat {
                preferred: preferred_format,
                offered: runtime_formats,
            });
        }
        Self::create_with_format(
            session,
            device,
            width,
            height,
            array_size,
            vk_format,
            actual_format,
        )
    }

    fn create_with_format(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        array_size: u32,
        vk_format: u32,
        actual_format: wgpu::TextureFormat,
    ) -> Result<Self, XrGpuError> {
        let (width, height) = validated_geometry(width, height, array_size)?;
        validate_swapchain_format(actual_format, device.features())?;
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

    fn broken_error(&self) -> XrGpuError {
        XrGpuError::SwapchainState(
            "swapchain is unusable after a failed wait_image or release_image; recreate it".into(),
        )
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
        let index = self.swapchain.acquire_image()?;
        let count = self.image_count;
        if index >= count {
            // OpenXR should never hand back an out-of-range index; try to
            // wait and release it before surfacing the error so the swapchain
            // is not wedged. Never call release_image without a successful
            // wait_image (openxr's wrapper asserts on that ordering).
            match self.swapchain.wait_image(openxr::Duration::INFINITE) {
                Ok(()) => {
                    if self.swapchain.release_image().is_err() {
                        self.state = AcquireState::Broken;
                    }
                }
                Err(_) => self.state = AcquireState::Broken,
            }
            return Err(XrGpuError::ImageIndexOutOfRange { index, count });
        }
        self.state = AcquireState::Acquired(index);
        Ok(index)
    }

    /// Wait for the acquired image to become available for rendering.
    ///
    /// If OpenXR reports an error, the swapchain is marked unusable: the
    /// underlying `openxr::Swapchain` did not record the image as waited, so
    /// it cannot be released and the swapchain must be recreated rather than
    /// leaving it permanently stuck in the acquired state.
    pub fn wait_image(&mut self, timeout: openxr::Duration) -> Result<(), XrGpuError> {
        match self.state {
            AcquireState::Acquired(index) => match self.swapchain.wait_image(timeout) {
                Ok(()) => {
                    self.state = AcquireState::Waited(index);
                    Ok(())
                }
                Err(error) => {
                    self.state = AcquireState::Broken;
                    Err(error.into())
                }
            },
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
    /// If OpenXR reports an error, the swapchain is marked unusable and must
    /// be recreated.
    pub fn release_image(&mut self) -> Result<(), XrGpuError> {
        match self.state {
            AcquireState::Waited(_) => match self.swapchain.release_image() {
                Ok(()) => {
                    self.state = AcquireState::Idle;
                    Ok(())
                }
                Err(error) => {
                    self.state = AcquireState::Broken;
                    Err(error.into())
                }
            },
            AcquireState::Idle => Err(XrGpuError::SwapchainState(
                "release_image called before acquire_image".into(),
            )),
            AcquireState::Acquired(_) => Err(XrGpuError::SwapchainState(
                "release_image called before wait_image".into(),
            )),
            AcquireState::Broken => Err(self.broken_error()),
        }
    }

    /// Acquire the next image and wait for it with an infinite timeout.
    pub fn acquire(&mut self) -> Result<u32, XrGpuError> {
        let index = self.acquire_image()?;
        self.wait_image(openxr::Duration::INFINITE)?;
        Ok(index)
    }

    /// Release the currently waited image back to the compositor.
    pub fn release(&mut self) -> Result<(), XrGpuError> {
        self.release_image()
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

    #[test]
    fn geometry_rejects_zero_width_height_and_array_size() {
        for (w, h, array) in [(0, 64, 2), (64, 0, 2), (64, 64, 0), (0, 0, 0)] {
            let error = validated_geometry(w, h, array)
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
        assert_eq!(validated_geometry(1024, 2048, 2).unwrap(), (1024, 2048));
    }

    #[test]
    fn format_validation_checks_required_features_and_usage() {
        assert!(validate_swapchain_format(Bgra8Unorm, Features::empty()).is_ok());
        assert!(validate_swapchain_format(Rgba8Unorm, Features::empty()).is_ok());
        assert!(validate_swapchain_format(Bgra8UnormSrgb, Features::empty()).is_ok());

        // 16-bit unorm needs TEXTURE_FORMAT_16BIT_NORM, and even then its
        // guaranteed WebGPU usages exclude RENDER_ATTACHMENT unless adapter
        // specific format features are enabled.
        assert!(matches!(
            validate_swapchain_format(Rgba16Unorm, Features::empty()),
            Err(XrGpuError::SwapchainFormatUnsupported { .. })
        ));
        assert!(matches!(
            validate_swapchain_format(Rgba16Unorm, Features::TEXTURE_FORMAT_16BIT_NORM),
            Err(XrGpuError::SwapchainFormatUnsupported { .. })
        ));
        assert!(
            validate_swapchain_format(
                Rgba16Unorm,
                Features::TEXTURE_FORMAT_16BIT_NORM
                    | Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            )
            .is_ok()
        );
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
