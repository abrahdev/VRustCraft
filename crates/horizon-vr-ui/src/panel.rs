//! Spatial UI panels, ray hit-testing and Starling coordinate mapping.
//!
//! # Conventions
//!
//! * **Panel-local space** is right-handed: `+X` right, `+Y` up, and the
//!   panel lies on the `z = 0` plane with its front face toward `+Z`. A panel
//!   with [`Pose::IDENTITY`] sits at the stage origin facing a viewer on the
//!   positive `Z` side (OpenXR stage space: `-Z` forward, `+Y` up).
//! * **Texture and pixel coordinates** follow Starling's 2D convention:
//!   top-left origin, `+X` right, `+Y` down. UV `(0, 0)` is the top-left
//!   corner and `(1, 1)` the bottom-right corner; pixels span
//!   `0..pixel_width` and `0..pixel_height`.
//! * **Starling screen coordinates** are GUI pixels (`HudBatch::width` by
//!   `HudBatch::height`), top-left origin. [`StarlingScreen`] also converts
//!   them to the physical window pixels `CursorMoved` carries
//!   (`window = (gui + origin) * gui_scale`), matching
//!   `Game::interface_point`/`interface_window_point`.
//!
//! [`PanelSpace::HeadLocked`] panels are *lazily*
//! head-locked: the first [`UiPanel::resolved_pose`] computes the panel pose
//! from the head pose and caches it, so the panel stays fixed in the world
//! while the player moves their head (comfortable menus, no glued panel).
//! Calling [`UiPanel::recenter`] (or [`UiPanel::clear_anchor`] followed by
//! [`UiPanel::resolved_pose`]) anchors it again in front of the head.

use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::quad_layer::{MAX_QUAD_PIXEL_DIMENSION, MAX_QUAD_SIZE_M, MIN_QUAD_SIZE_M};

/// Default maximum ray distance for panel hit-testing, in metres.
pub const DEFAULT_MAX_RAY_DISTANCE_M: f32 = 10.0;
/// Largest absolute position coordinate kept for a [`Pose`], in metres.
pub const MAX_POSE_COORDINATE: f32 = 1.0e6;

/// Panel edge tolerance for classifying a hit as inside, in metres.
const EDGE_TOLERANCE_M: f32 = 1.0e-4;
/// Local ray-direction Z below which the ray counts as parallel to the panel.
const PARALLEL_EPSILON: f32 = 1.0e-6;

fn sanitize_position_coordinate(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-MAX_POSE_COORDINATE, MAX_POSE_COORDINATE)
    } else {
        0.0
    }
}

fn sanitize_position(position: Vec3) -> Vec3 {
    Vec3::new(
        sanitize_position_coordinate(position.x),
        sanitize_position_coordinate(position.y),
        sanitize_position_coordinate(position.z),
    )
}

fn sanitize_orientation(orientation: Quat) -> Quat {
    let length_squared = orientation.length_squared();
    if length_squared.is_finite() && length_squared > 1e-12 {
        let normalized = orientation.normalize();
        if normalized.is_finite() {
            normalized
        } else {
            Quat::IDENTITY
        }
    } else {
        Quat::IDENTITY
    }
}

/// A rigid transform: rotation followed by translation.
///
/// For a `world_from_panel` pose, `position` is the panel centre in
/// world/stage space and `orientation` maps panel-local axes to world axes.
/// Convert to and from OpenXR's `XrPosef` fields with
/// [`Pose::to_xr_quat_pos`] and [`Pose::from_xr_quat_pos`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub orientation: Quat,
}

impl Default for Pose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Pose {
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
    };

    /// Builds a pose with a sanitized position and normalized orientation.
    ///
    /// Non-finite position components become `0` and magnitudes beyond
    /// `±`[`MAX_POSE_COORDINATE`] are clamped. A zero or non-finite
    /// orientation falls back to identity.
    pub fn new(position: Vec3, orientation: Quat) -> Self {
        Self {
            position: sanitize_position(position),
            orientation: sanitize_orientation(orientation),
        }
    }

    /// Builds a translation-only pose.
    pub fn from_translation(position: Vec3) -> Self {
        Self::new(position, Quat::IDENTITY)
    }

    /// Builds a pose from an OpenXR `(x, y, z, w)` quaternion and `(x, y, z)`
    /// position.
    pub fn from_xr_quat_pos(orientation: [f32; 4], position: [f32; 3]) -> Self {
        Self::new(
            Vec3::from_array(position),
            Quat::from_xyzw(
                orientation[0],
                orientation[1],
                orientation[2],
                orientation[3],
            ),
        )
    }

    /// The pose as OpenXR `(x, y, z, w)` quaternion and `(x, y, z)` position.
    pub fn to_xr_quat_pos(self) -> ([f32; 4], [f32; 3]) {
        let orientation = sanitize_orientation(self.orientation);
        (
            orientation.to_array(),
            sanitize_position(self.position).to_array(),
        )
    }

    fn normalized_orientation(self) -> Quat {
        sanitize_orientation(self.orientation)
    }

    /// Applies the pose to a point in the local frame.
    pub fn transform_point(self, point: Vec3) -> Vec3 {
        sanitize_position(self.position) + self.normalized_orientation() * point
    }

    /// Rotates a direction in the local frame into the parent frame.
    pub fn transform_vector(self, vector: Vec3) -> Vec3 {
        self.normalized_orientation() * vector
    }

    /// The inverse transform.
    pub fn inverse(self) -> Self {
        let orientation = self.normalized_orientation().conjugate();
        let position = sanitize_position(-(orientation * sanitize_position(self.position)));
        Self {
            position,
            orientation,
        }
    }

    /// Composition: `self` applied after `other` (`self * other`).
    pub fn compose(self, other: Self) -> Self {
        Self {
            position: sanitize_position(self.transform_point(other.position)),
            orientation: sanitize_orientation(
                self.normalized_orientation() * other.normalized_orientation(),
            ),
        }
    }

    /// The forward (`-Z`) direction in the parent frame.
    pub fn forward(self) -> Vec3 {
        self.transform_vector(Vec3::NEG_Z)
    }

    /// Whether every component is finite.
    pub fn is_finite(self) -> bool {
        self.position.is_finite() && self.orientation.is_finite()
    }
}

impl std::ops::Mul for Pose {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        self.compose(rhs)
    }
}

/// Whether `pose` is finite and has a normalizable non-zero rotation.
pub(crate) fn is_valid_pose(pose: Pose) -> bool {
    let length_squared = pose.orientation.length_squared();
    pose.position.is_finite()
        && pose.orientation.is_finite()
        && length_squared.is_finite()
        && length_squared > 1e-12
}

impl Serialize for Pose {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        #[derive(Serialize)]
        struct RawPose {
            position: [f32; 3],
            orientation: [f32; 4],
        }
        RawPose {
            position: self.position.to_array(),
            orientation: self.orientation.to_array(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Pose {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawPose {
            position: [f32; 3],
            orientation: [f32; 4],
        }
        let raw = RawPose::deserialize(deserializer)?;
        let position = Vec3::from_array(raw.position);
        let orientation = Quat::from_xyzw(
            raw.orientation[0],
            raw.orientation[1],
            raw.orientation[2],
            raw.orientation[3],
        );
        if !is_valid_pose(Pose {
            position,
            orientation,
        }) {
            return Err(serde::de::Error::custom(
                "pose position and orientation must be finite and orientation non-zero",
            ));
        }
        Ok(Self::new(position, orientation))
    }
}

/// Where a [`UiPanel`] lives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PanelSpace {
    /// Fixed in world/stage space at the given pose.
    World(Pose),
    /// Placed relative to the head pose through `offset_from_head`, then
    /// anchored lazily in world space (see [`UiPanel::resolved_pose`]).
    HeadLocked { offset_from_head: Pose },
}

/// Parameters for [`UiPanel::hit_test`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitTestParams {
    /// Maximum distance along the ray, in metres.
    pub max_distance_m: f32,
    /// When the ray meets the panel plane outside the quad, clamp the hit
    /// point to the nearest edge (`clipped = true`) instead of returning
    /// [`PanelMiss::Outside`].
    pub clip_to_panel: bool,
}

impl Default for HitTestParams {
    fn default() -> Self {
        Self {
            max_distance_m: DEFAULT_MAX_RAY_DISTANCE_M,
            clip_to_panel: false,
        }
    }
}

/// Why a ray did not hit a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelMiss {
    /// Ray direction is zero or non-finite, the ray origin is non-finite,
    /// `max_distance_m` is non-finite or not positive, or the panel dimensions
    /// are invalid.
    InvalidRay,
    /// The ray is parallel or coplanar with the panel plane.
    Parallel,
    /// The plane intersection lies behind the ray origin (`t < 0`).
    Behind,
    /// The plane intersection is farther than `max_distance_m`.
    TooFar { distance_m: f32 },
    /// The ray met the plane outside the quad and clipping is disabled.
    Outside,
}

/// A ray intersection with a panel quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelHit {
    /// Distance along the normalized ray, in metres.
    pub distance_m: f32,
    /// Hit point in panel-local space (metres, `+X` right, `+Y` up, `z = 0`),
    /// clamped to the quad when `clipped` is true.
    pub local_point: Vec3,
    /// Texture coordinates, top-left origin: `(0, 0)` top-left, `(1, 1)`
    /// bottom-right, clamped to `0..=1`.
    pub uv: Vec2,
    /// Panel pixel coordinates, top-left origin, clamped to the texture bounds.
    pub pixel: Vec2,
    /// True when the ray crossed the plane outside the quad and the hit was
    /// clamped to the nearest edge.
    pub clipped: bool,
}

/// Errors constructing a [`UiPanel`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PanelError {
    #[error("panel pixel size must be non-zero (got {pixel_width}x{pixel_height})")]
    ZeroPixels { pixel_width: u32, pixel_height: u32 },
    #[error("panel pixel size {pixel_width}x{pixel_height} exceeds the {max}-pixel limit")]
    PixelsTooLarge {
        pixel_width: u32,
        pixel_height: u32,
        max: u32,
    },
    #[error("panel size {width_m} x {height_m} m must be finite and within {min}..={max} m")]
    InvalidSizeM {
        width_m: f32,
        height_m: f32,
        min: f32,
        max: f32,
    },
}

/// A rectangular UI surface that can be hit-tested by a controller ray.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UiPanel {
    /// Physical width in metres.
    pub width_m: f32,
    /// Physical height in metres.
    pub height_m: f32,
    /// Texture width in pixels.
    pub pixel_width: u32,
    /// Texture height in pixels.
    pub pixel_height: u32,
    /// World pose or head-relative offset, depending on `space`.
    pub space: PanelSpace,
    /// Cached world pose of a lazily head-locked panel.
    #[serde(skip)]
    anchor: Option<Pose>,
}

impl<'de> Deserialize<'de> for UiPanel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawUiPanel {
            width_m: f32,
            height_m: f32,
            pixel_width: u32,
            pixel_height: u32,
            space: PanelSpace,
        }
        let raw = RawUiPanel::deserialize(deserializer)?;
        Self::new(
            raw.space,
            raw.width_m,
            raw.height_m,
            raw.pixel_width,
            raw.pixel_height,
        )
        .map_err(serde::de::Error::custom)
    }
}

impl UiPanel {
    /// Creates a panel at an explicit space.
    pub fn new(
        space: PanelSpace,
        width_m: f32,
        height_m: f32,
        pixel_width: u32,
        pixel_height: u32,
    ) -> Result<Self, PanelError> {
        if pixel_width == 0 || pixel_height == 0 {
            return Err(PanelError::ZeroPixels {
                pixel_width,
                pixel_height,
            });
        }
        if pixel_width > MAX_QUAD_PIXEL_DIMENSION || pixel_height > MAX_QUAD_PIXEL_DIMENSION {
            return Err(PanelError::PixelsTooLarge {
                pixel_width,
                pixel_height,
                max: MAX_QUAD_PIXEL_DIMENSION,
            });
        }
        let size_ok =
            |value: f32| value.is_finite() && (MIN_QUAD_SIZE_M..=MAX_QUAD_SIZE_M).contains(&value);
        if !size_ok(width_m) || !size_ok(height_m) {
            return Err(PanelError::InvalidSizeM {
                width_m,
                height_m,
                min: MIN_QUAD_SIZE_M,
                max: MAX_QUAD_SIZE_M,
            });
        }
        Ok(Self {
            width_m,
            height_m,
            pixel_width,
            pixel_height,
            space,
            anchor: None,
        })
    }

    /// Creates a panel fixed in world/stage space.
    pub fn world(
        width_m: f32,
        height_m: f32,
        pixel_width: u32,
        pixel_height: u32,
        pose: Pose,
    ) -> Result<Self, PanelError> {
        Self::new(
            PanelSpace::World(pose),
            width_m,
            height_m,
            pixel_width,
            pixel_height,
        )
    }

    /// Creates a lazily head-locked panel.
    ///
    /// `offset_from_head` is in head-local space; `(0, 0, -1.5)` with identity
    /// rotation places it 1.5 m in front of the head (`-Z` is forward).
    pub fn head_locked(
        width_m: f32,
        height_m: f32,
        pixel_width: u32,
        pixel_height: u32,
        offset_from_head: Pose,
    ) -> Result<Self, PanelError> {
        Self::new(
            PanelSpace::HeadLocked { offset_from_head },
            width_m,
            height_m,
            pixel_width,
            pixel_height,
        )
    }

    pub fn is_head_locked(&self) -> bool {
        matches!(self.space, PanelSpace::HeadLocked { .. })
    }

    pub fn size_m(&self) -> Vec2 {
        Vec2::new(self.width_m, self.height_m)
    }

    pub fn pixel_size(&self) -> Vec2 {
        Vec2::new(self.pixel_width as f32, self.pixel_height as f32)
    }

    /// Replaces the space and clears any cached head-lock anchor.
    pub fn set_space(&mut self, space: PanelSpace) {
        self.space = space;
        self.anchor = None;
    }

    /// Updates the world pose of a [`PanelSpace::World`] panel.
    pub fn set_world_pose(&mut self, pose: Pose) {
        if let PanelSpace::World(world) = &mut self.space {
            *world = pose;
        }
    }

    /// Forgets the head-lock anchor so the next [`UiPanel::resolved_pose`]
    /// re-anchors the panel to the current head pose.
    pub fn clear_anchor(&mut self) {
        self.anchor = None;
    }

    /// The panel's world pose for this frame.
    ///
    /// World panels return their fixed pose. Head-locked panels lazily anchor
    /// on the first call (`head_pose * offset_from_head`) and keep returning
    /// that cached world pose until [`UiPanel::recenter`] or
    /// [`UiPanel::clear_anchor`] is called.
    pub fn resolved_pose(&mut self, head_pose: Pose) -> Pose {
        match self.space {
            PanelSpace::World(pose) => pose,
            PanelSpace::HeadLocked { offset_from_head } => {
                if let Some(anchor) = self.anchor {
                    anchor
                } else {
                    let anchor = head_pose.compose(offset_from_head);
                    self.anchor = Some(anchor);
                    anchor
                }
            }
        }
    }

    /// Re-anchors a head-locked panel in front of `head_pose` and returns its
    /// resolved pose. World panels are unchanged.
    pub fn recenter(&mut self, head_pose: Pose) -> Pose {
        match self.space {
            PanelSpace::World(pose) => pose,
            PanelSpace::HeadLocked { offset_from_head } => {
                let anchor = head_pose.compose(offset_from_head);
                self.anchor = Some(anchor);
                anchor
            }
        }
    }

    /// Hit-tests a ray given in world/stage space against this panel,
    /// resolving a lazy head-locked anchor if needed.
    pub fn hit_test(
        &mut self,
        head_pose: Pose,
        ray_origin: Vec3,
        ray_direction: Vec3,
        params: HitTestParams,
    ) -> Result<PanelHit, PanelMiss> {
        let pose = self.resolved_pose(head_pose);
        self.hit_test_at(pose, ray_origin, ray_direction, params)
    }

    /// Hit-tests a ray against this panel using an explicit panel pose.
    ///
    /// The direction does not need to be normalized; distances are always
    /// returned along the normalized direction.
    pub fn hit_test_at(
        &self,
        pose: Pose,
        ray_origin: Vec3,
        ray_direction: Vec3,
        params: HitTestParams,
    ) -> Result<PanelHit, PanelMiss> {
        if !is_valid_pose(pose)
            || !self.width_m.is_finite()
            || self.width_m <= 0.0
            || !self.height_m.is_finite()
            || self.height_m <= 0.0
            || self.pixel_width == 0
            || self.pixel_height == 0
            || !ray_origin.is_finite()
            || !ray_direction.is_finite()
            || !params.max_distance_m.is_finite()
            || params.max_distance_m <= 0.0
        {
            return Err(PanelMiss::InvalidRay);
        }
        let direction_length_squared = ray_direction.length_squared();
        if !direction_length_squared.is_finite() || direction_length_squared <= 1e-12 {
            return Err(PanelMiss::InvalidRay);
        }
        let direction = ray_direction / direction_length_squared.sqrt();

        let inverse = pose.inverse();
        let local_origin = inverse.transform_point(ray_origin);
        let local_direction = inverse.transform_vector(direction);
        if !local_origin.is_finite() || !local_direction.is_finite() {
            return Err(PanelMiss::InvalidRay);
        }
        if local_direction.z.abs() <= PARALLEL_EPSILON {
            return Err(PanelMiss::Parallel);
        }
        if local_origin.z < 0.0 {
            return Err(PanelMiss::Behind);
        }

        let distance_m = -local_origin.z / local_direction.z;
        if !distance_m.is_finite() {
            return Err(PanelMiss::Parallel);
        }
        if distance_m < 0.0 {
            return Err(PanelMiss::Behind);
        }
        if distance_m > params.max_distance_m {
            return Err(PanelMiss::TooFar { distance_m });
        }

        let plane_point = local_origin + local_direction * distance_m;
        let half_width = self.width_m * 0.5;
        let half_height = self.height_m * 0.5;
        let clamped_x = plane_point.x.clamp(-half_width, half_width);
        let clamped_y = plane_point.y.clamp(-half_height, half_height);
        let outside = plane_point.x < -half_width - EDGE_TOLERANCE_M
            || plane_point.x > half_width + EDGE_TOLERANCE_M
            || plane_point.y < -half_height - EDGE_TOLERANCE_M
            || plane_point.y > half_height + EDGE_TOLERANCE_M;
        if outside && !params.clip_to_panel {
            return Err(PanelMiss::Outside);
        }

        let u = ((clamped_x + half_width) / self.width_m).clamp(0.0, 1.0);
        let v = ((half_height - clamped_y) / self.height_m).clamp(0.0, 1.0);
        let uv = Vec2::new(u, v);
        Ok(PanelHit {
            distance_m,
            local_point: Vec3::new(clamped_x, clamped_y, 0.0),
            uv,
            pixel: uv * self.pixel_size(),
            clipped: outside,
        })
    }

    /// Converts top-left-origin panel pixels to UV coordinates.
    pub fn pixel_to_uv(&self, pixel: Vec2) -> Vec2 {
        Vec2::new(
            pixel.x / self.pixel_width as f32,
            pixel.y / self.pixel_height as f32,
        )
    }

    /// Converts UV coordinates to top-left-origin panel pixels.
    pub fn uv_to_pixel(&self, uv: Vec2) -> Vec2 {
        Vec2::new(
            uv.x * self.pixel_width as f32,
            uv.y * self.pixel_height as f32,
        )
    }

    /// Converts UV coordinates to Starling GUI screen coordinates.
    pub fn uv_to_screen(&self, uv: Vec2, screen: &StarlingScreen) -> Vec2 {
        screen.uv_to_gui(uv)
    }

    /// Converts Starling GUI screen coordinates to UV coordinates.
    pub fn screen_to_uv(&self, screen_point: Vec2, screen: &StarlingScreen) -> Vec2 {
        screen.gui_to_uv(screen_point)
    }

    /// Converts panel pixels to Starling GUI screen coordinates.
    pub fn pixel_to_screen(&self, pixel: Vec2, screen: &StarlingScreen) -> Vec2 {
        screen.uv_to_gui(self.pixel_to_uv(pixel))
    }

    /// Converts Starling GUI screen coordinates to panel pixels.
    pub fn screen_to_pixel(&self, screen_point: Vec2, screen: &StarlingScreen) -> Vec2 {
        self.uv_to_pixel(screen.gui_to_uv(screen_point))
    }

    /// Converts panel pixels to physical window pixels for `CursorMoved`
    /// (the inverse of `Game::interface_point`).
    pub fn pixel_to_window(&self, pixel: Vec2, screen: &StarlingScreen) -> Vec2 {
        screen.gui_to_window(self.pixel_to_screen(pixel, screen))
    }

    /// Converts physical window pixels (as carried by `CursorMoved`) to panel
    /// pixels.
    pub fn window_to_pixel(&self, window_pixel: Vec2, screen: &StarlingScreen) -> Vec2 {
        self.screen_to_pixel(screen.window_to_gui(window_pixel), screen)
    }
}

/// Starling's screen layout, mapping between GUI pixels and physical window
/// pixels.
///
/// `gui_size` is the exact GUI-pixel extent of the framebuffer
/// (`framebuffer_px / gui_scale`, unrounded), `gui_scale` is physical pixels
/// per GUI pixel (`HudBatch::scale`), and `origin` is the GUI-coordinate offset
/// of the UI area (`Game::interface_origin`, usually zero).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarlingScreen {
    pub gui_size: Vec2,
    pub gui_scale: f32,
    pub origin: Vec2,
}

fn sanitize_positive(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}

fn sanitize_origin(origin: [f32; 2]) -> Vec2 {
    Vec2::new(
        if origin[0].is_finite() {
            origin[0]
        } else {
            0.0
        },
        if origin[1].is_finite() {
            origin[1]
        } else {
            0.0
        },
    )
}

impl StarlingScreen {
    /// Builds the layout for a framebuffer rendered at `gui_scale`.
    ///
    /// `gui_size` uses the exact (unrounded) `framebuffer_px / gui_scale`
    /// extent, so `uv_to_gui` endpoints map back to the framebuffer edges
    /// instead of overflowing by a rounded-up pixel. Non-finite or
    /// non-positive scales and extents fall back to `1.0`, and non-finite
    /// origin components fall back to `0.0`.
    pub fn new(framebuffer_px: [u32; 2], gui_scale: f32, origin: [f32; 2]) -> Self {
        let gui_scale = sanitize_positive(gui_scale);
        let gui_size = Vec2::new(
            sanitize_positive(framebuffer_px[0] as f32 / gui_scale),
            sanitize_positive(framebuffer_px[1] as f32 / gui_scale),
        );
        Self {
            gui_size,
            gui_scale,
            origin: sanitize_origin(origin),
        }
    }

    /// Builds the layout from explicit GUI dimensions and scale.
    ///
    /// Non-finite or non-positive sizes and scales fall back to `1.0`, and
    /// non-finite origin components fall back to `0.0`.
    pub fn from_gui_size(gui_size: [f32; 2], gui_scale: f32, origin: [f32; 2]) -> Self {
        Self {
            gui_size: Vec2::new(
                sanitize_positive(gui_size[0]),
                sanitize_positive(gui_size[1]),
            ),
            gui_scale: sanitize_positive(gui_scale),
            origin: sanitize_origin(origin),
        }
    }

    /// Converts UV coordinates to GUI screen coordinates (`uv * gui_size - origin`).
    pub fn uv_to_gui(&self, uv: Vec2) -> Vec2 {
        uv * self.gui_size - self.origin
    }

    /// Converts GUI screen coordinates to UV coordinates (`(gui + origin) / gui_size`).
    pub fn gui_to_uv(&self, gui: Vec2) -> Vec2 {
        Vec2::new(
            (gui.x + self.origin.x) / self.gui_size.x,
            (gui.y + self.origin.y) / self.gui_size.y,
        )
    }

    /// Converts GUI screen coordinates to physical window pixels
    /// (`(gui + origin) * gui_scale`).
    pub fn gui_to_window(&self, gui: Vec2) -> Vec2 {
        (gui + self.origin) * self.gui_scale
    }

    /// Converts physical window pixels to GUI screen coordinates
    /// (`window / gui_scale - origin`).
    pub fn window_to_gui(&self, window: Vec2) -> Vec2 {
        window / self.gui_scale - self.origin
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_vec2_close(actual: Vec2, expected: Vec2) {
        assert_close(actual.x, expected.x);
        assert_close(actual.y, expected.y);
    }

    fn assert_vec3_close(actual: Vec3, expected: Vec3) {
        assert_close(actual.x, expected.x);
        assert_close(actual.y, expected.y);
        assert_close(actual.z, expected.z);
    }

    fn panel() -> UiPanel {
        UiPanel::world(1.6, 0.8, 1024, 512, Pose::IDENTITY).unwrap()
    }

    fn ray_towards(origin: Vec3, target: Vec3) -> (Vec3, Vec3) {
        (origin, (target - origin).normalize())
    }

    #[test]
    fn center_hit_maps_to_center_uv_and_pixel() {
        let mut panel = panel();
        let hit = panel
            .hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::NEG_Z,
                HitTestParams::default(),
            )
            .unwrap();
        assert_close(hit.distance_m, 2.0);
        assert_vec2_close(hit.uv, Vec2::new(0.5, 0.5));
        assert_vec2_close(hit.pixel, Vec2::new(512.0, 256.0));
        assert_vec3_close(hit.local_point, Vec3::ZERO);
        assert!(!hit.clipped);
    }

    #[test]
    fn inside_hit_maps_to_uv_and_pixel() {
        let mut panel = panel();
        let origin = Vec3::new(0.0, 0.0, 2.0);
        let target = Vec3::new(-0.4, 0.2, 0.0);
        let (origin, direction) = ray_towards(origin, target);
        let hit = panel
            .hit_test(Pose::IDENTITY, origin, direction, HitTestParams::default())
            .unwrap();
        assert_vec2_close(hit.uv, Vec2::new(0.25, 0.25));
        assert_vec2_close(hit.pixel, Vec2::new(256.0, 128.0));
        assert_vec3_close(hit.local_point, target);
        assert!(!hit.clipped);
        assert_close(hit.distance_m, target.distance(origin));

        let target = Vec3::new(0.6, -0.3, 0.0);
        let (_, direction) = ray_towards(origin, target);
        let hit = panel
            .hit_test(Pose::IDENTITY, origin, direction, HitTestParams::default())
            .unwrap();
        assert_vec2_close(hit.uv, Vec2::new(0.875, 0.875));
        assert_vec2_close(hit.pixel, Vec2::new(896.0, 448.0));
    }

    #[test]
    fn edge_hits_are_inside() {
        let mut panel = panel();
        let origin = Vec3::new(0.0, 0.0, 2.0);
        for (target, expected_uv, expected_pixel) in [
            (
                Vec3::new(0.8, 0.4, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(1024.0, 0.0),
            ),
            (
                Vec3::new(-0.8, -0.4, 0.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(0.0, 512.0),
            ),
            (
                Vec3::new(0.8, -0.4, 0.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(1024.0, 512.0),
            ),
        ] {
            let (origin, direction) = ray_towards(origin, target);
            let hit = panel
                .hit_test(Pose::IDENTITY, origin, direction, HitTestParams::default())
                .unwrap();
            assert!(!hit.clipped);
            assert_vec2_close(hit.uv, expected_uv);
            assert_vec2_close(hit.pixel, expected_pixel);
        }
    }

    #[test]
    fn outside_hit_is_rejected_or_clipped_to_the_edge() {
        let mut panel = panel();
        let origin = Vec3::new(0.0, 0.0, 2.0);
        let target = Vec3::new(1.2, 0.0, 0.0);
        let (origin, direction) = ray_towards(origin, target);

        let strict = panel.hit_test(
            Pose::IDENTITY,
            origin,
            direction,
            HitTestParams {
                clip_to_panel: false,
                ..HitTestParams::default()
            },
        );
        assert_eq!(strict, Err(PanelMiss::Outside));

        let clipped = panel
            .hit_test(
                Pose::IDENTITY,
                origin,
                direction,
                HitTestParams {
                    clip_to_panel: true,
                    ..HitTestParams::default()
                },
            )
            .unwrap();
        assert!(clipped.clipped);
        assert_close(clipped.local_point.x, 0.8);
        assert_vec2_close(clipped.uv, Vec2::new(1.0, 0.5));
        assert_vec2_close(clipped.pixel, Vec2::new(1024.0, 256.0));

        let target = Vec3::new(0.0, -0.8, 0.0);
        let (origin, direction) = ray_towards(Vec3::new(0.0, 0.0, 2.0), target);
        let clipped = panel
            .hit_test(
                Pose::IDENTITY,
                origin,
                direction,
                HitTestParams {
                    clip_to_panel: true,
                    ..HitTestParams::default()
                },
            )
            .unwrap();
        assert!(clipped.clipped);
        assert_close(clipped.local_point.y, -0.4);
        assert_vec2_close(clipped.uv, Vec2::new(0.5, 1.0));
        assert_vec2_close(clipped.pixel, Vec2::new(512.0, 512.0));
    }

    #[test]
    fn ray_behind_parallel_or_invalid_is_rejected() {
        let mut panel = panel();
        let params = HitTestParams::default();
        assert_eq!(
            panel.hit_test(Pose::IDENTITY, Vec3::new(0.0, 0.0, 2.0), Vec3::Z, params),
            Err(PanelMiss::Behind)
        );
        assert_eq!(
            panel.hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, -2.0),
                Vec3::NEG_Z,
                params
            ),
            Err(PanelMiss::Behind)
        );
        assert_eq!(
            panel.hit_test(Pose::IDENTITY, Vec3::new(0.0, 0.0, -2.0), Vec3::Z, params),
            Err(PanelMiss::Behind),
            "a ray arriving at the back face from behind must be rejected"
        );
        assert_eq!(
            panel.hit_test(Pose::IDENTITY, Vec3::new(0.0, 0.0, 2.0), Vec3::X, params),
            Err(PanelMiss::Parallel)
        );
        assert_eq!(
            panel.hit_test(Pose::IDENTITY, Vec3::new(0.0, 0.0, 2.0), Vec3::ZERO, params),
            Err(PanelMiss::InvalidRay)
        );
        assert_eq!(
            panel.hit_test(
                Pose::IDENTITY,
                Vec3::new(f32::NAN, 0.0, 2.0),
                Vec3::NEG_Z,
                params
            ),
            Err(PanelMiss::InvalidRay)
        );
        assert_eq!(
            panel.hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::NEG_Z,
                HitTestParams {
                    max_distance_m: 0.0,
                    clip_to_panel: false,
                }
            ),
            Err(PanelMiss::InvalidRay)
        );
    }

    #[test]
    fn max_distance_is_enforced() {
        let mut panel = panel();
        let near = HitTestParams {
            max_distance_m: 4.0,
            clip_to_panel: false,
        };
        assert_eq!(
            panel.hit_test(Pose::IDENTITY, Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, near),
            Err(PanelMiss::TooFar { distance_m: 5.0 })
        );
        let exactly = HitTestParams {
            max_distance_m: 5.0,
            clip_to_panel: false,
        };
        let hit = panel
            .hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::NEG_Z,
                exactly,
            )
            .unwrap();
        assert_close(hit.distance_m, 5.0);
    }

    #[test]
    fn rotated_panel_hit_maps_uv_and_pixel() {
        let pose = Pose::new(Vec3::new(2.0, 0.0, 0.0), Quat::from_rotation_y(FRAC_PI_2));
        let mut panel = UiPanel::world(1.6, 0.8, 1024, 512, pose).unwrap();
        let front_origin = Vec3::new(4.0, 0.0, 0.0);
        let target = pose.transform_point(Vec3::new(0.4, 0.2, 0.0));
        let (origin, direction) = ray_towards(front_origin, target);
        let hit = panel
            .hit_test(Pose::IDENTITY, origin, direction, HitTestParams::default())
            .unwrap();
        assert_close(hit.distance_m, target.distance(front_origin));
        assert_vec2_close(hit.uv, Vec2::new(0.75, 0.25));
        assert_vec2_close(hit.pixel, Vec2::new(768.0, 128.0));
        let world_point = origin + direction * hit.distance_m;
        assert_vec3_close(world_point, target);

        let hit = panel
            .hit_test(
                Pose::IDENTITY,
                front_origin,
                Vec3::NEG_X,
                HitTestParams::default(),
            )
            .unwrap();
        assert_close(hit.distance_m, 2.0);
        assert_vec2_close(hit.uv, Vec2::new(0.5, 0.5));

        assert_eq!(
            panel.hit_test(
                Pose::IDENTITY,
                Vec3::ZERO,
                Vec3::X,
                HitTestParams::default()
            ),
            Err(PanelMiss::Behind),
            "the rotated panel's front faces +X"
        );
    }

    #[test]
    fn head_locked_panel_anchors_lazily_and_recenters() {
        let offset = Pose::new(Vec3::new(0.0, 0.0, -1.5), Quat::IDENTITY);
        let mut panel = UiPanel::head_locked(1.6, 0.9, 1600, 900, offset).unwrap();
        assert!(panel.is_head_locked());

        let head0 = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let pose0 = panel.resolved_pose(head0);
        assert_vec3_close(pose0.position, Vec3::new(0.0, 1.6, -1.5));

        let head1 = Pose::new(Vec3::new(2.0, 1.6, 0.0), Quat::IDENTITY);
        assert_eq!(panel.resolved_pose(head1), pose0);
        assert_eq!(panel.recenter(head1).position, Vec3::new(2.0, 1.6, -1.5));
        assert_eq!(
            panel.resolved_pose(head0).position,
            Vec3::new(2.0, 1.6, -1.5)
        );

        panel.clear_anchor();
        let head2 = Pose::new(Vec3::new(3.0, 1.6, 0.0), Quat::IDENTITY);
        assert_eq!(
            panel.resolved_pose(head2).position,
            Vec3::new(3.0, 1.6, -1.5)
        );

        let yawed_head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::from_rotation_y(FRAC_PI_2));
        panel.clear_anchor();
        let yawed = panel.resolved_pose(yawed_head);
        assert_vec3_close(yawed.position, Vec3::new(-1.5, 1.6, 0.0));
    }

    #[test]
    fn world_panel_ignores_head_pose() {
        let world_pose = Pose::from_translation(Vec3::new(1.0, 2.0, -3.0));
        let mut panel = UiPanel::world(1.6, 0.9, 1600, 900, world_pose).unwrap();
        let head = Pose::new(Vec3::new(9.0, 9.0, 9.0), Quat::from_rotation_y(1.0));
        assert_eq!(panel.resolved_pose(head), world_pose);
        assert_eq!(panel.recenter(head), world_pose);
    }

    #[test]
    fn panel_pixel_starling_screen_and_window_round_trip() {
        let panel = panel();
        let screen = StarlingScreen::new([1024, 512], 2.0, [8.0, 4.0]);
        assert_vec2_close(screen.gui_size, Vec2::new(512.0, 256.0));

        let pixel = Vec2::new(256.0, 128.0);
        let uv = panel.pixel_to_uv(pixel);
        assert_vec2_close(uv, Vec2::new(0.25, 0.25));
        assert_vec2_close(panel.uv_to_pixel(uv), pixel);

        let gui = panel.pixel_to_screen(pixel, &screen);
        assert_vec2_close(gui, Vec2::new(120.0, 60.0));
        assert_vec2_close(panel.screen_to_pixel(gui, &screen), pixel);
        assert_vec2_close(screen.window_to_gui(screen.gui_to_window(gui)), gui);

        let window = panel.pixel_to_window(pixel, &screen);
        assert_vec2_close(window, Vec2::new(256.0, 128.0));
        assert_vec2_close(panel.window_to_pixel(window, &screen), pixel);

        assert_vec2_close(
            panel.pixel_to_screen(panel.pixel_size(), &screen),
            Vec2::new(504.0, 252.0),
        );

        let odd = StarlingScreen::new([1601, 901], 4.0, [0.0, 0.0]);
        assert_vec2_close(odd.gui_size, Vec2::new(400.25, 225.25));
        let corner_gui = odd.uv_to_gui(Vec2::ONE);
        assert_vec2_close(corner_gui, Vec2::new(400.25, 225.25));
        assert_vec2_close(odd.gui_to_window(corner_gui), Vec2::new(1601.0, 901.0));
        assert_vec2_close(odd.gui_to_uv(corner_gui), Vec2::ONE);
    }

    #[test]
    fn uv_to_gui_subtracts_origin_and_is_coherent_with_gui_mapping() {
        let screen = StarlingScreen::new([800, 600], 2.0, [16.0, 8.0]);
        assert_vec2_close(screen.gui_size, Vec2::new(400.0, 300.0));

        for uv in [
            Vec2::new(0.0, 0.0),
            Vec2::new(0.25, 0.75),
            Vec2::new(0.5, 0.5),
            Vec2::new(1.0, 1.0),
        ] {
            let gui = screen.uv_to_gui(uv);
            assert_vec2_close(gui, uv * screen.gui_size - screen.origin);
            assert_vec2_close(screen.gui_to_uv(gui), uv);
            let window = screen.gui_to_window(gui);
            assert_vec2_close(window, uv * Vec2::new(800.0, 600.0));
        }
        assert_vec2_close(screen.uv_to_gui(Vec2::ZERO), Vec2::new(-16.0, -8.0));
        assert_vec2_close(screen.uv_to_gui(Vec2::ONE), Vec2::new(384.0, 292.0));

        let panel = UiPanel::world(1.6, 0.9, 1600, 900, Pose::IDENTITY).unwrap();
        for pixel in [
            Vec2::new(0.0, 0.0),
            Vec2::new(400.0, 225.0),
            Vec2::new(1600.0, 900.0),
        ] {
            let gui = panel.pixel_to_screen(pixel, &screen);
            assert_vec2_close(panel.screen_to_pixel(gui, &screen), pixel);
            let window = panel.pixel_to_window(pixel, &screen);
            assert_vec2_close(panel.window_to_pixel(window, &screen), pixel);
        }
    }

    #[test]
    fn starling_screen_sanitizes_invalid_sizes_scale_and_origin() {
        for screen in [
            StarlingScreen::new([0, 0], f32::NAN, [f32::NAN, f32::INFINITY]),
            StarlingScreen::new([1600, 900], 0.0, [f32::NEG_INFINITY, 3.0]),
            StarlingScreen::from_gui_size([0.0, -1.0], -2.0, [f32::NAN, 5.0]),
            StarlingScreen::from_gui_size(
                [f32::INFINITY, f32::NAN],
                f32::INFINITY,
                [1.0, f32::NAN],
            ),
        ] {
            assert!(screen.gui_size.x.is_finite() && screen.gui_size.x > 0.0);
            assert!(screen.gui_size.y.is_finite() && screen.gui_size.y > 0.0);
            assert!(screen.gui_scale.is_finite() && screen.gui_scale > 0.0);
            assert!(screen.origin.is_finite());
            assert!(screen.uv_to_gui(Vec2::new(0.5, 0.5)).is_finite());
            assert!(screen.gui_to_uv(Vec2::new(0.5, 0.5)).is_finite());
            assert!(screen.gui_to_window(Vec2::new(0.5, 0.5)).is_finite());
            assert!(screen.window_to_gui(Vec2::new(0.5, 0.5)).is_finite());
        }
    }

    #[test]
    fn ui_panel_serde_validates_state() {
        let panel = panel();
        let json = serde_json::to_string(&panel).unwrap();
        let decoded: UiPanel = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, panel);

        let base = serde_json::to_value(&panel).unwrap();
        let mut bad_values = Vec::new();
        for (field, value) in [
            ("width_m", serde_json::json!(0.0)),
            ("width_m", serde_json::json!(-1.0)),
            ("width_m", serde_json::from_str("1e39").unwrap()),
            ("height_m", serde_json::json!(0.0)),
            ("height_m", serde_json::from_str("1e39").unwrap()),
            ("pixel_width", serde_json::json!(0)),
            ("pixel_height", serde_json::json!(0)),
            (
                "pixel_height",
                serde_json::json!(MAX_QUAD_PIXEL_DIMENSION + 1),
            ),
        ] {
            let mut bad = base.clone();
            bad[field] = value;
            bad_values.push(bad);
        }
        let mut huge_orientation = base.clone();
        huge_orientation["space"]["World"]["orientation"] =
            serde_json::from_str("[1e39,0.0,0.0,1.0]").unwrap();
        bad_values.push(huge_orientation);
        let mut zero_orientation = base.clone();
        zero_orientation["space"]["World"]["orientation"] = serde_json::json!([0.0, 0.0, 0.0, 0.0]);
        bad_values.push(zero_orientation);

        for bad in bad_values {
            assert!(
                serde_json::from_value::<UiPanel>(bad.clone()).is_err(),
                "invalid UiPanel must be rejected: {bad}"
            );
        }
    }

    #[test]
    fn invalid_panel_dimensions_return_invalid_ray_instead_of_panicking() {
        let mut broken = panel();
        broken.width_m = f32::NAN;
        assert_eq!(
            broken.hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::NEG_Z,
                HitTestParams::default(),
            ),
            Err(PanelMiss::InvalidRay)
        );
        broken.width_m = -1.0;
        assert_eq!(
            broken.hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::NEG_Z,
                HitTestParams::default(),
            ),
            Err(PanelMiss::InvalidRay)
        );
        broken.width_m = 1.6;
        broken.height_m = 0.0;
        assert_eq!(
            broken.hit_test(
                Pose::IDENTITY,
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::NEG_Z,
                HitTestParams::default(),
            ),
            Err(PanelMiss::InvalidRay)
        );
    }

    #[test]
    fn invalid_panel_pose_returns_invalid_ray() {
        for pose in [
            Pose {
                position: Vec3::new(f32::NAN, 0.0, 0.0),
                orientation: Quat::IDENTITY,
            },
            Pose {
                position: Vec3::new(0.0, f32::INFINITY, 0.0),
                orientation: Quat::IDENTITY,
            },
            Pose {
                position: Vec3::ZERO,
                orientation: Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
            },
            Pose {
                position: Vec3::ZERO,
                orientation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            },
            Pose {
                position: Vec3::ZERO,
                orientation: Quat::from_xyzw(1.0e30, 0.0, 0.0, 1.0),
            },
        ] {
            let mut panel = panel();
            panel.set_world_pose(pose);
            assert_eq!(
                panel.hit_test(
                    Pose::IDENTITY,
                    Vec3::new(0.0, 0.0, 2.0),
                    Vec3::NEG_Z,
                    HitTestParams::default(),
                ),
                Err(PanelMiss::InvalidRay),
                "invalid panel pose must not sanitize as identity: {pose:?}"
            );
            assert_eq!(
                panel.hit_test_at(
                    pose,
                    Vec3::new(0.0, 0.0, 2.0),
                    Vec3::NEG_Z,
                    HitTestParams::default(),
                ),
                Err(PanelMiss::InvalidRay)
            );
        }
    }

    #[test]
    fn constructor_validates_sizes() {
        assert!(matches!(
            UiPanel::world(1.0, 1.0, 0, 10, Pose::IDENTITY),
            Err(PanelError::ZeroPixels { .. })
        ));
        assert!(matches!(
            UiPanel::world(1.0, 1.0, MAX_QUAD_PIXEL_DIMENSION + 1, 10, Pose::IDENTITY),
            Err(PanelError::PixelsTooLarge { .. })
        ));
        assert!(matches!(
            UiPanel::world(0.0, 1.0, 10, 10, Pose::IDENTITY),
            Err(PanelError::InvalidSizeM { .. })
        ));
        assert!(matches!(
            UiPanel::world(f32::NAN, 1.0, 10, 10, Pose::IDENTITY),
            Err(PanelError::InvalidSizeM { .. })
        ));
        assert!(UiPanel::head_locked(1.0, 1.0, 10, 10, Pose::IDENTITY).is_ok());
    }

    #[test]
    fn pose_round_trips_openxr_quat_pos() {
        let pose = Pose::from_xr_quat_pos([0.0, 0.0, 0.0, 1.0], [1.0, 2.0, 3.0]);
        let (orientation, position) = pose.to_xr_quat_pos();
        assert_eq!(orientation, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(position, [1.0, 2.0, 3.0]);
        assert_eq!(pose.inverse().compose(pose).position.length(), 0.0);
    }
}
