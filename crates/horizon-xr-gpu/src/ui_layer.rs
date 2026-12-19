//! 2D OpenXR UI swapchain and `CompositionLayerQuad` support.
//!
//! This module is the GPU/OpenXR building block for spatial UI in a quad
//! composition layer. It sits beside the stereo projection path and does not
//! change [`crate::XrFrameDriver`] yet:
//!
//! - [`XrUiSwapchain`] creates an OpenXR swapchain with `array_size = 1` and a
//!   non-sRGB UNORM format (`Bgra8Unorm` or `Rgba8Unorm`) on the same
//!   `XrSession<Vulkan>`, `wgpu::Device` and `wgpu::Adapter` as the stereo
//!   swapchain. It reuses [`XrStereoSwapchain`] internally (OpenXR-owned images
//!   wrapped with `TextureMemory::External`, no-op drop callback, `D2` views,
//!   GPU-idle wait in `Drop`, and OpenXR swapchain destroyed before the wgpu
//!   device clone), so the unsafe image/device lifetime contract stays in one
//!   place.
//! - [`UiQuadLayer`] validates the quad's physical size and pose (finite
//!   position and finite, non-zero quaternion; the pose is normalised to unit
//!   length for OpenXR).
//! - [`UiSubImage`] describes the full swapchain image at array index `0`
//!   (`offset = (0, 0)`, `extent = swapchain width/height`) and [`build_ui_quad_layer`]
//!   assembles the `openxr::CompositionLayerQuad` the driver submits next to
//!   its projection layer.
//!
//! # Integration with `XrFrameDriver` (T3b, without changing `driver.rs` yet)
//!
//! 1. **Create** (after the stereo swapchain, on the same session/device/adapter):
//!
//!    ```ignore
//!    // SAFETY: same session/device/adapter contract as XrStereoSwapchain::create_vr.
//!    let ui_swapchain = unsafe {
//!        XrUiSwapchain::create(
//!            &session.session,
//!            &device,
//!            &adapter,
//!            ui_width,
//!            ui_height,
//!            wgpu::TextureFormat::Bgra8Unorm,
//!        )
//!    }?;
//!    // World-anchored panel: pose is the panel centre in the driver's STAGE
//!    // space (or LOCAL if the driver fell back), in metres.
//!    let mut ui_layer = UiQuadLayer::from_quat_pos(
//!        1.6,
//!        0.9,
//!        world_orientation,
//!        world_position,
//!    )?;
//!    ```
//!
//!    `UiQuadLayer::new(width_m, height_m, pose)` also accepts an
//!    `openxr::Posef` directly. The pose is interpreted in whichever
//!    `openxr::Space` is passed to [`build_ui_quad_layer`]:
//!
//!    - [`UiQuadSpace::Stage`] / [`UiQuadSpace::Local`]: pass the driver's
//!      `STAGE` space (or its `LOCAL` fallback) and a pose resolved in that
//!      space (panel centre in world/stage coordinates).
//!    - [`UiQuadSpace::View`]: head-locked quad. Create a separate `VIEW`
//!      space with `UiQuadSpace::View.reference_space_type()` and pass a pose
//!      **already relative to the view/head** (for example horizon-vr-ui's
//!      `QuadSpace::View` pose `head_pose.inverse().compose(world_pose)`, or
//!      a head-local offset such as `(0, 0, -1.5)`), never a stage/world pose:
//!
//!      ```ignore
//!      let view_space = session.session.create_reference_space(
//!          UiQuadSpace::View.reference_space_type(),
//!          openxr::Posef::IDENTITY,
//!      )?;
//!      let head_locked_layer = UiQuadLayer::from_quat_pos(
//!          1.6,
//!          0.9,
//!          head_relative_orientation,
//!          head_relative_position,
//!      )?;
//!      let quad = build_ui_quad_layer(&head_locked_layer, &view_space, &ui_swapchain)?;
//!      ```
//!
//!    [`UiQuadSpace::reference_space_type`] maps the pure space choice from
//!    `horizon-vr-ui`'s `QuadSpace` to OpenXR's `XrReferenceSpaceType`.
//! 2. **Frame acquisition**: on a rendered frame, after `xrWaitFrame` /
//!    `xrBeginFrame`, acquire and wait the UI image with the same raw
//!    timeout/outcome handling as the stereo swapchain:
//!
//!    ```ignore
//!    let ui_index = ui_swapchain.acquire_image()?;
//!    loop {
//!        match ui_swapchain.wait_image(openxr::Duration::INFINITE)? {
//!            WaitImageOutcome::Ready => break,
//!            WaitImageOutcome::TimeoutExpired => continue,
//!        }
//!    }
//!    ui_swapchain.wait_gpu_idle()?;
//!    ```
//!
//!    On `TimeoutExpired` the image stays acquired (`Acquired`) so the caller
//!    retries; on any other wait/release error the swapchain becomes unusable
//!    (`is_usable() == false`), the image must not be released, and the caller
//!    recreates it, matching [`XrStereoSwapchain`].
//! 3. **Render**: pass `ui_swapchain.texture(ui_index)` / `ui_swapchain.view(ui_index)`
//!    (a `D2` `TextureView` of the single layer) to the frame callback or game
//!    so the existing Starling screens/HUD render into the UI swapchain image
//!    during the same XR frame.
//! 4. **Release**: wait for the GPU to finish writing the UI image
//!    (`ui_swapchain.wait_gpu_idle()`) and then `ui_swapchain.release_image()`.
//!    An image is never released before a successful wait, and any abort path
//!    that waited an image must wait GPU idle and release it before ending the
//!    frame.
//! 5. **Submit**: build the quad after acquiring/releasing the UI image:
//!
//!    ```ignore
//!    let quad = build_ui_quad_layer(&ui_layer, &self.space, &self.ui_swapchain)?;
//!    // Projection first, UI quad second so the UI draws over the world
//!    // (OpenXR composites layers in array order, painter's algorithm).
//!    let layers: [&openxr::CompositionLayerBase<'_, openxr::Vulkan>; 2] =
//!        [&projection_layer, &quad];
//!    self.session.frame_stream.end(
//!        predicted_display_time,
//!        self.blend_mode,
//!        &layers,
//!    )?;
//!    ```
//!
//!    The returned `CompositionLayerQuad<'_>` borrows `space` and
//!    `XrUiSwapchain` for its lifetime; keep both alive until `end` returns.
//!    `UiQuadLayer` can be rebuilt or its pose updated each frame before
//!    calling `build_ui_quad_layer`.
//!
//! Store the UI swapchain in the driver so it is dropped before `XrSession`
//! (and its `wgpu::Device` clone inside keeps the `VkDevice` alive through the
//! OpenXR swapchain drop, as `XrStereoSwapchain` already does). Recreate it
//! when `XrGpuError::SwapchainState` or a wait/release failure leaves it
//! unusable.

use openxr::{
    CompositionLayerFlags, CompositionLayerQuad, Extent2Df, EyeVisibility, Posef, Rect2Di,
};
use wgpu::{Texture, TextureFormat, TextureView};

use crate::XrGpuError;
use crate::swapchain::{WaitImageOutcome, XrStereoSwapchain};

/// Smallest physical UI quad side accepted, in metres.
///
/// Matches `horizon_vr_ui::MIN_QUAD_SIZE_M`; this crate intentionally does not
/// depend on `horizon-vr-ui` so the GPU bridge stays below the pure UI layer.
pub const MIN_UI_QUAD_SIZE_M: f32 = 0.01;
/// Largest physical UI quad side accepted, in metres (matches `horizon_vr_ui::MAX_QUAD_SIZE_M`).
pub const MAX_UI_QUAD_SIZE_M: f32 = 20.0;
/// Largest UI swapchain dimension accepted, in pixels (matches
/// `horizon_vr_ui::MAX_QUAD_PIXEL_DIMENSION`).
pub const MAX_UI_PIXEL_DIMENSION: u32 = 4096;
/// Relative tolerance when comparing physical and swapchain aspect ratios
/// (matches `horizon_vr_ui::DEFAULT_ASPECT_TOLERANCE`).
pub const DEFAULT_UI_ASPECT_TOLERANCE: f32 = 0.01;
/// Preferred UI swapchain format: a non-sRGB UNORM 8-bit format that works as
/// a wgpu render target and samples cleanly as a quad layer.
pub const DEFAULT_UI_FORMAT: TextureFormat = TextureFormat::Bgra8Unorm;

/// OpenXR reference space a UI quad pose is expressed in.
///
/// Mirrors `horizon_vr_ui::QuadSpace` and maps each choice to its OpenXR
/// `XrReferenceSpaceType`. The caller owns the actual `openxr::Space` and must
/// pass one created for the matching [`Self::reference_space_type`] to
/// [`build_ui_quad_layer`]:
///
/// - [`Self::Stage`] / [`Self::Local`]: the driver's `STAGE` space (or `LOCAL`
///   fallback); the pose is the quad centre in that space.
/// - [`Self::View`]: a `VIEW` space; the pose must already be relative to the
///   head/view (for example `head_pose.inverse().compose(world_pose)` from
///   `horizon-vr-ui`, or a head-local offset), not a stage/world pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiQuadSpace {
    /// `XR_REFERENCE_SPACE_TYPE_STAGE`: floor-level, roomscale stage space.
    Stage,
    /// `XR_REFERENCE_SPACE_TYPE_LOCAL`: local origin, not floor-locked.
    Local,
    /// `XR_REFERENCE_SPACE_TYPE_VIEW`: head/view space for a head-locked quad;
    /// the pose must already be relative to the view origin.
    View,
}

impl UiQuadSpace {
    /// OpenXR reference space type for this UI quad space.
    pub const fn reference_space_type(self) -> openxr::ReferenceSpaceType {
        match self {
            Self::Stage => openxr::ReferenceSpaceType::STAGE,
            Self::Local => openxr::ReferenceSpaceType::LOCAL,
            Self::View => openxr::ReferenceSpaceType::VIEW,
        }
    }
}

/// Errors validating a UI quad layer's size, pose, swapchain size or sub-image.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum UiLayerError {
    /// The quad width is not finite or outside `MIN_UI_QUAD_SIZE_M..=MAX_UI_QUAD_SIZE_M`.
    #[error("UI quad width {width_m} m must be finite and within {min}..={max} m")]
    WidthOutOfRange { width_m: f32, min: f32, max: f32 },
    /// The quad height is not finite or outside `MIN_UI_QUAD_SIZE_M..=MAX_UI_QUAD_SIZE_M`.
    #[error("UI quad height {height_m} m must be finite and within {min}..={max} m")]
    HeightOutOfRange { height_m: f32, min: f32, max: f32 },
    /// The pose has a non-finite position or a non-finite / zero quaternion.
    #[error(
        "UI quad pose must have a finite position and a finite, non-zero orientation quaternion"
    )]
    InvalidPose,
    /// The swapchain width or height is zero.
    #[error("UI swapchain size must be non-zero (got {width}x{height})")]
    InvalidImageSize { width: u32, height: u32 },
    /// The swapchain width or height exceeds [`MAX_UI_PIXEL_DIMENSION`].
    #[error("UI swapchain size {width}x{height} exceeds the {max}-pixel UI dimension limit")]
    ImageTooLarge { width: u32, height: u32, max: u32 },
    /// The sub-image array layer index does not fit the swapchain's `array_size`.
    #[error(
        "UI sub-image array index {image_array_index} is out of range for array_size {array_size}"
    )]
    InvalidArrayIndex {
        image_array_index: u32,
        array_size: u32,
    },
    /// The sub-image rectangle is negative, zero-sized, or extends outside the image.
    #[error(
        "UI image rect offset ({}, {}) extent {}x{} is invalid for a {width}x{height} swapchain image",
        image_rect.offset.x,
        image_rect.offset.y,
        image_rect.extent.width,
        image_rect.extent.height
    )]
    InvalidImageRect {
        image_rect: Rect2Di,
        width: u32,
        height: u32,
    },
    /// The physical aspect ratio differs too much from the swapchain's pixel aspect ratio.
    #[error(
        "UI quad physical aspect {physical_aspect} does not match swapchain aspect {texture_aspect} (tolerance {tolerance})"
    )]
    AspectMismatch {
        physical_aspect: f32,
        texture_aspect: f32,
        tolerance: f32,
    },
}

fn validate_quad_size(width_m: f32, height_m: f32) -> Result<(), UiLayerError> {
    if !width_m.is_finite() || !(MIN_UI_QUAD_SIZE_M..=MAX_UI_QUAD_SIZE_M).contains(&width_m) {
        return Err(UiLayerError::WidthOutOfRange {
            width_m,
            min: MIN_UI_QUAD_SIZE_M,
            max: MAX_UI_QUAD_SIZE_M,
        });
    }
    if !height_m.is_finite() || !(MIN_UI_QUAD_SIZE_M..=MAX_UI_QUAD_SIZE_M).contains(&height_m) {
        return Err(UiLayerError::HeightOutOfRange {
            height_m,
            min: MIN_UI_QUAD_SIZE_M,
            max: MAX_UI_QUAD_SIZE_M,
        });
    }
    Ok(())
}

fn validate_ui_image_size(width: u32, height: u32) -> Result<(), UiLayerError> {
    if width == 0 || height == 0 {
        return Err(UiLayerError::InvalidImageSize { width, height });
    }
    if width > MAX_UI_PIXEL_DIMENSION || height > MAX_UI_PIXEL_DIMENSION {
        return Err(UiLayerError::ImageTooLarge {
            width,
            height,
            max: MAX_UI_PIXEL_DIMENSION,
        });
    }
    Ok(())
}

/// Validate and normalise an OpenXR pose for the UI quad.
///
/// The position must be finite and the orientation must be finite with a
/// finite, non-zero norm (so it can be normalised to the unit quaternion
/// OpenXR requires: runtimes reject poses whose orientation norm deviates by
/// more than 1%).
fn validated_pose(pose: Posef) -> Result<Posef, UiLayerError> {
    let position = pose.position;
    let orientation = pose.orientation;
    if !(position.x.is_finite() && position.y.is_finite() && position.z.is_finite()) {
        return Err(UiLayerError::InvalidPose);
    }
    if !(orientation.x.is_finite()
        && orientation.y.is_finite()
        && orientation.z.is_finite()
        && orientation.w.is_finite())
    {
        return Err(UiLayerError::InvalidPose);
    }
    let length_squared = orientation.x * orientation.x
        + orientation.y * orientation.y
        + orientation.z * orientation.z
        + orientation.w * orientation.w;
    if !length_squared.is_finite() || length_squared <= 1e-12 {
        return Err(UiLayerError::InvalidPose);
    }
    let inverse_length = length_squared.sqrt().recip();
    if !inverse_length.is_finite() {
        return Err(UiLayerError::InvalidPose);
    }
    Ok(Posef {
        orientation: openxr::Quaternionf {
            x: orientation.x * inverse_length,
            y: orientation.y * inverse_length,
            z: orientation.z * inverse_length,
            w: orientation.w * inverse_length,
        },
        position,
    })
}

fn check_aspect(
    width_m: f32,
    height_m: f32,
    pixel_width: u32,
    pixel_height: u32,
) -> Result<(), UiLayerError> {
    let physical_aspect = width_m / height_m;
    let texture_aspect = pixel_width as f32 / pixel_height as f32;
    let difference = (physical_aspect - texture_aspect).abs();
    if difference > DEFAULT_UI_ASPECT_TOLERANCE * physical_aspect.max(texture_aspect) {
        return Err(UiLayerError::AspectMismatch {
            physical_aspect,
            texture_aspect,
            tolerance: DEFAULT_UI_ASPECT_TOLERANCE,
        });
    }
    Ok(())
}

/// Validate that the quad's physical aspect ratio matches a swapchain of
/// `pixel_width` x `pixel_height` pixels within [`DEFAULT_UI_ASPECT_TOLERANCE`].
pub fn validate_quad_aspect(
    width_m: f32,
    height_m: f32,
    pixel_width: u32,
    pixel_height: u32,
) -> Result<(), UiLayerError> {
    validate_quad_size(width_m, height_m)?;
    validate_ui_image_size(pixel_width, pixel_height)?;
    check_aspect(width_m, height_m, pixel_width, pixel_height)
}

/// Validate a sub-image rectangle against a swapchain image of `width` x
/// `height` pixels.
///
/// OpenXR rejects rectangles with negative offset, non-positive extent, or
/// pixels outside the swapchain image (`XR_ERROR_SWAPCHAIN_RECT_INVALID`).
pub fn validate_ui_image_rect(
    image_rect: Rect2Di,
    width: u32,
    height: u32,
) -> Result<(), UiLayerError> {
    validate_ui_image_size(width, height)?;
    if image_rect.offset.x < 0
        || image_rect.offset.y < 0
        || image_rect.extent.width <= 0
        || image_rect.extent.height <= 0
    {
        return Err(UiLayerError::InvalidImageRect {
            image_rect,
            width,
            height,
        });
    }
    let right = i64::from(image_rect.offset.x) + i64::from(image_rect.extent.width);
    let bottom = i64::from(image_rect.offset.y) + i64::from(image_rect.extent.height);
    if right > i64::from(width) || bottom > i64::from(height) {
        return Err(UiLayerError::InvalidImageRect {
            image_rect,
            width,
            height,
        });
    }
    Ok(())
}

/// Source of the OpenXR reference space attached to a UI quad layer.
///
/// Implemented for [`openxr::Space`]; the trait is public so tests and future
/// adapters can supply lightweight fakes without a live OpenXR session.
pub trait UiSpaceSource {
    /// Attach this reference space to a quad layer builder.
    fn attach_space<'a>(
        &'a self,
        quad: CompositionLayerQuad<'a, openxr::Vulkan>,
    ) -> CompositionLayerQuad<'a, openxr::Vulkan>;
}

impl UiSpaceSource for openxr::Space {
    fn attach_space<'a>(
        &'a self,
        quad: CompositionLayerQuad<'a, openxr::Vulkan>,
    ) -> CompositionLayerQuad<'a, openxr::Vulkan> {
        quad.space(self)
    }
}

/// Source of the OpenXR UI swapchain attached to a [`UiSubImage`].
///
/// Implemented for [`XrUiSwapchain`]; the trait is public so tests can supply
/// lightweight fakes and exercise validation without a live OpenXR session.
pub trait UiSwapchainSource {
    /// Width of each swapchain image, in pixels.
    fn width(&self) -> u32;
    /// Height of each swapchain image, in pixels.
    fn height(&self) -> u32;
    /// Number of array layers per swapchain image.
    fn array_size(&self) -> u32;
    /// Build the OpenXR sub-image pointing at this swapchain's handle.
    fn attach_sub_image<'a>(
        &'a self,
        sub_image: &UiSubImage,
    ) -> openxr::SwapchainSubImage<'a, openxr::Vulkan>;
}

impl UiSwapchainSource for XrUiSwapchain {
    fn width(&self) -> u32 {
        XrUiSwapchain::width(self)
    }

    fn height(&self) -> u32 {
        XrUiSwapchain::height(self)
    }

    fn array_size(&self) -> u32 {
        XrUiSwapchain::array_size(self)
    }

    fn attach_sub_image<'a>(
        &'a self,
        sub_image: &UiSubImage,
    ) -> openxr::SwapchainSubImage<'a, openxr::Vulkan> {
        openxr::SwapchainSubImage::new()
            .swapchain(self.handle())
            .image_array_index(sub_image.image_array_index())
            .image_rect(sub_image.image_rect())
    }
}

/// The sub-image of a full 2D UI swapchain image: offset `(0, 0)`, extent
/// equal to the swapchain size and array layer `0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiSubImage {
    image_rect: Rect2Di,
    image_array_index: u32,
}

impl UiSubImage {
    /// Array layer index used by a 2D UI swapchain (`array_size = 1`).
    pub const ARRAY_INDEX: u32 = 0;

    /// Build the full-image sub-image for a `width` x `height` swapchain.
    pub fn full_image(width: u32, height: u32) -> Result<Self, UiLayerError> {
        validate_ui_image_size(width, height)?;
        let image_rect = Rect2Di {
            offset: openxr::Offset2Di { x: 0, y: 0 },
            extent: openxr::Extent2Di {
                width: width as i32,
                height: height as i32,
            },
        };
        validate_ui_image_rect(image_rect, width, height)?;
        Ok(Self {
            image_rect,
            image_array_index: Self::ARRAY_INDEX,
        })
    }

    /// Pixel rectangle covered by this sub-image (full swapchain image).
    pub fn image_rect(&self) -> Rect2Di {
        self.image_rect
    }

    /// Array layer index (always `0`).
    pub fn image_array_index(&self) -> u32 {
        self.image_array_index
    }

    /// Validate this sub-image against a swapchain of `width` x `height` with
    /// `array_size` layers: the rectangle must fit inside the image and
    /// `image_array_index` must be below `array_size`.
    pub fn validate_for(
        &self,
        width: u32,
        height: u32,
        array_size: u32,
    ) -> Result<(), UiLayerError> {
        validate_ui_image_rect(self.image_rect, width, height)?;
        if self.image_array_index >= array_size {
            return Err(UiLayerError::InvalidArrayIndex {
                image_array_index: self.image_array_index,
                array_size,
            });
        }
        Ok(())
    }

    /// Convert to an `openxr::SwapchainSubImage` referencing `swapchain`'s
    /// handle with array index `0` and this rectangle.
    ///
    /// Validates the rectangle against `swapchain.width()`/`height()` and that
    /// `image_array_index < swapchain.array_size()` before building the
    /// OpenXR sub-image.
    pub fn to_openxr<'a, S: UiSwapchainSource + ?Sized>(
        &self,
        swapchain: &'a S,
    ) -> Result<openxr::SwapchainSubImage<'a, openxr::Vulkan>, UiLayerError> {
        self.validate_for(
            swapchain.width(),
            swapchain.height(),
            swapchain.array_size(),
        )?;
        Ok(swapchain.attach_sub_image(self))
    }
}

/// Validated placement and physical size of one `XrCompositionLayerQuad`.
///
/// `pose` is the centre of the quad in the reference space passed to
/// [`build_ui_quad_layer`]: the driver's `STAGE` space (or `LOCAL` fallback)
/// for [`UiQuadSpace::Stage`]/[`UiQuadSpace::Local`], or a `VIEW` space with a
/// pose already relative to the head/view for [`UiQuadSpace::View`]. `size` is
/// in metres. Construct with [`Self::new`] or [`Self::from_quat_pos`] so
/// pose/size are validated and the orientation is normalised;
/// [`Self::validate`] / [`Self::validate_for_swapchain`] can be called again
/// after mutating the public fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiQuadLayer {
    /// Centre pose of the quad in the layer's reference space.
    pub pose: Posef,
    /// Physical size in metres (`XrExtent2Df`).
    pub size: Extent2Df,
    /// Layer flags; defaults to `BLEND_TEXTURE_SOURCE_ALPHA` (premultiplied
    /// source alpha from the swapchain texture). Add
    /// `CompositionLayerFlags::UNPREMULTIPLIED_ALPHA` if the UI render writes
    /// straight alpha, or use empty flags for an opaque quad.
    pub layer_flags: CompositionLayerFlags,
    /// Eye(s) the layer is visible to; defaults to `BOTH`.
    pub eye_visibility: EyeVisibility,
}

impl UiQuadLayer {
    /// Default layer flags: blend by the swapchain texture's source alpha
    /// (premultiplied; see [`Self::layer_flags`]).
    pub const DEFAULT_LAYER_FLAGS: CompositionLayerFlags =
        CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA;

    /// Validate physical size and pose, normalising the orientation quaternion.
    pub fn new(width_m: f32, height_m: f32, pose: Posef) -> Result<Self, UiLayerError> {
        validate_quad_size(width_m, height_m)?;
        let pose = validated_pose(pose)?;
        Ok(Self {
            pose,
            size: Extent2Df {
                width: width_m,
                height: height_m,
            },
            layer_flags: Self::DEFAULT_LAYER_FLAGS,
            eye_visibility: EyeVisibility::BOTH,
        })
    }

    /// Build from raw OpenXR `(x, y, z, w)` orientation and `(x, y, z)`
    /// position, matching OpenXR's `XrQuaternionf`/`XrVector3f` layout.
    pub fn from_quat_pos(
        width_m: f32,
        height_m: f32,
        orientation: [f32; 4],
        position: [f32; 3],
    ) -> Result<Self, UiLayerError> {
        let pose = Posef {
            orientation: openxr::Quaternionf {
                x: orientation[0],
                y: orientation[1],
                z: orientation[2],
                w: orientation[3],
            },
            position: openxr::Vector3f {
                x: position[0],
                y: position[1],
                z: position[2],
            },
        };
        Self::new(width_m, height_m, pose)
    }

    /// Physical quad width in metres.
    pub const fn width_m(&self) -> f32 {
        self.size.width
    }

    /// Physical quad height in metres.
    pub const fn height_m(&self) -> f32 {
        self.size.height
    }

    /// Replace the layer flags (for example to add `UNPREMULTIPLIED_ALPHA`).
    pub fn with_layer_flags(mut self, layer_flags: CompositionLayerFlags) -> Self {
        self.layer_flags = layer_flags;
        self
    }

    /// Replace which eye(s) see this layer.
    pub fn with_eye_visibility(mut self, eye_visibility: EyeVisibility) -> Self {
        self.eye_visibility = eye_visibility;
        self
    }

    /// Validate the current physical size and pose fields.
    pub fn validate(&self) -> Result<(), UiLayerError> {
        validate_quad_size(self.size.width, self.size.height)?;
        validated_pose(self.pose)?;
        Ok(())
    }

    /// Validate size, pose and that the physical aspect matches the swapchain
    /// pixel aspect within [`DEFAULT_UI_ASPECT_TOLERANCE`].
    pub fn validate_for_swapchain(
        &self,
        swapchain_width: u32,
        swapchain_height: u32,
    ) -> Result<(), UiLayerError> {
        self.validate()?;
        validate_ui_image_size(swapchain_width, swapchain_height)?;
        check_aspect(
            self.size.width,
            self.size.height,
            swapchain_width,
            swapchain_height,
        )
    }

    /// Build the `CompositionLayerQuad` for `space` and `swapchain` (see
    /// [`build_ui_quad_layer`]).
    pub fn composition_layer<'a>(
        &self,
        space: &'a openxr::Space,
        swapchain: &'a XrUiSwapchain,
    ) -> Result<CompositionLayerQuad<'a, openxr::Vulkan>, UiLayerError> {
        build_ui_quad_layer(self, space, swapchain)
    }
}

/// Fill the pose, size, flags and eye visibility of an existing quad builder.
///
/// Kept separate from the handle-holding `space`/`sub_image` setters so the
/// pure field mapping is testable without a live OpenXR session.
fn apply_quad_fields<'a>(
    quad: CompositionLayerQuad<'a, openxr::Vulkan>,
    layer: &UiQuadLayer,
) -> Result<CompositionLayerQuad<'a, openxr::Vulkan>, UiLayerError> {
    validate_quad_size(layer.size.width, layer.size.height)?;
    let pose = validated_pose(layer.pose)?;
    Ok(quad
        .layer_flags(layer.layer_flags)
        .eye_visibility(layer.eye_visibility)
        .pose(pose)
        .size(layer.size))
}

/// Build the OpenXR `XrCompositionLayerQuad` for `layer` in `space`,
/// displaying the full `swapchain` image at array index `0`.
///
/// Validates the layer size, pose and aspect against `swapchain.width()` x
/// `swapchain.height()`, normalises the orientation, and fills:
///
/// - `space`: the driver's reference space (`STAGE`, or `LOCAL` fallback, or a
///   `VIEW` space created with [`UiQuadSpace::View::reference_space_type`]);
///   `layer.pose` must be expressed in that space (head-relative for `VIEW`);
/// - `pose` / `size`: centre pose and physical size in metres;
/// - `eye_visibility` (`BOTH` by default) and `layer_flags`
///   (`BLEND_TEXTURE_SOURCE_ALPHA` by default);
/// - `sub_image`: `swapchain.handle()`, `image_array_index(0)` and
///   `image_rect` of `(0, 0, swapchain.width(), swapchain.height())`,
///   validated against the swapchain size and `array_size`.
///
/// The returned value borrows `space` and `swapchain`; pass it to
/// `FrameStream::end` next to the projection layer (after it, so the UI is
/// drawn on top) before either borrow ends.
pub fn build_ui_quad_layer<'a, P, S>(
    layer: &UiQuadLayer,
    space: &'a P,
    swapchain: &'a S,
) -> Result<CompositionLayerQuad<'a, openxr::Vulkan>, UiLayerError>
where
    P: UiSpaceSource + ?Sized,
    S: UiSwapchainSource + ?Sized,
{
    let width = swapchain.width();
    let height = swapchain.height();
    layer.validate_for_swapchain(width, height)?;
    let sub_image = UiSubImage::full_image(width, height)?.to_openxr(swapchain)?;
    let quad = apply_quad_fields(CompositionLayerQuad::new(), layer)?;
    Ok(space.attach_space(quad).sub_image(sub_image))
}

/// A 2D OpenXR UI swapchain (`array_size = 1`) whose images are wrapped as
/// `wgpu::Texture`s with `D2` views on the OpenXR-created `VkDevice`.
///
/// Thin safe wrapper around [`XrStereoSwapchain`] with `array_size = 1`:
///
/// - creation negotiates a non-sRGB UNORM format (`Bgra8Unorm` or
///   `Rgba8Unorm`) via [`crate::swapchain::negotiate_vr_format`] and rejects sRGB-only runtimes
///   with [`XrGpuError::NoVrUnormFormat`] (see [`Self::create`]);
/// - geometry is validated against device limits and the i32 range by the
///   underlying swapchain, in addition to the UI size policy
///   (`1..=MAX_UI_PIXEL_DIMENSION`);
/// - every image is wrapped with `TextureMemory::External` and a no-op drop
///   callback by [`XrStereoSwapchain`], so wgpu never destroys OpenXR's
///   images; the underlying swapchain keeps a `wgpu::Device` clone alive until
///   after OpenXR destroys the swapchain;
/// - acquisition follows `XrStereoSwapchain`'s state machine: `wait_image`
///   reports `TimeoutExpired` without releasing or marking waited, and a
///   failed wait/release marks the swapchain unusable until recreated;
/// - dropping waits for GPU idle (`Device::poll(PollType::Wait)`) before the
///   textures/views, then the OpenXR swapchain, then the wgpu device clone are
///   destroyed (handled by the inner [`XrStereoSwapchain`]'s field order and
///   `Drop`).
pub struct XrUiSwapchain {
    /// The only field: `XrStereoSwapchain`'s `Drop` waits for GPU idle and
    /// its field order drops wrapped textures/views, then the OpenXR
    /// swapchain, then the wgpu device clone keeping the `VkDevice` alive.
    inner: XrStereoSwapchain,
}

impl XrUiSwapchain {
    /// Array layer count of a 2D UI swapchain.
    pub const ARRAY_SIZE: u32 = 1;

    /// Create a 2D UI swapchain on `session` and wrap every image as a
    /// `wgpu::Texture` with a `D2` view.
    ///
    /// `preferred_format` is only a preference: the format is negotiated to a
    /// non-sRGB UNORM format (`Bgra8Unorm`, then `Rgba8Unorm`); sRGB is never
    /// returned and an sRGB-only runtime fails with
    /// [`XrGpuError::NoVrUnormFormat`]. [`Self::format`] reports the actual
    /// format.
    ///
    /// `width`/`height` must be non-zero and at most [`MAX_UI_PIXEL_DIMENSION`]
    /// (rejected with [`XrGpuError::UiLayer`]); OpenXR swapchain geometry is
    /// additionally checked against `device.limits()` and the format against
    /// `device.features()`/`adapter` by the underlying constructor.
    ///
    /// # Safety
    ///
    /// Same contract as [`XrStereoSwapchain::create_vr`]: `session` must be a
    /// live OpenXR Vulkan session, and `device`/`adapter` must be the wgpu
    /// device/adapter created on (wrapping) the exact same `VkDevice` as
    /// `session` (same physical device and queue family). The OpenXR swapchain
    /// images are wrapped into `device`; wrapping them into a different
    /// Vulkan device is undefined behaviour. `device` and `adapter` must
    /// outlive the returned swapchain.
    pub unsafe fn create(
        session: &openxr::Session<openxr::Vulkan>,
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
        preferred_format: TextureFormat,
    ) -> Result<Self, XrGpuError> {
        validate_ui_image_size(width, height)?;
        // SAFETY: forwarded verbatim from this function's contract; the inner
        // swapchain wraps the OpenXR images with TextureMemory::External and
        // keeps the device alive through its drop order.
        let inner = unsafe {
            XrStereoSwapchain::create_vr(
                session,
                device,
                adapter,
                width,
                height,
                preferred_format,
                Self::ARRAY_SIZE,
            )
        }?;
        debug_assert_eq!(inner.array_size(), Self::ARRAY_SIZE);
        debug_assert!(matches!(
            inner.format,
            TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm
        ));
        Ok(Self { inner })
    }

    /// The underlying OpenXR swapchain handle.
    pub fn handle(&self) -> &openxr::Swapchain<openxr::Vulkan> {
        self.inner.handle()
    }

    /// Width of each UI swapchain image, in pixels.
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    /// Height of each UI swapchain image, in pixels.
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    /// Width and height of each UI swapchain image, in pixels.
    pub fn resolution(&self) -> (u32, u32) {
        self.inner.resolution()
    }

    /// Actual wgpu format of the wrapped images (`Bgra8Unorm` or `Rgba8Unorm`).
    pub fn format(&self) -> TextureFormat {
        self.inner.format
    }

    /// Number of swapchain images.
    pub fn image_count(&self) -> u32 {
        self.inner.image_count
    }

    /// Array layer count (always `1` for a 2D UI swapchain).
    pub fn array_size(&self) -> u32 {
        self.inner.array_size()
    }

    /// The index of the currently acquired (or waited) image, if any.
    pub fn image_index(&self) -> Option<u32> {
        self.inner.image_index()
    }

    /// Whether this swapchain can still be used for acquire/wait/release.
    /// Becomes `false` after a failed `wait_image` or `release_image`.
    pub fn is_usable(&self) -> bool {
        self.inner.is_usable()
    }

    /// The texture for an image index.
    pub fn texture(&self, image_index: u32) -> Result<&Texture, XrGpuError> {
        self.inner.texture(image_index)
    }

    /// The `D2` texture view of an image index (the swapchain has one layer).
    pub fn view(&self, image_index: u32) -> Result<&TextureView, XrGpuError> {
        self.inner.layer_view(image_index, 0)
    }

    /// Acquire the next UI swapchain image without waiting for the compositor.
    pub fn acquire_image(&mut self) -> Result<u32, XrGpuError> {
        self.inner.acquire_image()
    }

    /// Wait for the acquired image to become available for rendering.
    ///
    /// Same semantics as [`XrStereoSwapchain::wait_image`]:
    /// `WaitImageOutcome::TimeoutExpired` leaves the image acquired so the
    /// caller can retry with `wait_image`; any other error marks the swapchain
    /// unusable and the image must not be released.
    pub fn wait_image(
        &mut self,
        timeout: openxr::Duration,
    ) -> Result<WaitImageOutcome, XrGpuError> {
        self.inner.wait_image(timeout)
    }

    /// Release the waited image back to the compositor.
    ///
    /// A failed release marks the swapchain unusable until recreated.
    pub fn release_image(&mut self) -> Result<(), XrGpuError> {
        self.inner.release_image()
    }

    /// Acquire the next image and wait for it with an infinite timeout.
    pub fn acquire(&mut self) -> Result<u32, XrGpuError> {
        self.inner.acquire()
    }

    /// Release the currently waited image back to the compositor.
    pub fn release(&mut self) -> Result<(), XrGpuError> {
        self.inner.release()
    }

    /// Wait for all GPU work submitted to this swapchain's device to finish.
    pub fn wait_gpu_idle(&self) -> Result<(), XrGpuError> {
        self.inner.wait_gpu_idle()
    }
}

impl std::fmt::Debug for XrUiSwapchain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XrUiSwapchain")
            .field("format", &self.format())
            .field("width", &self.width())
            .field("height", &self.height())
            .field("array_size", &self.array_size())
            .field("image_count", &self.image_count())
            .field("image_index", &self.image_index())
            .field("is_usable", &self.is_usable())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swapchain::negotiate_vr_format;
    use openxr::sys::Handle as _;
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};

    // Raw Vulkan VkFormat values from the Vulkan specification.
    const VK_RGBA8_UNORM: u32 = 37;
    const VK_RGBA8_SRGB: u32 = 43;
    const VK_BGRA8_UNORM: u32 = 44;
    const VK_BGRA8_SRGB: u32 = 50;
    const FAKE_SPACE_HANDLE: u64 = 0x1111;
    const FAKE_SWAPCHAIN_HANDLE: u64 = 0x2222;

    fn pose_at(position: [f32; 3]) -> Posef {
        Posef {
            orientation: openxr::Quaternionf::IDENTITY,
            position: openxr::Vector3f {
                x: position[0],
                y: position[1],
                z: position[2],
            },
        }
    }

    /// Test double for `openxr::Space` that stamps a sentinel raw handle.
    struct FakeSpace {
        raw_handle: u64,
    }

    impl UiSpaceSource for FakeSpace {
        fn attach_space<'a>(
            &'a self,
            quad: CompositionLayerQuad<'a, openxr::Vulkan>,
        ) -> CompositionLayerQuad<'a, openxr::Vulkan> {
            let mut raw = *quad.as_raw();
            raw.space = openxr::sys::Space::from_raw(self.raw_handle);
            // SAFETY: test-only sentinel handle; the builder is only inspected
            // through `as_raw()` and never passed to OpenXR.
            unsafe { CompositionLayerQuad::from_raw(raw) }
        }
    }

    /// Test double for `XrUiSwapchain` that stamps a sentinel swapchain handle.
    struct FakeSwapchain {
        width: u32,
        height: u32,
        array_size: u32,
        raw_handle: u64,
    }

    impl FakeSwapchain {
        fn new(width: u32, height: u32, array_size: u32, raw_handle: u64) -> Self {
            Self {
                width,
                height,
                array_size,
                raw_handle,
            }
        }
    }

    impl UiSwapchainSource for FakeSwapchain {
        fn width(&self) -> u32 {
            self.width
        }

        fn height(&self) -> u32 {
            self.height
        }

        fn array_size(&self) -> u32 {
            self.array_size
        }

        fn attach_sub_image<'a>(
            &'a self,
            sub_image: &UiSubImage,
        ) -> openxr::SwapchainSubImage<'a, openxr::Vulkan> {
            let raw = openxr::sys::SwapchainSubImage {
                swapchain: openxr::sys::Swapchain::from_raw(self.raw_handle),
                image_rect: sub_image.image_rect(),
                image_array_index: sub_image.image_array_index(),
            };
            // SAFETY: test-only sentinel handle; the sub-image is only
            // inspected through `as_raw()` and never passed to OpenXR.
            unsafe { openxr::SwapchainSubImage::from_raw(raw) }
        }
    }

    #[test]
    fn ui_swapchain_sizes_are_validated() {
        validate_ui_image_size(1600, 900).unwrap();
        validate_ui_image_size(MAX_UI_PIXEL_DIMENSION, MAX_UI_PIXEL_DIMENSION).unwrap();
        for (width, height) in [(0, 900), (1600, 0), (0, 0)] {
            assert!(matches!(
                validate_ui_image_size(width, height),
                Err(UiLayerError::InvalidImageSize {
                    width: w,
                    height: h,
                }) if w == width && h == height
            ));
        }
        for (width, height) in [
            (MAX_UI_PIXEL_DIMENSION + 1, 900),
            (1600, MAX_UI_PIXEL_DIMENSION + 1),
        ] {
            let error = validate_ui_image_size(width, height)
                .expect_err("oversized UI swapchain must be rejected");
            assert!(matches!(
                error,
                UiLayerError::ImageTooLarge {
                    max: MAX_UI_PIXEL_DIMENSION,
                    ..
                }
            ));
            assert!(error.to_string().contains("4096"), "{error}");
        }
    }

    #[test]
    fn sub_image_covers_the_full_image_at_layer_zero() {
        let sub = UiSubImage::full_image(1600, 900).unwrap();
        assert_eq!(sub.image_array_index(), 0);
        let expected_rect = Rect2Di {
            offset: openxr::Offset2Di { x: 0, y: 0 },
            extent: openxr::Extent2Di {
                width: 1600,
                height: 900,
            },
        };
        assert_eq!(sub.image_rect(), expected_rect);

        let swapchain = FakeSwapchain::new(1600, 900, 1, FAKE_SWAPCHAIN_HANDLE);
        let openxr_sub = sub.to_openxr(&swapchain).unwrap();
        let raw = openxr_sub.as_raw();
        assert_eq!(raw.swapchain.into_raw(), FAKE_SWAPCHAIN_HANDLE);
        assert_eq!(raw.image_array_index, 0);
        assert_eq!(raw.image_rect, expected_rect);

        assert!(matches!(
            UiSubImage::full_image(0, 900),
            Err(UiLayerError::InvalidImageSize { .. })
        ));
    }

    #[test]
    fn to_openxr_rejects_rect_outside_swapchain_and_bad_array_index() {
        let sub = UiSubImage::full_image(4096, 4096).unwrap();
        let smaller = FakeSwapchain::new(1600, 900, 1, FAKE_SWAPCHAIN_HANDLE);
        let error = match sub.to_openxr(&smaller) {
            Ok(_) => panic!("4096x4096 sub-image must not fit a 1600x900 swapchain"),
            Err(error) => error,
        };
        assert!(
            matches!(
                error,
                UiLayerError::InvalidImageRect {
                    width: 1600,
                    height: 900,
                    ..
                }
            ),
            "{error:?}"
        );

        let bad_index = UiSubImage {
            image_rect: sub.image_rect(),
            image_array_index: 1,
        };
        let swapchain = FakeSwapchain::new(4096, 4096, 1, FAKE_SWAPCHAIN_HANDLE);
        let error = match bad_index.to_openxr(&swapchain) {
            Ok(_) => panic!("array index 1 must not fit an array_size 1 swapchain"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            UiLayerError::InvalidArrayIndex {
                image_array_index: 1,
                array_size: 1,
            }
        );
    }

    #[test]
    fn image_rect_validation_matches_openxr_rect_rules() {
        let full = Rect2Di {
            offset: openxr::Offset2Di { x: 0, y: 0 },
            extent: openxr::Extent2Di {
                width: 1600,
                height: 900,
            },
        };
        validate_ui_image_rect(full, 1600, 900).unwrap();
        validate_ui_image_rect(
            Rect2Di {
                offset: openxr::Offset2Di { x: 10, y: 20 },
                extent: openxr::Extent2Di {
                    width: 100,
                    height: 50,
                },
            },
            1600,
            900,
        )
        .unwrap();

        let invalid_rects = [
            Rect2Di {
                offset: openxr::Offset2Di { x: -1, y: 0 },
                extent: openxr::Extent2Di {
                    width: 10,
                    height: 10,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: -1 },
                extent: openxr::Extent2Di {
                    width: 10,
                    height: 10,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 0,
                    height: 10,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 10,
                    height: -5,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 1601,
                    height: 900,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 1600,
                    height: 901,
                },
            },
            Rect2Di {
                offset: openxr::Offset2Di { x: i32::MAX, y: 0 },
                extent: openxr::Extent2Di {
                    width: 2,
                    height: 2,
                },
            },
        ];
        for rect in invalid_rects {
            let error = validate_ui_image_rect(rect, 1600, 900)
                .expect_err("invalid sub-image rect must be rejected");
            assert!(
                matches!(error, UiLayerError::InvalidImageRect { .. }),
                "{error:?}"
            );
        }
        assert!(matches!(
            validate_ui_image_rect(full, 0, 900),
            Err(UiLayerError::InvalidImageSize { .. })
        ));
        for (width, height) in [(u32::MAX, 900), (1600, u32::MAX), (4097, 900)] {
            assert!(
                matches!(
                    validate_ui_image_rect(full, width, height),
                    Err(UiLayerError::ImageTooLarge {
                        max: MAX_UI_PIXEL_DIMENSION,
                        ..
                    })
                ),
                "oversized swapchain must return ImageTooLarge for {width}x{height}"
            );
        }
    }

    #[test]
    fn quad_size_and_pose_are_validated_and_normalised() {
        let layer = UiQuadLayer::new(1.6, 0.9, pose_at([0.0, 1.5, -2.0])).unwrap();
        assert_eq!(layer.width_m(), 1.6);
        assert_eq!(layer.height_m(), 0.9);
        assert_eq!(
            layer.size,
            Extent2Df {
                width: 1.6,
                height: 0.9
            }
        );
        assert_eq!(layer.pose, pose_at([0.0, 1.5, -2.0]));
        assert_eq!(
            layer.layer_flags,
            CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
        );
        assert_eq!(layer.eye_visibility, EyeVisibility::BOTH);
        layer.validate().unwrap();

        // A non-unit quaternion is normalised to the unit quaternion OpenXR requires.
        let rotated =
            UiQuadLayer::from_quat_pos(1.0, 1.0, [0.0, 0.0, 0.0, 2.0], [1.0, 2.0, 3.0]).unwrap();
        assert!((rotated.pose.orientation.w - 1.0).abs() < 1e-6);
        assert!(rotated.pose.orientation.x.abs() < 1e-6);
        assert!(rotated.pose.orientation.y.abs() < 1e-6);
        assert!(rotated.pose.orientation.z.abs() < 1e-6);
        assert_eq!(
            rotated.pose.position,
            openxr::Vector3f {
                x: 1.0,
                y: 2.0,
                z: 3.0
            }
        );

        for (width_m, height_m) in [
            (0.0, 1.0),
            (-1.0, 1.0),
            (f32::NAN, 1.0),
            (MAX_UI_QUAD_SIZE_M + 1.0, 1.0),
        ] {
            assert!(matches!(
                UiQuadLayer::new(width_m, height_m, Posef::IDENTITY),
                Err(UiLayerError::WidthOutOfRange { .. })
            ));
        }
        for (width_m, height_m) in [
            (1.0, 0.0),
            (1.0, -1.0),
            (1.0, f32::NAN),
            (1.0, MAX_UI_QUAD_SIZE_M + 1.0),
        ] {
            assert!(matches!(
                UiQuadLayer::new(width_m, height_m, Posef::IDENTITY),
                Err(UiLayerError::HeightOutOfRange { .. })
            ));
        }
    }

    #[test]
    fn invalid_poses_are_rejected() {
        let invalid_poses = [
            Posef {
                position: openxr::Vector3f {
                    x: f32::NAN,
                    y: 0.0,
                    z: 0.0,
                },
                ..Posef::IDENTITY
            },
            Posef {
                position: openxr::Vector3f {
                    x: 0.0,
                    y: f32::INFINITY,
                    z: 0.0,
                },
                ..Posef::IDENTITY
            },
            Posef {
                orientation: openxr::Quaternionf {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                position: openxr::Vector3f::default(),
            },
            Posef {
                orientation: openxr::Quaternionf {
                    x: f32::NAN,
                    y: 0.0,
                    z: 0.0,
                    w: 1.0,
                },
                position: openxr::Vector3f::default(),
            },
            Posef {
                orientation: openxr::Quaternionf {
                    x: 1.0e30,
                    y: 0.0,
                    z: 0.0,
                    w: 1.0,
                },
                position: openxr::Vector3f::default(),
            },
        ];
        for pose in invalid_poses {
            assert_eq!(
                UiQuadLayer::new(1.6, 0.9, pose),
                Err(UiLayerError::InvalidPose)
            );
        }
    }

    #[test]
    fn quad_aspect_matches_physical_and_pixel_sizes() {
        validate_quad_aspect(1.6, 0.9, 1600, 900).unwrap();
        // Within the 1% relative tolerance.
        validate_quad_aspect(1.009, 1.0, 1000, 1000).unwrap();

        let error = validate_quad_aspect(1.6, 1.6, 1600, 900)
            .expect_err("mismatched physical/texture aspect must be rejected");
        assert!(matches!(error, UiLayerError::AspectMismatch { .. }));
        assert!(error.to_string().contains("aspect"), "{error}");

        let layer = UiQuadLayer::new(1.0, 1.0, Posef::IDENTITY).unwrap();
        layer.validate_for_swapchain(1024, 1024).unwrap();
        assert!(matches!(
            layer.validate_for_swapchain(1600, 900),
            Err(UiLayerError::AspectMismatch { .. })
        ));
        assert!(matches!(
            validate_quad_aspect(1.0, 1.0, 0, 100),
            Err(UiLayerError::InvalidImageSize { .. })
        ));
    }

    #[test]
    fn composition_layer_fields_are_filled_without_handles() {
        let layer = UiQuadLayer::new(
            1.6,
            0.9,
            Posef {
                orientation: openxr::Quaternionf {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 2.0,
                },
                position: openxr::Vector3f {
                    x: 0.25,
                    y: 1.6,
                    z: -1.5,
                },
            },
        )
        .unwrap()
        .with_layer_flags(
            CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
                | CompositionLayerFlags::UNPREMULTIPLIED_ALPHA,
        )
        .with_eye_visibility(EyeVisibility::BOTH);

        let quad = apply_quad_fields(CompositionLayerQuad::new(), &layer).unwrap();
        let raw = quad.as_raw();
        assert_eq!(raw.ty, openxr::sys::StructureType::COMPOSITION_LAYER_QUAD);
        assert_eq!(
            raw.size,
            Extent2Df {
                width: 1.6,
                height: 0.9
            }
        );
        assert_eq!(raw.eye_visibility, EyeVisibility::BOTH);
        assert_eq!(
            raw.layer_flags,
            CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
                | CompositionLayerFlags::UNPREMULTIPLIED_ALPHA
        );
        assert_eq!(raw.pose.position.x, 0.25);
        assert_eq!(raw.pose.position.y, 1.6);
        assert_eq!(raw.pose.position.z, -1.5);
        assert!((raw.pose.orientation.w - 1.0).abs() < 1e-6);

        // `build_ui_quad_layer` attaches both the reference space and the
        // validated swapchain sub-image (full image, array index 0).
        let fake_space = FakeSpace {
            raw_handle: FAKE_SPACE_HANDLE,
        };
        let fake_swapchain = FakeSwapchain::new(1600, 900, 1, FAKE_SWAPCHAIN_HANDLE);
        let built = build_ui_quad_layer(&layer, &fake_space, &fake_swapchain).unwrap();
        let raw = built.as_raw();
        assert_eq!(raw.space.into_raw(), FAKE_SPACE_HANDLE);
        assert_eq!(raw.sub_image.swapchain.into_raw(), FAKE_SWAPCHAIN_HANDLE);
        assert_eq!(raw.sub_image.image_array_index, 0);
        assert_eq!(
            raw.sub_image.image_rect,
            Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 1600,
                    height: 900,
                },
            }
        );
        assert_eq!(
            raw.size,
            Extent2Df {
                width: 1.6,
                height: 0.9
            }
        );
        assert_eq!(raw.eye_visibility, EyeVisibility::BOTH);
        assert_eq!(
            raw.layer_flags,
            CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
                | CompositionLayerFlags::UNPREMULTIPLIED_ALPHA
        );

        // Fields mutated after construction are revalidated/renormalised when built.
        let mut mutated = layer;
        mutated.pose.orientation = openxr::Quaternionf {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        };
        assert!(matches!(
            apply_quad_fields(CompositionLayerQuad::new(), &mutated),
            Err(UiLayerError::InvalidPose)
        ));
        mutated = layer;
        mutated.size.height = 0.0;
        assert!(matches!(
            apply_quad_fields(CompositionLayerQuad::new(), &mutated),
            Err(UiLayerError::HeightOutOfRange { .. })
        ));
    }

    #[test]
    fn ui_swapchain_format_negotiation_is_unorm_non_srgb() {
        assert_eq!(DEFAULT_UI_FORMAT, Bgra8Unorm);
        assert!(!DEFAULT_UI_FORMAT.is_srgb());

        let (vk, format) =
            negotiate_vr_format(&[VK_BGRA8_UNORM, VK_RGBA8_UNORM], DEFAULT_UI_FORMAT).unwrap();
        assert_eq!((vk, format), (VK_BGRA8_UNORM, Bgra8Unorm));
        assert!(!format.is_srgb());

        // An sRGB preference is normalised to its UNORM counterpart.
        let (vk, format) =
            negotiate_vr_format(&[VK_RGBA8_UNORM, VK_BGRA8_SRGB], Rgba8UnormSrgb).unwrap();
        assert_eq!((vk, format), (VK_RGBA8_UNORM, Rgba8Unorm));
        assert!(!format.is_srgb());

        // sRGB-only runtimes are rejected instead of rendering with sRGB.
        for preferred in [Bgra8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb] {
            assert!(matches!(
                negotiate_vr_format(&[VK_BGRA8_SRGB, VK_RGBA8_SRGB], preferred),
                Err(XrGpuError::NoVrUnormFormat { .. })
            ));
        }
    }

    #[test]
    fn quad_space_maps_to_stage_local_and_view_reference_spaces() {
        assert_eq!(
            UiQuadSpace::Stage.reference_space_type(),
            openxr::ReferenceSpaceType::STAGE
        );
        assert_eq!(
            UiQuadSpace::Local.reference_space_type(),
            openxr::ReferenceSpaceType::LOCAL
        );
        assert_eq!(
            UiQuadSpace::View.reference_space_type(),
            openxr::ReferenceSpaceType::VIEW
        );
        let error: XrGpuError = UiLayerError::InvalidPose.into();
        assert!(matches!(
            error,
            XrGpuError::UiLayer(UiLayerError::InvalidPose)
        ));
    }
}
