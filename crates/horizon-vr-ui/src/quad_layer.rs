//! Pure description of an OpenXR quad composition layer and its UI texture.
//!
//! The OpenXR bridge in `horizon-xr-gpu` later converts a [`QuadLayerDesc`]
//! into an `XrCompositionLayerQuad` (`pose` as `XrPosef`, `space` as
//! `XrReferenceSpaceType`, `size` as width/height in metres and one sub-image
//! rectangle `0, 0, pixel_width, pixel_height`). This module has no OpenXR or
//! `wgpu` dependency, so it builds on every target and can be unit tested.

use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::panel::{PanelSpace, Pose, UiPanel, is_valid_pose};

/// Smallest physical quad side accepted, in metres.
pub const MIN_QUAD_SIZE_M: f32 = 0.01;
/// Largest physical quad side accepted, in metres.
pub const MAX_QUAD_SIZE_M: f32 = 20.0;
/// Largest texture dimension accepted, in pixels.
pub const MAX_QUAD_PIXEL_DIMENSION: u32 = 4096;
/// Default relative tolerance when comparing physical and texture aspect ratios.
pub const DEFAULT_ASPECT_TOLERANCE: f32 = 0.01;
/// `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT`: row pitch of texture uploads must be a
/// multiple of this many bytes.
pub const COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;
/// Largest number of swapchain images accepted for the UI layer.
pub const MAX_UI_SWAPCHAIN_IMAGES: u32 = 8;

/// OpenXR reference space a quad layer is expressed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuadSpace {
    /// `XR_REFERENCE_SPACE_TYPE_STAGE`: floor-level, roomscale stage space.
    #[default]
    Stage,
    /// `XR_REFERENCE_SPACE_TYPE_LOCAL`: local origin, not floor-locked.
    Local,
    /// `XR_REFERENCE_SPACE_TYPE_VIEW`: head-locked view space, so a pose in
    /// this space is relative to the head.
    View,
}

impl QuadSpace {
    pub const fn is_head_locked(self) -> bool {
        matches!(self, Self::View)
    }
}

/// Errors validating quad layer sizes, pose or texture layout.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum QuadLayerError {
    #[error("quad width {width_m} m must be finite and within {min}..={max} m")]
    WidthOutOfRange { width_m: f32, min: f32, max: f32 },
    #[error("quad height {height_m} m must be finite and within {min}..={max} m")]
    HeightOutOfRange { height_m: f32, min: f32, max: f32 },
    #[error("quad texture size must be non-zero (got {pixel_width}x{pixel_height})")]
    ZeroPixels { pixel_width: u32, pixel_height: u32 },
    #[error(
        "quad texture size {pixel_width}x{pixel_height} exceeds the {max}-pixel dimension limit"
    )]
    PixelsTooLarge {
        pixel_width: u32,
        pixel_height: u32,
        max: u32,
    },
    #[error(
        "quad physical aspect {physical_aspect} does not match texture aspect {texture_aspect} (tolerance {tolerance})"
    )]
    AspectMismatch {
        physical_aspect: f32,
        texture_aspect: f32,
        tolerance: f32,
    },
    #[error("quad pose must be finite with a non-zero orientation quaternion")]
    InvalidPose,
    #[error("UI swapchain image count {image_count} is outside {min}..={max}")]
    InvalidSwapchainImages {
        image_count: u32,
        min: u32,
        max: u32,
    },
    #[error("mip level count {mip_levels} is invalid for this texture (maximum {max})")]
    InvalidMipLevels { mip_levels: u32, max: u32 },
}

/// Pixel format offered for the UI texture/swapchain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiTextureFormat {
    #[default]
    Rgba8UnormSrgb,
    Rgba8Unorm,
    Bgra8UnormSrgb,
    Bgra8Unorm,
}

impl UiTextureFormat {
    pub const fn bytes_per_pixel(self) -> u32 {
        4
    }

    pub const fn is_srgb(self) -> bool {
        matches!(self, Self::Rgba8UnormSrgb | Self::Bgra8UnormSrgb)
    }

    /// Human-readable format name matching the `wgpu::TextureFormat` variant
    /// the bridge should select.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgba8UnormSrgb => "Rgba8UnormSrgb",
            Self::Rgba8Unorm => "Rgba8Unorm",
            Self::Bgra8UnormSrgb => "Bgra8UnormSrgb",
            Self::Bgra8Unorm => "Bgra8Unorm",
        }
    }
}

fn validate_pixels(pixel_width: u32, pixel_height: u32) -> Result<(), QuadLayerError> {
    if pixel_width == 0 || pixel_height == 0 {
        return Err(QuadLayerError::ZeroPixels {
            pixel_width,
            pixel_height,
        });
    }
    if pixel_width > MAX_QUAD_PIXEL_DIMENSION || pixel_height > MAX_QUAD_PIXEL_DIMENSION {
        return Err(QuadLayerError::PixelsTooLarge {
            pixel_width,
            pixel_height,
            max: MAX_QUAD_PIXEL_DIMENSION,
        });
    }
    Ok(())
}

fn validate_image_count(image_count: u32) -> Result<(), QuadLayerError> {
    if image_count == 0 || image_count > MAX_UI_SWAPCHAIN_IMAGES {
        return Err(QuadLayerError::InvalidSwapchainImages {
            image_count,
            min: 1,
            max: MAX_UI_SWAPCHAIN_IMAGES,
        });
    }
    Ok(())
}

fn aligned_row_bytes(width: u32, bytes_per_pixel: u32) -> u32 {
    let raw = width.saturating_mul(bytes_per_pixel);
    raw.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT
}

/// Texture layout for the UI quad: dimensions, format, wgpu upload row pitch
/// and total upload bytes (all mip levels of one layer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct QuadTextureLayout {
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub format: UiTextureFormat,
    pub mip_levels: u32,
    /// Row pitch in bytes, aligned to [`COPY_BYTES_PER_ROW_ALIGNMENT`].
    pub bytes_per_row: u32,
    /// Bytes needed to upload all mip levels of a single layer.
    pub upload_bytes: u64,
}

impl<'de> Deserialize<'de> for QuadTextureLayout {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawQuadTextureLayout {
            pixel_width: u32,
            pixel_height: u32,
            format: UiTextureFormat,
            mip_levels: u32,
            bytes_per_row: u32,
            upload_bytes: u64,
        }
        let raw = RawQuadTextureLayout::deserialize(deserializer)?;
        let layout = Self::with_mip_levels(
            raw.pixel_width,
            raw.pixel_height,
            raw.format,
            raw.mip_levels,
        )
        .map_err(serde::de::Error::custom)?;
        if layout.bytes_per_row != raw.bytes_per_row || layout.upload_bytes != raw.upload_bytes {
            return Err(serde::de::Error::custom(
                "quad texture layout row pitch or upload bytes do not match its dimensions",
            ));
        }
        Ok(layout)
    }
}

impl QuadTextureLayout {
    /// Layout with a single mip level.
    pub fn new(
        pixel_width: u32,
        pixel_height: u32,
        format: UiTextureFormat,
    ) -> Result<Self, QuadLayerError> {
        Self::with_mip_levels(pixel_width, pixel_height, format, 1)
    }

    /// Layout with `mip_levels` mip levels (`1..=floor(log2(max_dim)) + 1`).
    pub fn with_mip_levels(
        pixel_width: u32,
        pixel_height: u32,
        format: UiTextureFormat,
        mip_levels: u32,
    ) -> Result<Self, QuadLayerError> {
        validate_pixels(pixel_width, pixel_height)?;
        let max_mips = 32 - pixel_width.max(pixel_height).leading_zeros();
        if mip_levels == 0 || mip_levels > max_mips {
            return Err(QuadLayerError::InvalidMipLevels {
                mip_levels,
                max: max_mips,
            });
        }
        let bytes_per_pixel = format.bytes_per_pixel();
        let mut upload_bytes = 0u64;
        for level in 0..mip_levels {
            let width = (pixel_width >> level).max(1);
            let height = (pixel_height >> level).max(1);
            let row = aligned_row_bytes(width, bytes_per_pixel);
            upload_bytes += u64::from(row) * u64::from(height);
        }
        Ok(Self {
            pixel_width,
            pixel_height,
            format,
            mip_levels,
            bytes_per_row: aligned_row_bytes(pixel_width, bytes_per_pixel),
            upload_bytes,
        })
    }

    /// Unpadded row size of the base mip level, in bytes.
    pub fn raw_bytes_per_row(&self) -> u32 {
        self.pixel_width * self.format.bytes_per_pixel()
    }
}

/// Swapchain description for the UI quad layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct QuadSwapchainLayout {
    pub image_count: u32,
    pub texture: QuadTextureLayout,
}

impl<'de> Deserialize<'de> for QuadSwapchainLayout {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawQuadSwapchainLayout {
            image_count: u32,
            texture: QuadTextureLayout,
        }
        let raw = RawQuadSwapchainLayout::deserialize(deserializer)?;
        validate_image_count(raw.image_count).map_err(serde::de::Error::custom)?;
        Ok(Self {
            image_count: raw.image_count,
            texture: raw.texture,
        })
    }
}

impl QuadSwapchainLayout {
    /// Upload bytes for all images in the swapchain.
    pub fn total_upload_bytes(&self) -> u64 {
        u64::from(self.image_count) * self.texture.upload_bytes
    }
}

/// A single vertex of the UI quad in panel-local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadVertex {
    /// Panel-local position in metres (`z = 0`).
    pub position: Vec3,
    /// Texture coordinates, top-left origin.
    pub uv: Vec2,
}

/// Pure description of an OpenXR `XrCompositionLayerQuad`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct QuadLayerDesc {
    /// Physical quad width in metres (OpenXR `XrExtent2Df::width`).
    pub width_m: f32,
    /// Physical quad height in metres (OpenXR `XrExtent2Df::height`).
    pub height_m: f32,
    /// Swapchain/texture width in pixels.
    pub pixel_width: u32,
    /// Swapchain/texture height in pixels.
    pub pixel_height: u32,
    /// Centre pose of the quad, expressed in `space`.
    pub pose: Pose,
    /// Reference space the pose is expressed in.
    pub space: QuadSpace,
}

impl<'de> Deserialize<'de> for QuadLayerDesc {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawQuadLayerDesc {
            width_m: f32,
            height_m: f32,
            pixel_width: u32,
            pixel_height: u32,
            pose: Pose,
            space: QuadSpace,
        }
        let raw = RawQuadLayerDesc::deserialize(deserializer)?;
        Self::new(
            raw.width_m,
            raw.height_m,
            raw.pixel_width,
            raw.pixel_height,
            raw.pose,
            raw.space,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl QuadLayerDesc {
    /// Builds and validates a layer description.
    pub fn new(
        width_m: f32,
        height_m: f32,
        pixel_width: u32,
        pixel_height: u32,
        pose: Pose,
        space: QuadSpace,
    ) -> Result<Self, QuadLayerError> {
        let desc = Self {
            width_m,
            height_m,
            pixel_width,
            pixel_height,
            pose,
            space,
        };
        desc.validate()?;
        Ok(desc)
    }

    /// Builds a layer description from a [`UiPanel`] and its resolved pose.
    ///
    /// `pose` must already be expressed in `space` (for [`QuadSpace::View`]
    /// that means relative to the head). For a lazily head-locked panel pass
    /// `panel.resolved_pose(head_pose)` or use [`QuadLayerDesc::from_panel_at_head`].
    pub fn from_panel(
        panel: &UiPanel,
        pose: Pose,
        space: QuadSpace,
    ) -> Result<Self, QuadLayerError> {
        Self::new(
            panel.width_m,
            panel.height_m,
            panel.pixel_width,
            panel.pixel_height,
            pose,
            space,
        )
    }

    /// Resolves `panel` at `head_pose` (anchoring it lazily if head-locked)
    /// and builds the matching validated layer description.
    ///
    /// The resulting `pose` is expressed in `space`: [`QuadSpace::Stage`] and
    /// [`QuadSpace::Local`] keep the resolved world pose, while
    /// [`QuadSpace::View`] converts it to be relative to the head with
    /// `head_pose.inverse().compose(resolved)`. Invalid head or panel poses
    /// are rejected with [`QuadLayerError::InvalidPose`] instead of being
    /// sanitized.
    pub fn from_panel_at_head(
        panel: &mut UiPanel,
        head_pose: Pose,
        space: QuadSpace,
    ) -> Result<Self, QuadLayerError> {
        let panel_pose_is_valid = match panel.space {
            PanelSpace::World(pose) => is_valid_pose(pose),
            PanelSpace::HeadLocked { offset_from_head } => is_valid_pose(offset_from_head),
        };
        if !panel_pose_is_valid || !is_valid_pose(head_pose) {
            return Err(QuadLayerError::InvalidPose);
        }
        let resolved = panel.resolved_pose(head_pose);
        if !is_valid_pose(resolved) {
            return Err(QuadLayerError::InvalidPose);
        }
        let pose = match space {
            QuadSpace::View => head_pose.inverse().compose(resolved),
            QuadSpace::Stage | QuadSpace::Local => resolved,
        };
        Self::from_panel(panel, pose, space)
    }

    /// Physical width divided by physical height.
    pub fn aspect_ratio(&self) -> f32 {
        self.width_m / self.height_m
    }

    /// Texture width divided by texture height.
    pub fn texture_aspect_ratio(&self) -> f32 {
        self.pixel_width as f32 / self.pixel_height as f32
    }

    /// Texels per metre along each axis.
    pub fn pixels_per_meter(&self) -> Vec2 {
        Vec2::new(
            self.pixel_width as f32 / self.width_m,
            self.pixel_height as f32 / self.height_m,
        )
    }

    /// Physical size of one texel, in metres.
    pub fn texel_size_m(&self) -> Vec2 {
        Vec2::new(self.width_m, self.height_m) / self.pixel_size()
    }

    fn pixel_size(&self) -> Vec2 {
        Vec2::new(self.pixel_width as f32, self.pixel_height as f32)
    }

    /// Validates physical sizes, pixel dimensions, pose and aspect match.
    pub fn validate(&self) -> Result<(), QuadLayerError> {
        if !self.width_m.is_finite() || !(MIN_QUAD_SIZE_M..=MAX_QUAD_SIZE_M).contains(&self.width_m)
        {
            return Err(QuadLayerError::WidthOutOfRange {
                width_m: self.width_m,
                min: MIN_QUAD_SIZE_M,
                max: MAX_QUAD_SIZE_M,
            });
        }
        if !self.height_m.is_finite()
            || !(MIN_QUAD_SIZE_M..=MAX_QUAD_SIZE_M).contains(&self.height_m)
        {
            return Err(QuadLayerError::HeightOutOfRange {
                height_m: self.height_m,
                min: MIN_QUAD_SIZE_M,
                max: MAX_QUAD_SIZE_M,
            });
        }
        validate_pixels(self.pixel_width, self.pixel_height)?;
        if !is_valid_pose(self.pose) {
            return Err(QuadLayerError::InvalidPose);
        }
        let physical_aspect = self.aspect_ratio();
        let texture_aspect = self.texture_aspect_ratio();
        let difference = (physical_aspect - texture_aspect).abs();
        if difference > DEFAULT_ASPECT_TOLERANCE * physical_aspect.max(texture_aspect) {
            return Err(QuadLayerError::AspectMismatch {
                physical_aspect,
                texture_aspect,
                tolerance: DEFAULT_ASPECT_TOLERANCE,
            });
        }
        Ok(())
    }

    /// Texture layout for a single-layer UI texture.
    pub fn texture_layout(
        &self,
        format: UiTextureFormat,
    ) -> Result<QuadTextureLayout, QuadLayerError> {
        QuadTextureLayout::new(self.pixel_width, self.pixel_height, format)
    }

    /// Validated layer and swapchain layout with `image_count` images.
    pub fn swapchain_layout(
        &self,
        format: UiTextureFormat,
        image_count: u32,
    ) -> Result<QuadSwapchainLayout, QuadLayerError> {
        self.validate()?;
        validate_image_count(image_count)?;
        Ok(QuadSwapchainLayout {
            image_count,
            texture: self.texture_layout(format)?,
        })
    }

    /// Corners in panel-local space, in top-left, top-right, bottom-right,
    /// bottom-left order.
    pub fn local_corners(&self) -> [Vec3; 4] {
        let half_width = self.width_m * 0.5;
        let half_height = self.height_m * 0.5;
        [
            Vec3::new(-half_width, half_height, 0.0),
            Vec3::new(half_width, half_height, 0.0),
            Vec3::new(half_width, -half_height, 0.0),
            Vec3::new(-half_width, -half_height, 0.0),
        ]
    }

    /// Corners transformed by `pose` into the layer's reference space.
    pub fn world_corners(&self) -> [Vec3; 4] {
        self.local_corners()
            .map(|corner| self.pose.transform_point(corner))
    }

    /// Maps top-left-origin UV coordinates to panel-local metres.
    pub fn uv_to_local(&self, uv: Vec2) -> Vec3 {
        Vec3::new(
            (uv.x - 0.5) * self.width_m,
            (0.5 - uv.y) * self.height_m,
            0.0,
        )
    }

    /// Maps top-left-origin panel pixels to panel-local metres.
    pub fn pixel_to_local(&self, pixel: Vec2) -> Vec3 {
        let uv = Vec2::new(
            pixel.x / self.pixel_width as f32,
            pixel.y / self.pixel_height as f32,
        );
        self.uv_to_local(uv)
    }

    /// Projects the four world corners into clip space with `view_proj`.
    pub fn project_corners(&self, view_proj: Mat4) -> [Vec4; 4] {
        self.world_corners()
            .map(|corner| view_proj * corner.extend(1.0))
    }

    /// Projects a panel pixel into clip space with `view_proj`.
    pub fn project_pixel(&self, pixel: Vec2, view_proj: Mat4) -> Vec4 {
        let world = self.pose.transform_point(self.pixel_to_local(pixel));
        view_proj * world.extend(1.0)
    }

    /// Two front-facing (counter-clockwise seen from `+Z`) triangles covering
    /// the quad, with positions in panel-local metres and top-left-origin UVs.
    pub fn vertices(&self) -> [QuadVertex; 6] {
        let vertex = |position: Vec3, uv: Vec2| QuadVertex { position, uv };
        let tl = vertex(self.uv_to_local(Vec2::new(0.0, 0.0)), Vec2::new(0.0, 0.0));
        let tr = vertex(self.uv_to_local(Vec2::new(1.0, 0.0)), Vec2::new(1.0, 0.0));
        let br = vertex(self.uv_to_local(Vec2::new(1.0, 1.0)), Vec2::new(1.0, 1.0));
        let bl = vertex(self.uv_to_local(Vec2::new(0.0, 1.0)), Vec2::new(0.0, 1.0));
        [tl, bl, br, tl, br, tr]
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    fn desc() -> QuadLayerDesc {
        QuadLayerDesc::new(
            1.6,
            0.9,
            1600,
            900,
            Pose::from_translation(Vec3::new(0.0, 0.0, -2.0)),
            QuadSpace::Stage,
        )
        .unwrap()
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_vec3_close(actual: Vec3, expected: Vec3) {
        assert_close(actual.x, expected.x);
        assert_close(actual.y, expected.y);
        assert_close(actual.z, expected.z);
    }

    #[test]
    fn validate_accepts_matching_sizes_and_spaces() {
        assert!(desc().validate().is_ok());
        let square = QuadLayerDesc::new(
            1.0,
            1.0,
            1024,
            1024,
            Pose::new(Vec3::ZERO, glam::Quat::from_rotation_y(FRAC_PI_2)),
            QuadSpace::Local,
        );
        assert!(square.is_ok());
        assert!(QuadSpace::View.is_head_locked());
        assert!(!QuadSpace::Stage.is_head_locked());
    }

    #[test]
    fn validate_rejects_invalid_sizes_pose_and_aspect() {
        let mut bad = desc();
        bad.width_m = 0.0;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::WidthOutOfRange { .. })
        ));
        let mut bad = desc();
        bad.height_m = f32::NAN;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::HeightOutOfRange { .. })
        ));
        let mut bad = desc();
        bad.width_m = MAX_QUAD_SIZE_M + 1.0;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::WidthOutOfRange { .. })
        ));
        let mut bad = desc();
        bad.pixel_width = 0;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::ZeroPixels { .. })
        ));
        let mut bad = desc();
        bad.pixel_height = MAX_QUAD_PIXEL_DIMENSION + 1;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::PixelsTooLarge { .. })
        ));
        let mut bad = desc();
        bad.height_m = 1.6;
        assert!(matches!(
            bad.validate(),
            Err(QuadLayerError::AspectMismatch { .. })
        ));
        let bad = QuadLayerDesc {
            pose: Pose {
                position: Vec3::new(f32::NAN, 0.0, 0.0),
                orientation: glam::Quat::IDENTITY,
            },
            ..desc()
        };
        assert_eq!(bad.validate(), Err(QuadLayerError::InvalidPose));
        let bad = QuadLayerDesc {
            pose: Pose {
                position: Vec3::ZERO,
                orientation: glam::Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            },
            ..desc()
        };
        assert_eq!(bad.validate(), Err(QuadLayerError::InvalidPose));
        let bad = QuadLayerDesc {
            pose: Pose {
                position: Vec3::ZERO,
                orientation: glam::Quat::from_xyzw(1.0e30, 0.0, 0.0, 1.0),
            },
            ..desc()
        };
        assert_eq!(bad.validate(), Err(QuadLayerError::InvalidPose));
    }

    #[test]
    fn quad_layer_and_texture_layout_serde_validate_state() {
        let desc = desc();
        let json = serde_json::to_string(&desc).unwrap();
        assert_eq!(serde_json::from_str::<QuadLayerDesc>(&json).unwrap(), desc);

        let base = serde_json::to_value(desc).unwrap();
        let huge_number: serde_json::Value = serde_json::from_str("1e39").unwrap();
        let mut bad_descs = Vec::new();
        for (field, value) in [
            ("width_m", serde_json::json!(0.0)),
            ("width_m", serde_json::json!(-0.5)),
            ("height_m", huge_number.clone()),
            ("pixel_width", serde_json::json!(0)),
            (
                "pixel_height",
                serde_json::json!(MAX_QUAD_PIXEL_DIMENSION + 1),
            ),
        ] {
            let mut bad = base.clone();
            bad[field] = value;
            bad_descs.push(bad);
        }
        let mut huge_orientation = base.clone();
        huge_orientation["pose"]["orientation"] = serde_json::json!([1e30, 0.0, 0.0, 1.0]);
        bad_descs.push(huge_orientation);
        let mut nonfinite_position = base;
        nonfinite_position["pose"]["position"] = serde_json::json!([0.0, huge_number, 0.0]);
        bad_descs.push(nonfinite_position);
        for bad in bad_descs {
            assert!(
                serde_json::from_value::<QuadLayerDesc>(bad.clone()).is_err(),
                "invalid QuadLayerDesc must be rejected: {bad}"
            );
        }

        let layout = desc.texture_layout(UiTextureFormat::Rgba8Unorm).unwrap();
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(
            serde_json::from_str::<QuadTextureLayout>(&json).unwrap(),
            layout
        );
        let base = serde_json::to_value(layout).unwrap();
        let mut bad_layouts = Vec::new();
        for (field, value) in [
            ("pixel_width", serde_json::json!(0)),
            (
                "pixel_height",
                serde_json::json!(MAX_QUAD_PIXEL_DIMENSION + 1),
            ),
            ("mip_levels", serde_json::json!(0)),
            ("bytes_per_row", serde_json::json!(layout.bytes_per_row + 4)),
            ("upload_bytes", serde_json::json!(layout.upload_bytes + 1)),
        ] {
            let mut bad = base.clone();
            bad[field] = value;
            bad_layouts.push(bad);
        }
        for bad in bad_layouts {
            assert!(
                serde_json::from_value::<QuadTextureLayout>(bad.clone()).is_err(),
                "invalid QuadTextureLayout must be rejected: {bad}"
            );
        }
    }

    #[test]
    fn swapchain_layout_serde_rejects_invalid_image_count() {
        let desc = desc();
        let layout = desc
            .swapchain_layout(UiTextureFormat::Rgba8Unorm, 3)
            .unwrap();
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(
            serde_json::from_str::<QuadSwapchainLayout>(&json).unwrap(),
            layout
        );

        let base = serde_json::to_value(layout).unwrap();
        for image_count in [0, MAX_UI_SWAPCHAIN_IMAGES + 1] {
            let mut bad = base.clone();
            bad["image_count"] = serde_json::json!(image_count);
            assert!(
                serde_json::from_value::<QuadSwapchainLayout>(bad.clone()).is_err(),
                "invalid QuadSwapchainLayout must be rejected: {bad}"
            );
        }
        let mut bad = base;
        bad["texture"]["pixel_width"] = serde_json::json!(0);
        assert!(serde_json::from_value::<QuadSwapchainLayout>(bad).is_err());
    }

    #[test]
    fn texture_layout_aligns_rows_to_wgpu_pitch() {
        let layout = QuadTextureLayout::new(1000, 600, UiTextureFormat::Rgba8UnormSrgb).unwrap();
        assert_eq!(layout.raw_bytes_per_row(), 4000);
        assert_eq!(layout.bytes_per_row, 4096);
        assert_eq!(layout.bytes_per_row % COPY_BYTES_PER_ROW_ALIGNMENT, 0);
        assert_eq!(layout.upload_bytes, 4096 * 600);
        assert!(layout.format.is_srgb());

        let two_mips =
            QuadTextureLayout::with_mip_levels(1000, 600, UiTextureFormat::Bgra8Unorm, 2).unwrap();
        assert_eq!(two_mips.bytes_per_row, 4096);
        assert_eq!(two_mips.upload_bytes, 4096 * 600 + 2048 * 300);
        assert!(!two_mips.format.is_srgb());
        assert_eq!(two_mips.format.name(), "Bgra8Unorm");
    }

    #[test]
    fn texture_and_swapchain_layouts_validate() {
        let desc = desc();
        let texture = desc.texture_layout(UiTextureFormat::Rgba8Unorm).unwrap();
        assert_eq!(texture.bytes_per_row, 6400);
        assert_eq!(texture.upload_bytes, 6400 * 900);
        let swapchain = desc
            .swapchain_layout(UiTextureFormat::Rgba8UnormSrgb, 3)
            .unwrap();
        assert_eq!(swapchain.image_count, 3);
        assert_eq!(swapchain.total_upload_bytes(), 3 * 6400 * 900);

        assert!(matches!(
            desc.swapchain_layout(UiTextureFormat::Rgba8Unorm, 0),
            Err(QuadLayerError::InvalidSwapchainImages { .. })
        ));
        assert!(matches!(
            desc.swapchain_layout(UiTextureFormat::Rgba8Unorm, MAX_UI_SWAPCHAIN_IMAGES + 1),
            Err(QuadLayerError::InvalidSwapchainImages { .. })
        ));
        assert!(matches!(
            QuadTextureLayout::new(0, 10, UiTextureFormat::Rgba8Unorm),
            Err(QuadLayerError::ZeroPixels { .. })
        ));
        assert!(matches!(
            QuadTextureLayout::with_mip_levels(1000, 600, UiTextureFormat::Rgba8Unorm, 11),
            Err(QuadLayerError::InvalidMipLevels { max: 10, .. })
        ));
        assert!(matches!(
            QuadTextureLayout::with_mip_levels(1000, 600, UiTextureFormat::Rgba8Unorm, 0),
            Err(QuadLayerError::InvalidMipLevels { .. })
        ));
    }

    #[test]
    fn local_and_world_geometry_match_uvs_and_pixels() {
        let desc = desc();
        let corners = desc.local_corners();
        assert_eq!(corners[0], Vec3::new(-0.8, 0.45, 0.0));
        assert_eq!(corners[1], Vec3::new(0.8, 0.45, 0.0));
        assert_eq!(corners[2], Vec3::new(0.8, -0.45, 0.0));
        assert_eq!(corners[3], Vec3::new(-0.8, -0.45, 0.0));
        assert_eq!(desc.world_corners()[0], Vec3::new(-0.8, 0.45, -2.0));

        assert_eq!(
            desc.pixel_to_local(Vec2::new(0.0, 0.0)),
            Vec3::new(-0.8, 0.45, 0.0)
        );
        assert_eq!(
            desc.pixel_to_local(Vec2::new(1600.0, 900.0)),
            Vec3::new(0.8, -0.45, 0.0)
        );
        assert_eq!(desc.pixel_to_local(Vec2::new(800.0, 450.0)), Vec3::ZERO);
        assert_close(desc.aspect_ratio(), 16.0 / 9.0);
        assert_close(desc.texture_aspect_ratio(), 16.0 / 9.0);
        let ppm = desc.pixels_per_meter();
        assert_close(ppm.x, 1000.0);
        assert_close(ppm.y, 1000.0);
        let texel = desc.texel_size_m();
        assert_close(texel.x, 0.001);
        assert_close(texel.y, 0.001);
    }

    #[test]
    fn quad_vertices_face_front_and_cover_uvs() {
        let desc = desc();
        let vertices = desc.vertices();
        assert_eq!(vertices.len(), 6);
        assert_eq!(vertices[0].uv, Vec2::new(0.0, 0.0));
        assert_eq!(vertices[0].position, Vec3::new(-0.8, 0.45, 0.0));
        assert_eq!(vertices[1].uv, Vec2::new(0.0, 1.0));
        assert_eq!(vertices[2].uv, Vec2::new(1.0, 1.0));
        for triangle in vertices.as_chunks::<3>().0 {
            let edge_a = triangle[1].position - triangle[0].position;
            let edge_b = triangle[2].position - triangle[0].position;
            assert!(
                edge_a.cross(edge_b).z > 0.0,
                "triangle must face +Z (counter-clockwise from the front)"
            );
        }
    }

    #[test]
    fn projects_corners_and_pixels_into_clip_space() {
        let desc = desc();
        let view_proj = Mat4::perspective_rh(90.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
        let projected = desc.project_corners(view_proj);
        for clip in projected {
            assert_close(clip.w, 2.0);
            let ndc_x = clip.x / clip.w;
            let ndc_y = clip.y / clip.w;
            assert!(ndc_x.abs() < 1.0);
            assert!(ndc_y.abs() < 1.0);
        }
        assert!(projected[0].y > 0.0);
        assert!(projected[0].x < 0.0);
        assert!(projected[2].x > 0.0);
        assert!(projected[2].y < 0.0);

        let center = desc.project_pixel(Vec2::new(800.0, 450.0), view_proj);
        assert_close(center.x / center.w, 0.0);
        assert_close(center.y / center.w, 0.0);
        assert_close(center.w, 2.0);
    }

    #[test]
    fn builds_layer_from_panel_and_resolves_head_lock() {
        let panel_pose = Pose::from_translation(Vec3::new(1.0, 1.5, -2.0));
        let panel = UiPanel::world(1.6, 0.9, 1600, 900, panel_pose).unwrap();
        let layer = QuadLayerDesc::from_panel(&panel, panel_pose, QuadSpace::Stage).unwrap();
        assert_eq!(layer.pose, panel_pose);
        assert_eq!(layer.space, QuadSpace::Stage);

        let offset = Pose::new(Vec3::new(0.0, 0.0, -1.5), glam::Quat::IDENTITY);
        let mut head_panel = UiPanel::head_locked(1.6, 0.9, 1600, 900, offset).unwrap();
        let head = Pose::new(Vec3::new(0.0, 1.7, 0.0), glam::Quat::IDENTITY);
        let layer =
            QuadLayerDesc::from_panel_at_head(&mut head_panel, head, QuadSpace::Stage).unwrap();
        assert_eq!(layer.pose.position, Vec3::new(0.0, 1.7, -1.5));
        let moved_head = Pose::new(Vec3::new(5.0, 1.7, 0.0), glam::Quat::IDENTITY);
        let layer_again =
            QuadLayerDesc::from_panel_at_head(&mut head_panel, moved_head, QuadSpace::Stage)
                .unwrap();
        assert_eq!(layer_again.pose, layer.pose);

        let view_layer =
            QuadLayerDesc::from_panel_at_head(&mut head_panel, head, QuadSpace::View).unwrap();
        assert_eq!(view_layer.space, QuadSpace::View);
        assert_eq!(
            view_layer.pose, offset,
            "View space layers are relative to the head"
        );

        let yawed_head = Pose::new(
            Vec3::new(1.0, 1.6, 0.0),
            glam::Quat::from_rotation_y(FRAC_PI_2),
        );
        let world_panel_pose = Pose::from_translation(Vec3::new(0.0, 1.6, -2.0));
        let mut world_panel = UiPanel::world(1.6, 0.9, 1600, 900, world_panel_pose).unwrap();
        let view_layer =
            QuadLayerDesc::from_panel_at_head(&mut world_panel, yawed_head, QuadSpace::View)
                .unwrap();
        assert_vec3_close(view_layer.pose.position, Vec3::new(2.0, 0.0, -1.0));
    }

    #[test]
    fn from_panel_at_head_rejects_invalid_pose_or_head() {
        let head = Pose::new(Vec3::new(0.0, 1.7, 0.0), glam::Quat::IDENTITY);
        let invalid_poses = [
            Pose {
                position: Vec3::new(f32::NAN, 0.0, 0.0),
                orientation: glam::Quat::IDENTITY,
            },
            Pose {
                position: Vec3::new(0.0, f32::INFINITY, 0.0),
                orientation: glam::Quat::IDENTITY,
            },
            Pose {
                position: Vec3::ZERO,
                orientation: glam::Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            },
            Pose {
                position: Vec3::ZERO,
                orientation: glam::Quat::from_xyzw(1.0e30, 0.0, 0.0, 1.0),
            },
        ];
        for invalid in invalid_poses {
            for space in [QuadSpace::Stage, QuadSpace::Local, QuadSpace::View] {
                let mut panel = UiPanel::world(1.6, 0.9, 1600, 900, invalid).unwrap();
                assert!(
                    matches!(
                        QuadLayerDesc::from_panel_at_head(&mut panel, head, space),
                        Err(QuadLayerError::InvalidPose)
                    ),
                    "invalid world pose must be rejected for {space:?}"
                );

                let mut head_locked = UiPanel::head_locked(1.6, 0.9, 1600, 900, invalid).unwrap();
                assert!(
                    matches!(
                        QuadLayerDesc::from_panel_at_head(&mut head_locked, head, space),
                        Err(QuadLayerError::InvalidPose)
                    ),
                    "invalid head-locked offset must be rejected for {space:?}"
                );

                let mut valid_panel = UiPanel::world(
                    1.6,
                    0.9,
                    1600,
                    900,
                    Pose::from_translation(Vec3::new(0.0, 1.7, -2.0)),
                )
                .unwrap();
                assert!(
                    matches!(
                        QuadLayerDesc::from_panel_at_head(&mut valid_panel, invalid, space),
                        Err(QuadLayerError::InvalidPose)
                    ),
                    "invalid head pose must be rejected for {space:?}"
                );
            }
        }
    }
}
