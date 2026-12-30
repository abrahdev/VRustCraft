//! VR camera rig and per-eye Starling views.
//!
//! # Conventions
//!
//! * OpenXR stage space is right-handed, `+Y` up, `-Z` forward, in metres.
//! * Minecraft/Starling world space is right-handed with one block per metre; game yaw is
//!   `0` looking along `+Z` and increases turning right (toward `-X`).
//! * The rig places the stage in the world with a persistent f64 anchor:
//!   `world_from_stage = T(effective_origin) * R_y(PI - rig_yaw) * S(world_scale)`.
//!   [`VrRig::world_from_stage`] returns that f64 [`StageTransform`], used for positions,
//!   directions and orientations ([`VrRig::world_position`], [`VrRig::world_direction`],
//!   [`VrRig::world_pose`], [`VrRig::eye_view`]). `world_scale` is clamped to `0.1..=20`
//!   (default `1.0`); it scales stage positions/displacements into world blocks but not
//!   directions or rotations, so stereo eye separation also scales with the world.
//! * `translation` is the persistent world position of the raw stage origin in f64; it is
//!   **not** rewritten to `frame.camera` every frame. `origin_offset` is an optional
//!   stage-space calibration offset (`ComfortConfig::origin_offset`: recenter X/Z, eye-height
//!   or seated offset) folded into the effective transform origin. `seated` suppresses
//!   roomscale player movement while keeping 6DoF head/eye poses.
//! * Starling draws camera-relative geometry: `Frame::camera` is the world point geometry
//!   offsets are measured from, so a `View::view` maps `world - camera` into eye space:
//!   `view = inverse(world_from_eye) * translate(camera_world)`. `camera_world` remains the
//!   origin of the geometry Starling built for that frame; never substitute the HMD position
//!   for it. [`VrRig::eye_view`] receives `frame.camera` and each eye's exact pose.
//! * Starling's camera pitch is positive looking **down**; [`horizon_xr::math::look_yaw_pitch`]
//!   returns pitch positive looking **up**, so the game pitch is its negation.
//!
//! # Persistent roomscale and runtime call sequence
//!
//! `place_head_at`/`anchor_*` are explicit resets (boot/loading, recenter/Reset Origin,
//! teleport). They compute the persistent origin once and reset the roomscale baseline. Do
//! **not** call them on every frame: doing so would pin the HMD to `frame.camera` and cancel
//! roomscale, crouching and leaning.
//!
//! 1. At startup/boot or an explicit recenter/teleport, call
//!    [`VrRig::place_head_at`] (or [`VrRig::anchor_head_to_camera`]) once with the tracked head
//!    pose and the game camera/world anchor. Configure [`VrRig::set_world_scale`],
//!    [`VrRig::set_world_rotation_degrees`], [`VrRig::set_origin_offset`] and
//!    [`VrRig::set_seated`] from settings.
//! 2. Each focused XR frame, combine both eye poses with [`head_pose_from_eye_poses`] (mean
//!    position, slerped orientation) and call [`VrRig::update_head`] (or
//!    [`VrRig::update_head_from_eyes`]). Call [`VrRig::apply_input_if`] (or `apply_input`)
//!    only when turning is allowed (not while menus own input).
//! 3. For physical movement, call [`VrRig::update_roomscale`] with the same head pose. It
//!    returns the world-space displacement (already rotated/scaled) since the previous call
//!    (zero in seated mode) without touching the stage origin or `frame.camera`. Apply that
//!    delta (or the collider-accepted part) to the player/body; [`VrRig::roomscale_offset`]
//!    gives the calibrated head offset from the stage origin (crouch/lean/height). Keep the
//!    pose updated with `update_head`, and use [`VrRig::move_origin`] when game locomotion or
//!    a teleport moves the player's world anchor by a known delta (or re-anchor explicitly).
//! 4. Drive `Game` yaw/pitch with [`VrRig::starling_yaw_degrees`] and
//!    [`VrRig::starling_pitch_degrees`]. Draw each eye through [`Renderer::render_eye_to_view`]
//!    (`rgba`/view from [`VrRig::eye_view`]) passing each eye's exact `stage_from_eye` pose and
//!    the unchanged `frame.camera` returned by Starling's `Frame`.
//! 5. Audio, head aim and headset-relative UI read the merged head pose from
//!    [`VrRig::head_world_position`], [`VrRig::head_world_orientation`] or
//!    [`VrRig::head_forward`]; controller aim/audio/positions use
//!    [`VrRig::world_position`], [`VrRig::world_direction`] and [`VrRig::world_pose`].
//!
//! The view/projection pair is built here from `horizon_xr::math` (`asymmetric_projection`
//! and the equivalent eye-inverse view) with the same matrices `horizon-xr-gpu`'s
//! `starling_eye_matrices` wraps and `Renderer::render_eye_to_view` expects. The pure camera
//! module stays available on the host without the OpenXR/wgpu bridge; only the Android
//! runtime links `horizon-xr-gpu`.

use glam::{DMat4, DQuat, DVec3, Mat4, Quat, Vec3};
use horizon_xr::input::{VrInputFrame, raw_look_axes, snap_requested};
use horizon_xr::math::{
    Fov, Pose, StageWorld, asymmetric_projection, eye_view, look_yaw_pitch, smooth_turn,
};
use horizon_xr::{SnapTurnState, VrConfig};

/// Supported inclusive range for [`VrRig::world_scale`], in world blocks per stage metre.
pub const WORLD_SCALE_MIN: f64 = 0.1;
/// Upper inclusive bound for [`VrRig::world_scale`].
pub const WORLD_SCALE_MAX: f64 = 20.0;
/// Default [`VrRig::world_scale`].
pub const WORLD_SCALE_DEFAULT: f64 = 1.0;

const TAU_F32: f32 = std::f32::consts::TAU;
const PI_F64: f64 = std::f64::consts::PI;

/// Starling-compatible view and projection matrices for one OpenXR eye:
/// `eye_from_stage = inverse(stage_from_eye)` and the asymmetric reversed-Z projection.
pub fn starling_eye_matrices(pose: Pose, fov: Fov, near: f32, far: f32) -> (Mat4, Mat4) {
    (eye_view(pose), asymmetric_projection(fov, near, far))
}

/// F64 stage-to-world transform: `T(origin) * R_y(PI - rig_yaw) * S(scale)`.
///
/// Positions are `origin + rotation * (stage_position * scale)`; directions are only rotated
/// (never translated or scaled); displacements/offsets are rotated and scaled. `origin` is the
/// effective origin including any calibration `origin_offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageTransform {
    /// World position of the stage origin (`DVec3`, f64 for large worlds).
    pub origin: DVec3,
    /// Rotation from stage axes to world axes (`R_y(PI - rig_yaw)`).
    pub rotation: DQuat,
    /// Stage metres to world blocks (`0.1..=20`).
    pub scale: f64,
}

impl StageTransform {
    fn safe_scale(self) -> f64 {
        sanitize_world_scale(self.scale)
    }

    fn safe_rotation(self) -> DQuat {
        if self.rotation.is_finite() && self.rotation.length_squared() > 1e-12 {
            let normalized = self.rotation.normalize();
            if normalized.is_finite() {
                normalized
            } else {
                DQuat::IDENTITY
            }
        } else {
            DQuat::IDENTITY
        }
    }

    /// The affine f64 matrix `T(origin) * R_y(yaw) * S(scale)`.
    pub fn matrix(self) -> DMat4 {
        DMat4::from_translation(if self.origin.is_finite() {
            self.origin
        } else {
            DVec3::ZERO
        }) * DMat4::from_quat(self.safe_rotation())
            * DMat4::from_scale(DVec3::splat(self.safe_scale()))
    }

    /// Transform a stage position into world space in f64.
    pub fn point(self, stage_point: impl Into<DVec3>) -> DVec3 {
        let origin = if self.origin.is_finite() {
            self.origin
        } else {
            DVec3::ZERO
        };
        origin + self.safe_rotation() * (stage_point.into() * self.safe_scale())
    }

    /// Transform a world position back into raw stage space in f64.
    pub fn inverse_point(self, world_point: impl Into<DVec3>) -> DVec3 {
        self.safe_rotation().conjugate() * (world_point.into() - self.point(DVec3::ZERO))
            / self.safe_scale()
    }

    /// Rotate a stage direction into world space (no translation, no scale).
    pub fn direction(self, stage_direction: impl Into<DVec3>) -> DVec3 {
        self.safe_rotation() * stage_direction.into()
    }

    /// Rotate a world direction back into stage space (no translation, no scale).
    pub fn inverse_direction(self, world_direction: impl Into<DVec3>) -> DVec3 {
        self.safe_rotation().conjugate() * world_direction.into()
    }

    /// Transform a stage displacement/offset into world space (rotated and scaled).
    pub fn displacement(self, stage_delta: impl Into<DVec3>) -> DVec3 {
        self.safe_rotation() * (stage_delta.into() * self.safe_scale())
    }

    /// Transform a world displacement back into stage-space metres.
    pub fn inverse_displacement(self, world_delta: impl Into<DVec3>) -> DVec3 {
        self.safe_rotation().conjugate() * world_delta.into() / self.safe_scale()
    }

    /// Rotate a stage orientation into world space.
    pub fn orientation(self, stage_orientation: Quat) -> DQuat {
        (self.safe_rotation() * sanitize_quat(stage_orientation).as_dquat()).normalize()
    }

    /// Map a stage pose (`stage_from_object`) to its world pose `world_from_object`.
    ///
    /// Use [`Self::point`] / [`Self::orientation`] directly when f64 positions beyond the
    /// f32 [`Pose`] range are needed.
    pub fn pose(self, stage_pose: Pose) -> Pose {
        let stage = Pose::new(stage_pose.position, stage_pose.orientation);
        let position = self.point(stage.position.as_dvec3());
        let orientation = self.orientation(stage.orientation).as_quat();
        Pose::new(position.as_vec3(), orientation)
    }
}

/// Vertical FOV degrees whose symmetric screen frustum covers the asymmetric eye extents
/// (half tangents of the horizontal and vertical FOV) and the eye image's aspect ratio, with a
/// safety margin so conservative culling never clips what either eye can see.
pub fn conservative_fov_degrees(half_tangent_h: f32, half_tangent_v: f32, aspect: f32) -> f32 {
    if !half_tangent_h.is_finite() || !half_tangent_v.is_finite() {
        return 90.0;
    }
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    let horizontal_as_vertical = half_tangent_h.max(0.0) / aspect;
    let tan_half_v = half_tangent_v.max(horizontal_as_vertical).max(0.01) * 1.10;
    (2.0 * tan_half_v.atan()).to_degrees().clamp(1.0, 179.0)
}

/// The FOV degrees used for culling and particles on this frame: the conservative VR culling
/// FOV when a VR frame is active (and not a title frame), else the real camera FOV. Kept apart
/// from the real `Frame::fov_degrees` so native camera/mod/Polytone projections keep the real
/// value.
pub fn effective_culling_fov_degrees(
    fov_degrees: f32,
    title: bool,
    vr_culling_fov: Option<f32>,
) -> f32 {
    if title {
        fov_degrees
    } else {
        vr_culling_fov.unwrap_or(fov_degrees)
    }
}

/// Near plane used for the VR eye views, in metres (Starling's `NEAR_PLANE`).
pub const NEAR_PLANE: f32 = 0.05;

/// One eye's Starling view matrices plus the fields of `gfx::View`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeView {
    /// Camera-relative world to eye.
    pub view: Mat4,
    /// Reversed-Z asymmetric perspective (near at depth 1, far at 0).
    pub projection: Mat4,
    /// Width over height of this eye's image (from the OpenXR FOV tangents).
    pub aspect: f32,
    /// Vertical tangent half-scale (`(tan(up) - tan(down)) / 2`) for shaders.
    pub tan_half_fov: f32,
}

/// Combine tracked eye/HMD poses into one head pose for yaw/pitch, audio and aiming.
///
/// Positions are averaged in f64; orientations are combined by incremental shortest-arc slerp
/// (exactly the midpoint slerp for two eyes), so the merged orientation does not depend on
/// picking eye 0. An empty iterator yields [`Pose::IDENTITY`]; a single pose yields that
/// sanitized pose. Per-eye rendering must still use each eye's exact pose in
/// [`VrRig::eye_view`].
pub fn merged_head_pose(poses: impl IntoIterator<Item = Pose>) -> Pose {
    let mut count = 0usize;
    let mut position_sum = DVec3::ZERO;
    let mut orientation: Option<Quat> = None;
    for pose in poses {
        let pose = Pose::new(pose.position, pose.orientation);
        position_sum += pose.position.as_dvec3();
        count += 1;
        orientation = Some(match orientation {
            None => pose.orientation,
            Some(current) => {
                let mut q = pose.orientation;
                if current.dot(q) < 0.0 {
                    q = -q;
                }
                current.slerp(q, 1.0 / count as f32)
            }
        });
    }
    if count == 0 {
        return Pose::IDENTITY;
    }
    let position = (position_sum / count as f64).as_vec3();
    Pose::new(position, orientation.unwrap_or(Quat::IDENTITY))
}

/// Slice convenience wrapper around [`merged_head_pose`] for the stereo eye poses.
pub fn head_pose_from_eye_poses(eye_poses: &[Pose]) -> Pose {
    merged_head_pose(eye_poses.iter().copied())
}

fn sanitize_quat(orientation: Quat) -> Quat {
    let length_squared = orientation.length_squared();
    if orientation.is_finite() && length_squared.is_finite() && length_squared > 1e-12 {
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

fn sanitize_world_scale(scale: f64) -> f64 {
    if scale.is_finite() {
        scale.clamp(WORLD_SCALE_MIN, WORLD_SCALE_MAX)
    } else {
        WORLD_SCALE_DEFAULT
    }
}

fn sanitize_origin_offset(offset: DVec3) -> DVec3 {
    if offset.is_finite() {
        offset
    } else {
        DVec3::ZERO
    }
}

fn sanitize_translation(translation: DVec3) -> DVec3 {
    if translation.is_finite() {
        translation
    } else {
        DVec3::ZERO
    }
}

fn normalize_yaw(yaw: f32) -> f32 {
    if !yaw.is_finite() {
        return 0.0;
    }
    let wrapped = yaw.rem_euclid(TAU_F32);
    // Treat values within a hair of a full turn as 0 so 315 deg + 45 deg does not
    // report 359.99997 deg due to f32 rounding.
    if wrapped >= TAU_F32 || TAU_F32 - wrapped < 1e-5 || wrapped == 0.0 {
        0.0
    } else {
        wrapped
    }
}

/// The VR stage placement, persistent roomscale anchor and the last tracked head pose.
#[derive(Clone, Copy, Debug)]
pub struct VrRig {
    /// Game yaw of the rig/stage in radians (turns with the right stick).
    pub rig_yaw: f32,
    /// Persistent world position of the raw stage origin in f64 blocks/metres. This is the
    /// persistent anchor; it is only changed by explicit origin/reset/locomotion methods, not
    /// overwritten with `frame.camera` every frame.
    pub translation: DVec3,
    /// Stage-space calibration offset (`ComfortConfig::origin_offset`: recenter X/Z, eye
    /// height or seated offset), added before rotation and world scaling.
    pub origin_offset: DVec3,
    /// Stage metres to world blocks, clamped to `0.1..=20` by [`Self::set_world_scale`]
    /// (default `1.0`).
    pub world_scale: f64,
    /// Seated mode disables roomscale player translation returned by
    /// [`Self::update_roomscale`] (view/head tracking still works).
    pub seated: bool,
    /// Snap-turn step in degrees (`VrConfig::comfort.snap_turn_degrees`).
    pub snap_yaw_degrees: f32,
    /// Right-stick snap-turn hysteresis.
    snap: SnapTurnState,
    /// Head (`stage_from_head`) pose in world space, from [`Self::update_head`]. The
    /// orientation is exact; use [`Self::head_world_position`] for f64 positions.
    pub head_world: Pose,
    /// Game yaw extracted from the merged head orientation, radians (positive right).
    pub game_yaw: f32,
    /// Game pitch extracted from the merged head orientation, radians (positive up).
    pub game_pitch: f32,
    /// Last tracked head pose in stage space.
    head_stage: Pose,
    /// Stage-space head height recorded by the last explicit anchor/recenter (or by the first
    /// tracked frame). Free-Y tracking keeps the physical vertical displacement relative to
    /// this baseline; `None` before the first anchor means no vertical offset yet.
    head_height_base: Option<f32>,
    /// Stage-space head position at the previous roomscale sample.
    roomscale_last_stage: Vec3,
    /// Vertical offset (world blocks) between the game's eye camera and the rendered eye in
    /// standing/seated calibration. Zero means the tracked head maps exactly to the camera;
    /// a taller or shorter Player Height shifts the view relative to the character.
    eye_height_offset: f64,
}

impl VrRig {
    pub fn from_config(config: &VrConfig) -> Self {
        Self {
            rig_yaw: 0.0,
            translation: DVec3::ZERO,
            origin_offset: DVec3::ZERO,
            world_scale: WORLD_SCALE_DEFAULT,
            seated: false,
            snap_yaw_degrees: config.comfort.snap_turn_degrees,
            snap: SnapTurnState::new(),
            head_world: Pose::IDENTITY,
            game_yaw: 0.0,
            game_pitch: 0.0,
            head_stage: Pose::IDENTITY,
            head_height_base: None,
            roomscale_last_stage: Vec3::ZERO,
            eye_height_offset: 0.0,
        }
    }

    /// Set the standing/seated eye-height calibration offset (world blocks), clamped to a
    /// finite `-1..=1` range. Apply it before anchoring/recentering the head.
    pub fn set_eye_height_offset(&mut self, offset: f64) {
        self.eye_height_offset = if offset.is_finite() {
            offset.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }

    /// Current vertical eye-height calibration offset in world blocks.
    pub fn eye_height_offset(&self) -> f64 {
        self.eye_height_offset
    }

    fn sanitized_yaw(&self) -> f32 {
        normalize_yaw(self.rig_yaw)
    }

    fn sanitized_scale(&self) -> f64 {
        sanitize_world_scale(self.world_scale)
    }

    fn sanitized_origin_offset(&self) -> DVec3 {
        sanitize_origin_offset(self.origin_offset)
    }

    fn sanitized_translation(&self) -> DVec3 {
        sanitize_translation(self.translation)
    }

    fn rotation_f64(&self) -> DQuat {
        DQuat::from_rotation_y(PI_F64 - f64::from(self.sanitized_yaw()))
    }

    /// The current f64 stage-to-world transform `T(effective_origin) * Ry(PI - yaw) * S(scale)`.
    ///
    /// The effective origin includes `origin_offset`; with the default zero offset it equals
    /// [`Self::translation`]. Use this (or [`Self::world_position`]/[`Self::world_direction`])
    /// for controllers, hands, aim rays, audio and rendering transforms instead of the legacy
    /// unscaled f32 [`Self::stage_world`].
    pub fn world_from_stage(&self) -> StageTransform {
        let rotation = self.rotation_f64();
        let scale = self.sanitized_scale();
        let origin =
            self.sanitized_translation() + rotation * (self.sanitized_origin_offset() * scale);
        StageTransform {
            origin,
            rotation,
            scale,
        }
    }

    /// Effective world origin used as the translation of [`Self::world_from_stage`]
    /// (includes `origin_offset`).
    pub fn origin(&self) -> DVec3 {
        self.world_from_stage().origin
    }

    /// Alias for [`Self::origin`].
    pub fn effective_origin(&self) -> DVec3 {
        self.origin()
    }

    /// Raw persistent stage origin world position (`translation`, before `origin_offset`).
    pub fn stage_origin(&self) -> DVec3 {
        self.sanitized_translation()
    }

    /// Legacy f32 stage placement for the pure `horizon_xr::math` helpers.
    ///
    /// This uses `rig_yaw`/`translation` without `world_scale` or `origin_offset`; scaled
    /// placements must use [`Self::world_from_stage`].
    pub fn stage_world(&self) -> StageWorld {
        StageWorld::from_yaw_translation(
            self.sanitized_yaw(),
            self.sanitized_translation().as_vec3(),
            self.snap_yaw_degrees,
        )
    }

    /// Set the effective persistent stage origin (f64), folding out `origin_offset`.
    ///
    /// This is an explicit placement change (boot/teleport/vehicle), not a per-frame anchor.
    pub fn set_origin(&mut self, origin: DVec3) {
        if !origin.is_finite() {
            return;
        }
        let rotation = self.rotation_f64();
        let offset = rotation * (self.sanitized_origin_offset() * self.sanitized_scale());
        self.translation = origin - offset;
        self.refresh_head_world();
    }

    /// Translate the persistent origin by `delta` world blocks (game locomotion, teleport or
    /// collision correction). The HMD offset inside the room stays intact.
    pub fn move_origin(&mut self, delta: DVec3) {
        if !delta.is_finite() {
            return;
        }
        self.translation = self.sanitized_translation() + delta;
        self.refresh_head_world();
    }

    /// Set the world scale in world blocks per stage metre, clamped to `0.1..=20`.
    ///
    /// Non-finite values sanitize to the default `1.0`.
    pub fn set_world_scale(&mut self, scale: impl Into<f64>) {
        self.world_scale = sanitize_world_scale(scale.into());
        self.refresh_head_world();
    }

    /// Change the world scale while keeping the current head world position fixed, so a live
    /// World Scale change re-anchors around the player instead of shifting the whole view.
    pub fn set_world_scale_preserving_head(&mut self, scale: impl Into<f64>) {
        let new_scale = sanitize_world_scale(scale.into());
        if (new_scale - self.sanitized_scale()).abs() <= f64::EPSILON {
            return;
        }
        let head_world = self.head_world_position();
        let stage_head = DVec3::from(self.head_stage.position);
        self.world_scale = new_scale;
        let new_origin = head_world - self.rotation_f64() * (stage_head * new_scale);
        if new_origin.is_finite() {
            self.set_effective_origin_unchecked(new_origin);
        } else {
            self.refresh_head_world();
        }
    }

    /// Set the stage-space calibration offset (recenter/height/seated). It shifts the effective
    /// origin by `R * (world_scale * offset)` without changing the raw `translation` anchor.
    pub fn set_origin_offset(&mut self, offset: impl Into<DVec3>) {
        let offset: DVec3 = offset.into();
        self.origin_offset = sanitize_origin_offset(offset);
        self.refresh_head_world();
    }

    /// Enable/disable seated mode. Seated mode only changes the camera/eye height
    /// calibration; physical head tracking and roomscale movement stay active, and the UI
    /// keeps the player's chosen placement mode.
    pub fn set_seated(&mut self, seated: bool) {
        self.seated = seated;
    }

    /// World blocks per stage metre currently used for rendering.
    pub fn effective_world_scale(&self) -> f64 {
        self.sanitized_scale()
    }

    /// Set the rig/world rotation in radians (normalized to `[0, 2*pi)`), pivoting around the
    /// current head so the head's world position does not change.
    pub fn set_rig_yaw(&mut self, yaw_radians: f32) {
        if !yaw_radians.is_finite() {
            return;
        }
        self.rotate_rig_to(normalize_yaw(yaw_radians));
    }

    /// Set the rig/world rotation in degrees (`vr.json`/Vivecraft `worldRotation`),
    /// normalized via `rem_euclid(360)` into `[0, 360)` and pivoting around the current head
    /// (for example `-45` becomes `315`). Non-finite values normalize to `0`.
    pub fn set_world_rotation_degrees(&mut self, degrees: f32) {
        let normalized = if degrees.is_finite() {
            let wrapped = degrees.rem_euclid(360.0);
            if wrapped >= 360.0 { 0.0 } else { wrapped }
        } else {
            0.0
        };
        self.rotate_rig_to(normalize_yaw(normalized.to_radians()));
    }

    /// Current rig/world rotation in degrees in `[0, 360)`.
    pub fn world_rotation_degrees(&self) -> f32 {
        let degrees = self.sanitized_yaw().to_degrees().rem_euclid(360.0);
        if degrees >= 360.0 || 360.0 - degrees < 1e-4 {
            0.0
        } else {
            degrees
        }
    }

    /// The rig's stage-to-world rotation as an f32 quaternion (`R_y(PI - rig_yaw)`),
    /// suitable for `vr::aim` or f32 pose composition.
    pub fn world_from_stage_rotation(&self) -> Quat {
        self.rotation_f64().as_quat()
    }

    fn set_effective_origin_unchecked(&mut self, origin: DVec3) {
        let rotation = self.rotation_f64();
        let offset = rotation * (self.sanitized_origin_offset() * self.sanitized_scale());
        self.translation = origin - offset;
        self.refresh_head_world();
    }

    fn rotate_rig_to(&mut self, new_yaw: f32) {
        let pivot = self.head_world_position();
        self.rotate_rig_about(new_yaw, pivot);
    }

    /// Rotate the rig to `new_yaw` about a world-space pivot. The head and the whole
    /// physical room offset rotate around `pivot`, so snapping/smooth-turning about the
    /// player's body keeps camera, body and tracked head aligned and never accumulates drift.
    fn rotate_rig_about(&mut self, new_yaw: f32, pivot_world: DVec3) {
        let new_yaw = normalize_yaw(new_yaw);
        let old_yaw = self.sanitized_yaw();
        if new_yaw == old_yaw {
            self.rig_yaw = new_yaw;
            return;
        }
        let pivot = if pivot_world.is_finite() {
            pivot_world
        } else {
            self.head_world_position()
        };
        let old_rotation = self.rotation_f64();
        let old_origin = self.origin();
        self.rig_yaw = new_yaw;
        let new_rotation = self.rotation_f64();
        let delta = new_rotation * old_rotation.conjugate();
        let new_origin = pivot + delta * (old_origin - pivot);
        if new_origin.is_finite() {
            self.set_effective_origin_unchecked(new_origin);
        } else {
            self.refresh_head_world();
        }
    }

    fn sanitized_base_height(&self) -> Option<f32> {
        self.head_height_base.filter(|height| height.is_finite())
    }

    /// Explicitly anchor the persistent origin so `stage_from_head` maps to `camera_world`.
    ///
    /// Used for boot/loading, Reset Origin, recenter or an explicit teleport; it resets the
    /// roomscale baseline and the free-Y height baseline. Do not call it every frame (it
    /// pins the HMD to the camera and cancels roomscale/crouch/lean).
    pub fn anchor_head_to_camera(&mut self, stage_from_head: Pose, camera_world: DVec3) {
        if !camera_world.is_finite() {
            return;
        }
        let head = Pose::new(stage_from_head.position, stage_from_head.orientation);
        self.head_stage = head;
        self.head_height_base = Some(if head.position.y.is_finite() {
            head.position.y
        } else {
            0.0
        });
        let head_target = camera_world + DVec3::Y * self.eye_height_offset;
        let origin = head_target
            - self.rotation_f64() * (DVec3::from(head.position) * self.sanitized_scale());
        self.set_effective_origin_unchecked(origin);
        self.roomscale_last_stage = head.position;
    }

    /// Per-frame tracking with a free vertical axis. Kept for compatibility and tests; the
    /// VR runtime no longer calls this every frame (the persistent origin follows camera
    /// locomotion by deltas instead).
    ///
    /// Horizontally (X/Z) the tracked head maps to `camera_world` (the game camera / the
    /// character's eyes), keeping the body, view, aim and XZ roomscale aligned. Vertically
    /// only the game camera's own motion (jump/fall/controller sneak) moves the baseline,
    /// while the head keeps its physical displacement from the height captured by the last
    /// explicit anchor/recenter (`head_height_base`). Physically lowering the headset
    /// therefore lowers the view naturally instead of making the world rise, and recentering
    /// resets the baseline.
    pub fn follow_camera_free_y(&mut self, stage_from_head: Pose, camera_world: DVec3) {
        if !stage_from_head.position.is_finite()
            || !stage_from_head.orientation.is_finite()
            || !camera_world.is_finite()
        {
            return;
        }
        let head = Pose::new(stage_from_head.position, stage_from_head.orientation);
        self.head_stage = head;
        let scale = self.sanitized_scale();
        let base = match self.sanitized_base_height() {
            Some(base) => base,
            None => {
                // First tracked frame before any anchor (title screen/start): take this
                // height as the baseline so there is no stale offset from stage zero.
                let base = if head.position.y.is_finite() {
                    head.position.y
                } else {
                    0.0
                };
                self.head_height_base = Some(base);
                base
            }
        };
        let physical_y = (f64::from(head.position.y) - f64::from(base)) * scale;
        let desired_head_world =
            DVec3::new(camera_world.x, camera_world.y + physical_y, camera_world.z);
        let stage_head = DVec3::from(head.position);
        let origin = desired_head_world - self.rotation_f64() * (stage_head * scale);
        self.set_effective_origin_unchecked(origin);
    }

    /// Vertical `H - C` offset of a tracked head above the game camera under free-Y
    /// tracking, in camera-relative world axes (`X/Z` zero, `Y` physical head displacement
    /// scaled by `world_scale`). Hands, items, shoulders and the controller aim origin use
    /// it so they stay attached to the tracked head while the body/camera stays on the
    /// game eye height.
    pub fn head_camera_offset_for(&self, stage_from_head: Pose) -> Vec3 {
        let Some(base) = self.sanitized_base_height() else {
            return Vec3::new(0.0, self.eye_height_offset as f32, 0.0);
        };
        let head_y = if stage_from_head.position.y.is_finite() {
            f64::from(stage_from_head.position.y)
        } else {
            return Vec3::ZERO;
        };
        let dy = (head_y - f64::from(base)) * self.sanitized_scale();
        let offset = self.eye_height_offset + dy;
        if offset.is_finite() {
            Vec3::new(0.0, offset as f32, 0.0)
        } else {
            Vec3::new(0.0, self.eye_height_offset as f32, 0.0)
        }
    }

    /// [`Self::head_camera_offset_for`] for the last tracked head pose.
    pub fn head_camera_offset(&self) -> Vec3 {
        self.head_camera_offset_for(self.head_stage)
    }

    /// Recenter the view on the character: rotate the rig so the tracked head's world yaw
    /// equals `keep_yaw` (the game/player yaw), then anchor the head to `camera_world` (the
    /// player's eye position), dropping any roomscale offset carried from before (Quest
    /// recenter, resume, reference-space snaps). Explicit call only.
    pub fn recenter_to_camera(
        &mut self,
        stage_from_head: Pose,
        camera_world: DVec3,
        keep_yaw: f32,
    ) {
        if !stage_from_head.position.is_finite()
            || !stage_from_head.orientation.is_finite()
            || !camera_world.is_finite()
            || !keep_yaw.is_finite()
        {
            return;
        }
        let head = Pose::new(stage_from_head.position, stage_from_head.orientation);
        let world_orientation = self.world_from_stage().orientation(head.orientation);
        let (head_yaw, _) = look_yaw_pitch(world_orientation.as_quat());
        if head_yaw.is_finite() {
            self.rig_yaw = normalize_yaw(self.rig_yaw + (keep_yaw - head_yaw));
        }
        self.anchor_head_to_camera(head, camera_world);
    }

    /// Anchor the persistent origin so the last tracked head pose maps to `camera_world`.
    ///
    /// Explicit recenter/reset using the pose last given to [`Self::update_head`]; resets the
    /// roomscale baseline. Not a per-frame operation.
    pub fn anchor_to_camera(&mut self, camera_world: DVec3) {
        if !camera_world.is_finite() {
            return;
        }
        let head = self.head_stage;
        self.head_height_base = Some(if head.position.y.is_finite() {
            head.position.y
        } else {
            0.0
        });
        let head_target = camera_world + DVec3::Y * self.eye_height_offset;
        let origin = head_target
            - self.rotation_f64() * (DVec3::from(head.position) * self.sanitized_scale());
        self.set_effective_origin_unchecked(origin);
        self.roomscale_last_stage = head.position;
    }

    /// Legacy explicit placement: place the stage so `stage_from_head` is at `camera_world`.
    ///
    /// Kept for boot/loading and explicit reset compatibility. It is equivalent to
    /// [`Self::anchor_head_to_camera`], resets the roomscale baseline and should not be called
    /// every frame by the roomscale runtime.
    pub fn place_head_at(&mut self, stage_from_head: Pose, camera_world: DVec3) {
        self.anchor_head_to_camera(stage_from_head, camera_world);
    }

    /// Combine both eye poses and anchor the head to `camera_world` (boot/reset helper).
    pub fn anchor_eyes_to_camera(&mut self, eye_poses: &[Pose], camera_world: DVec3) {
        let head = head_pose_from_eye_poses(eye_poses);
        self.anchor_head_to_camera(head, camera_world);
    }

    /// Last tracked head pose in stage space.
    pub fn head_stage(&self) -> Pose {
        self.head_stage
    }

    fn refresh_head_world(&mut self) {
        let transform = self.world_from_stage();
        let stage = Pose::new(self.head_stage.position, self.head_stage.orientation);
        let position = transform.point(stage.position.as_dvec3());
        let orientation = transform.orientation(stage.orientation).as_quat();
        let (yaw, pitch) = look_yaw_pitch(orientation);
        self.head_world = Pose::new(position.as_vec3(), orientation);
        self.game_yaw = yaw;
        self.game_pitch = pitch;
    }

    /// Record the tracked head (`stage_from_head`) pose and derive yaw/pitch/world pose.
    ///
    /// Keeps the persistent origin untouched, so HMD motion in stage space (roomscale,
    /// crouching, leaning) produces real world motion.
    pub fn update_head(&mut self, stage_from_head: Pose) {
        self.head_stage = Pose::new(stage_from_head.position, stage_from_head.orientation);
        self.refresh_head_world();
    }

    /// Combine the eye poses into the head pose and record it.
    ///
    /// Uses [`head_pose_from_eye_poses`] (average position, slerped orientation), not eye 0.
    pub fn update_head_from_eyes(&mut self, eye_poses: &[Pose]) -> Pose {
        let head = head_pose_from_eye_poses(eye_poses);
        self.update_head(head);
        head
    }

    /// Combine any iterator of tracked eye/HMD poses into the head pose and record it without
    /// allocating a temporary slice (for example `eyes.iter().map(|eye| eye.pose)`).
    pub fn update_head_from_poses(&mut self, poses: impl IntoIterator<Item = Pose>) -> Pose {
        let head = merged_head_pose(poses);
        self.update_head(head);
        head
    }

    /// Update the head from `stage_from_head` and return the world-space head displacement
    /// since the previous roomscale sample (world blocks, rotated by `rig_yaw` and scaled by
    /// `world_scale`).
    ///
    /// The stage origin and `frame.camera` are not modified: physical HMD movement stays a
    /// real offset relative to the persistent anchor. Returns zero in seated mode. Call
    /// [`Self::reset_roomscale`] or anchor explicitly after a recenter/tracking jump.
    pub fn update_roomscale(&mut self, stage_from_head: Pose) -> DVec3 {
        let stage = Pose::new(stage_from_head.position, stage_from_head.orientation);
        let previous = self.roomscale_last_stage;
        self.head_stage = stage;
        self.roomscale_last_stage = stage.position;
        self.refresh_head_world();
        // Seated mode no longer disables roomscale: leaning/reaching physically still moves
        // naturally; Seated only raises the camera view for comfortable play.
        let delta = DVec3::from(stage.position) - DVec3::from(previous);
        if !delta.is_finite() {
            return DVec3::ZERO;
        }
        self.world_from_stage().displacement(delta)
    }

    /// Rebase the roomscale baseline to the current tracked head (e.g. after focus gain or a
    /// recenter) without moving the origin.
    pub fn reset_roomscale(&mut self) {
        self.roomscale_last_stage = self.head_stage.position;
    }

    /// Update the tracked head and rebase the roomscale baseline to it (first sample).
    pub fn reset_roomscale_to(&mut self, stage_from_head: Pose) {
        self.update_head(stage_from_head);
        self.roomscale_last_stage = self.head_stage.position;
    }

    /// Calibrated physical head offset from the raw stage origin `translation`, in world
    /// blocks: `R * (world_scale * (head_stage + origin_offset))`.
    pub fn roomscale_offset(&self) -> DVec3 {
        let head = DVec3::from(self.head_stage.position) + self.sanitized_origin_offset();
        self.world_from_stage().displacement(head)
    }

    /// Physical head height above the stage floor (`roomscale_offset().y`), in world blocks.
    pub fn roomscale_head_height(&self) -> f64 {
        self.roomscale_offset().y
    }

    /// World position of a raw stage position (f64; applies translation, yaw and world scale).
    pub fn world_position(&self, stage_position: impl Into<DVec3>) -> DVec3 {
        self.world_from_stage().point(stage_position)
    }

    /// World direction of a stage direction (rotation only: no translation, no scale).
    pub fn world_direction(&self, stage_direction: Vec3) -> Vec3 {
        self.world_from_stage()
            .direction(stage_direction.as_dvec3())
            .as_vec3()
    }

    /// World direction (f64) of a stage direction (rotation only).
    pub fn world_direction_f64(&self, stage_direction: impl Into<DVec3>) -> DVec3 {
        self.world_from_stage().direction(stage_direction)
    }

    /// World orientation of a stage orientation.
    pub fn world_orientation(&self, stage_orientation: Quat) -> Quat {
        self.world_from_stage()
            .orientation(stage_orientation)
            .as_quat()
    }

    /// World pose of a stage pose (head, eye, controller aim or grip).
    pub fn world_pose(&self, stage_pose: Pose) -> Pose {
        self.world_from_stage().pose(stage_pose)
    }

    /// World pose of an OpenXR eye pose (alias of [`Self::world_pose`] for eyes).
    pub fn eye_world_pose(&self, stage_from_eye: Pose) -> Pose {
        self.world_pose(stage_from_eye)
    }

    /// Precise f64 world position of an OpenXR eye.
    pub fn eye_world_position(&self, stage_from_eye: Pose) -> DVec3 {
        let eye = Pose::new(stage_from_eye.position, stage_from_eye.orientation);
        self.world_position(eye.position.as_dvec3())
    }

    /// Precise f64 world position of the head from the last [`Self::update_head`].
    pub fn head_world_position(&self) -> DVec3 {
        self.world_from_stage()
            .point(self.head_stage.position.as_dvec3())
    }

    /// World orientation of the head from the last [`Self::update_head`] (merged eye
    /// orientation or HMD pose).
    pub fn head_world_orientation(&self) -> Quat {
        self.world_from_stage()
            .orientation(self.head_stage.orientation)
            .as_quat()
    }

    /// World-space forward direction of the head (merged eye orientation), for aiming/audio.
    pub fn head_forward(&self) -> Vec3 {
        self.head_world_orientation() * Vec3::NEG_Z
    }

    /// Apply the rig's turn input (the stick(s) bound to `Turn`, right stick by default) for
    /// one frame.
    ///
    /// The horizontal axis comes from [`horizon_xr::input::raw_look_axes`] so bindings on
    /// either or both sticks are honored and the deadzone rescale never shifts Vivecraft's
    /// strict `> threshold` snap test. Smooth turn passes the same raw axis with
    /// `config.input.deadzone` to [`horizon_xr::math::smooth_turn`] exactly once (no double
    /// deadzone). Snap turn keeps the configured release hysteresis and step; turning pivots
    /// around the current head so it does not translate the player.
    pub fn apply_input(&mut self, frame: &VrInputFrame, config: &VrConfig, dt: f32) {
        self.apply_input_if(frame, config, dt, true);
    }

    /// [`Self::apply_input`] gated by the runtime: when `enabled` is false this is a no-op
    /// (turning and the snap latch stay untouched), for menus/screens that own input.
    pub fn apply_input_if(
        &mut self,
        frame: &VrInputFrame,
        config: &VrConfig,
        dt: f32,
        enabled: bool,
    ) {
        self.apply_input_if_about(frame, config, dt, enabled, None);
    }

    /// Like [`Self::apply_input_if`], but turning pivots about `pivot_world` (the player
    /// body/camera position) when given, instead of about the tracked head.
    pub fn apply_input_if_about(
        &mut self,
        frame: &VrInputFrame,
        config: &VrConfig,
        dt: f32,
        enabled: bool,
        pivot_world: Option<DVec3>,
    ) {
        if !enabled {
            return;
        }
        let x = raw_look_axes(&config.input, frame)[0];
        if config.comfort.smooth_turn {
            let delta = smooth_turn(
                x,
                config.input.deadzone,
                config.comfort.smooth_turn_speed_deg_s.to_radians(),
                dt,
            );
            if delta != 0.0 {
                self.turn_about(
                    delta,
                    pivot_world.unwrap_or_else(|| self.head_world_position()),
                );
            }
        } else if let Some(direction) = snap_requested(
            &mut self.snap,
            x,
            config.comfort.snap_turn_threshold,
            config.comfort.snap_turn_release,
        ) {
            self.turn_about(
                direction * self.snap_yaw_degrees.to_radians(),
                pivot_world.unwrap_or_else(|| self.head_world_position()),
            );
        }
    }

    /// Rotate the rig by `delta_radians` around `pivot_world` (keeps the body fixed while
    /// the tracked head and its roomscale offset rotate with the world).
    pub fn turn_about(&mut self, delta_radians: f32, pivot_world: DVec3) {
        if !delta_radians.is_finite() {
            return;
        }
        let target = normalize_yaw(self.sanitized_yaw() + delta_radians);
        self.rotate_rig_about(target, pivot_world);
    }

    /// Rotate the rig by `delta_radians` of game yaw (positive = turn right), pivoting about
    /// the current head so its world position stays fixed and updating the persistent origin
    /// accordingly. Yaw is normalized to `[0, 2*pi)`.
    pub fn turn(&mut self, delta_radians: f32) {
        if !delta_radians.is_finite() {
            return;
        }
        let target = normalize_yaw(self.sanitized_yaw() + delta_radians);
        self.rotate_rig_to(target);
    }

    /// Re-arm the snap-turn hysteresis (focus loss / skipped frames).
    pub fn reset_turn_latch(&mut self) {
        self.snap = SnapTurnState::new();
    }

    /// Game camera yaw in degrees for `Frame::yaw`.
    pub fn starling_yaw_degrees(&self) -> f32 {
        self.game_yaw.to_degrees()
    }

    /// Game camera pitch in degrees for `Frame::pitch` (positive looking down, so the
    /// horizon pitch positive up is negated).
    pub fn starling_pitch_degrees(&self) -> f32 {
        -self.game_pitch.to_degrees()
    }

    /// Build one eye's Starling view.
    ///
    /// `stage_from_eye` is the OpenXR eye pose (`EyeFrame::pose`) and is used exactly for
    /// that eye; `camera_world` is `Frame::camera`, the world point the frame's geometry was
    /// built relative to. The view maps `world - camera_world` into eye space using the f64
    /// persistent stage transform (yaw, world scale, origin offset and current origin), so
    /// roomscale/crouch/lean stay physically accurate and large world coordinates keep their
    /// precision. World scale changes eye positions/displacements but not rotations, so the
    /// view linear part stays a pure rotation (a 1-block object keeps its size in eye space
    /// while the eye sits further from the floor).
    pub fn eye_view(
        &self,
        stage_from_eye: Pose,
        fov: Fov,
        near: f32,
        far: f32,
        camera_world: DVec3,
    ) -> EyeView {
        let stage = Pose::new(stage_from_eye.position, stage_from_eye.orientation);
        let transform = self.world_from_stage();
        let rotation_inverse = transform.rotation.conjugate();
        let scale = transform.safe_scale();
        // World scale is world blocks per stage metre, so geometry offsets in world blocks
        // become stage metres by dividing by `scale`: a larger scale makes the world look
        // smaller around the player (and a smaller scale makes it look bigger).
        // eye_space = q_e^-1 * ( R^-1 * (world - origin) / scale - p_eye ).
        // Compute the camera-origin term in f64 before casting to f32.
        let camera_offset = if camera_world.is_finite() {
            camera_world - transform.origin
        } else {
            DVec3::ZERO
        };
        let c_stage = rotation_inverse * camera_offset / scale - DVec3::from(stage.position);
        let c_stage = Vec3::new(c_stage.x as f32, c_stage.y as f32, c_stage.z as f32);
        let rotation_inverse_f32 = sanitize_quat(rotation_inverse.as_quat());
        let eye_inverse_f32 = sanitize_quat(stage.orientation.conjugate());
        let view = Mat4::from_quat(eye_inverse_f32)
            * Mat4::from_translation(c_stage)
            * Mat4::from_quat(rotation_inverse_f32)
            * Mat4::from_scale(Vec3::splat((1.0 / scale) as f32));
        let projection = asymmetric_projection(fov, near, far);
        let tan_left = fov.angle_left.tan();
        let tan_right = fov.angle_right.tan();
        let tan_up = fov.angle_up.tan();
        let tan_down = fov.angle_down.tan();
        let horizontal = tan_right - tan_left;
        let vertical = tan_up - tan_down;
        let (aspect, tan_half_fov) =
            if horizontal.is_finite() && vertical.is_finite() && horizontal > 0.0 && vertical > 0.0
            {
                (horizontal / vertical, vertical * 0.5)
            } else {
                (1.0, 1.0)
            };
        EyeView {
            view,
            projection,
            aspect,
            tan_half_fov,
        }
    }
}

/// World placement of a stage whose head pose is `stage_from_head`: the world position of the
/// head and its world orientation, used as `Frame::camera` and for camera yaw/pitch.
pub fn head_world(camera_world: Vec3, yaw_radians: f32) -> Pose {
    head_world_of(
        horizon_xr::math::world_from_stage(yaw_radians, camera_world),
        Pose::IDENTITY,
    )
}

fn head_world_of(stage: Pose, stage_from_head: Pose) -> Pose {
    stage * stage_from_head
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};
    use horizon_xr::GameAction;

    fn assert_vec_close(a: Vec3, b: Vec3, what: &str) {
        assert!((a - b).length() < 1e-4, "{what}: {a:?} != {b:?}");
    }

    fn assert_dvec_close(a: DVec3, b: DVec3, what: &str) {
        assert!((a - b).length() < 1e-6, "{what}: {a:?} != {b:?}");
    }

    fn assert_mat_close(a: Mat4, b: Mat4, what: &str) {
        for (index, (x, y)) in a
            .to_cols_array()
            .into_iter()
            .zip(b.to_cols_array())
            .enumerate()
        {
            assert!((x - y).abs() < 1e-4, "{what}[{index}]: {x} != {y}");
        }
    }

    fn assert_dmat_close(a: DMat4, b: DMat4, what: &str) {
        for (index, (x, y)) in a
            .to_cols_array()
            .into_iter()
            .zip(b.to_cols_array())
            .enumerate()
        {
            assert!((x - y).abs() < 1e-6, "{what}[{index}]: {x} != {y}");
        }
    }

    #[test]
    fn game_pitch_is_negated_for_starling() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        // Identity OpenXR head in a yaw-0 rig faces game +Z (game yaw 0, pitch 0).
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY));
        assert!(rig.game_yaw.abs() < 1e-5, "yaw {}", rig.game_yaw);
        assert!(rig.game_pitch.abs() < 1e-5, "pitch {}", rig.game_pitch);
        assert!(rig.starling_pitch_degrees().abs() < 1e-4);

        // A head looking 30 degrees up: horizon pitch positive up, Starling pitch negative.
        let stage_up = Quat::from_rotation_x(30f32.to_radians());
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), stage_up));
        assert!(
            (rig.game_pitch.to_degrees() - 30.0).abs() < 1e-3,
            "pitch {}",
            rig.game_pitch.to_degrees()
        );
        assert!(
            (rig.starling_pitch_degrees() + 30.0).abs() < 1e-3,
            "starling pitch {}",
            rig.starling_pitch_degrees()
        );

        // A head looking 20 degrees down is positive in Starling's convention.
        let stage_down = Quat::from_rotation_x(-20f32.to_radians());
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), stage_down));
        assert!(
            (rig.game_pitch.to_degrees() + 20.0).abs() < 1e-3,
            "pitch {}",
            rig.game_pitch.to_degrees()
        );
        assert!(
            (rig.starling_pitch_degrees() - 20.0).abs() < 1e-3,
            "starling pitch {}",
            rig.starling_pitch_degrees()
        );
    }

    #[test]
    fn stereo_views_map_camera_relative_world_points_per_eye() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 35f32.to_radians();
        rig.translation = DVec3::new(10.0, 64.0, -5.0);

        let left = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        let right = Pose::new(Vec3::new(0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        rig.update_head(left);
        let camera_world = rig.head_world_position();
        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let left_view = rig.eye_view(left, fov, 0.05, 512.0, camera_world);
        let right_view = rig.eye_view(right, fov, 0.05, 512.0, camera_world);

        // Both views share the projection but differ by the eye's IPD/pose offset.
        assert_eq!(left_view.projection, right_view.projection);
        assert_ne!(left_view.view, right_view.view);

        // For each eye, a camera-relative world point maps to the same eye-space point as
        // inverse(world_from_eye) applied to the world point, using each eye's exact pose.
        for (eye_pose, eye_view) in [(left, left_view), (right, right_view)] {
            let world_from_eye = rig.world_pose(eye_pose);
            let eye_from_world = horizon_xr::math::eye_view(world_from_eye);
            for relative in [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.25, -0.1, -2.0),
                Vec3::new(-1.0, 0.5, 4.0),
            ] {
                let world = DVec3::from(relative) + camera_world;
                let got = eye_view.view.transform_point3(relative);
                let expected = eye_from_world.transform_point3(world.as_vec3());
                assert_vec_close(got, expected, "eye-space point");
            }
        }
    }

    #[test]
    fn snap_and_smooth_turn_rotate_the_rig() {
        let mut config = VrConfig::default();
        let step = config.comfort.snap_turn_degrees;
        assert_eq!(step, 45.0, "horizon-xr default snap step");
        let mut rig = VrRig::from_config(&config);
        let push = VrInputFrame {
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        rig.apply_input(&push, &config, 1.0 / 72.0);
        assert!(
            (rig.rig_yaw.to_degrees() - step).abs() < 1e-3,
            "snap yaw {}",
            rig.rig_yaw.to_degrees()
        );
        // Holding the stick does not repeat the snap until it is released.
        rig.apply_input(&push, &config, 1.0 / 72.0);
        assert!((rig.rig_yaw.to_degrees() - step).abs() < 1e-3);

        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut smooth = VrRig::from_config(&config);
        smooth.apply_input(&push, &config, 0.5);
        assert!(
            (smooth.rig_yaw.to_degrees() - 45.0).abs() < 1e-2,
            "smooth yaw {}",
            smooth.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn turn_follows_the_bound_look_axes() {
        let mut config = VrConfig::default();
        let frame = VrInputFrame {
            left_stick: [1.0, 0.0],
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        // With Turn unbound, a deflected right stick does nothing.
        config.input.bindings.right_stick = None;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(&frame, &config, 1.0 / 72.0);
        assert_eq!(rig.rig_yaw, 0.0);

        // Rebinding Turn to the left stick (and Move to the right) turns from the left x axis.
        config.input.bindings.left_stick = Some(GameAction::Turn);
        config.input.bindings.right_stick = Some(GameAction::Move);
        let step = config.comfort.snap_turn_degrees;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                right_stick: [0.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!(
            (rig.rig_yaw.to_degrees() - step).abs() < 1e-3,
            "rebound snap yaw {}",
            rig.rig_yaw.to_degrees()
        );
        // Snap hysteresis still needs the stick to return to centre before another step.
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - step).abs() < 1e-3);
        rig.apply_input(&VrInputFrame::default(), &config, 1.0 / 72.0);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - 2.0 * step).abs() < 1e-3);

        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut smooth = VrRig::from_config(&config);
        smooth.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            0.5,
        );
        assert!(
            (smooth.rig_yaw.to_degrees() - 45.0).abs() < 1e-2,
            "rebound smooth yaw {}",
            smooth.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn smooth_turn_uses_the_rescaled_look_axis_once() {
        let mut config = VrConfig::default();
        config.input.deadzone = 0.2;
        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.6, 0.0],
                ..Default::default()
            },
            &config,
            0.5,
        );
        // 0.6 raw with deadzone 0.2 rescales once to 0.5; 0.5 * 90 deg/s * 0.5 s = 22.5 deg.
        assert!(
            (rig.rig_yaw.to_degrees() - 22.5).abs() < 1e-2,
            "smooth yaw {}",
            rig.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn snap_uses_raw_axis_strict_threshold_and_all_turn_bindings() {
        let config = VrConfig::default();
        assert_eq!(config.comfort.snap_turn_threshold, 0.5);
        assert_eq!(config.comfort.snap_turn_degrees, 45.0);
        let mut rig = VrRig::from_config(&config);
        // Exactly at the threshold does not snap (Vivecraft's strict `> 0.5` raw test).
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.5, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert_eq!(rig.rig_yaw, 0.0);
        // Just above threshold snaps; the deadzone rescale is not applied to snap detection.
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.51, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3);
        // Latched while held above threshold; release re-arms.
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.8, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3);
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.2, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        rig.apply_input(
            &VrInputFrame {
                right_stick: [-0.51, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!(rig.rig_yaw.to_degrees().abs() < 1e-3);

        // Binding both sticks to Turn combines their raw axes (0.3 + 0.3 = 0.6 > 0.5).
        let mut both = VrConfig::default();
        both.input.deadzone = 0.9;
        both.input.bindings.left_stick = Some(GameAction::Turn);
        let mut rig = VrRig::from_config(&both);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [0.3, 0.0],
                right_stick: [0.3, 0.0],
                ..Default::default()
            },
            &both,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3);
        // Opposite equal deflections cancel.
        rig.reset_turn_latch();
        let mut rig = VrRig::from_config(&both);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [0.4, 0.0],
                right_stick: [-0.4, 0.0],
                ..Default::default()
            },
            &both,
            1.0 / 72.0,
        );
        assert_eq!(rig.rig_yaw, 0.0);
    }

    #[test]
    fn turn_input_can_be_disabled_and_smooth_has_single_deadzone() {
        let mut snap_config = VrConfig::default();
        let mut rig = VrRig::from_config(&snap_config);
        let push = VrInputFrame {
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        // Disabled (menu owns input): no turn and latch untouched.
        rig.apply_input_if(&push, &snap_config, 1.0 / 72.0, false);
        assert_eq!(rig.rig_yaw, 0.0);
        rig.apply_input_if(&push, &snap_config, 1.0 / 72.0, true);
        assert!((rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3);
        // Still latched after disabling (no-op preserves latch).
        rig.apply_input_if(&push, &snap_config, 1.0 / 72.0, false);
        rig.apply_input_if(&push, &snap_config, 1.0 / 72.0, true);
        assert!((rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3);

        snap_config.input.deadzone = 0.2;
        snap_config.comfort.smooth_turn = true;
        snap_config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut smooth = VrRig::from_config(&snap_config);
        smooth.apply_input_if(
            &VrInputFrame {
                right_stick: [0.6, 0.0],
                ..Default::default()
            },
            &snap_config,
            0.5,
            false,
        );
        assert_eq!(smooth.rig_yaw, 0.0);
        smooth.apply_input_if(
            &VrInputFrame {
                right_stick: [0.6, 0.0],
                ..Default::default()
            },
            &snap_config,
            0.5,
            true,
        );
        assert!(
            (smooth.rig_yaw.to_degrees() - 22.5).abs() < 1e-2,
            "single deadzone smooth yaw {}",
            smooth.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn head_world_preserves_stage_placement_and_look_direction() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 90f32.to_radians();
        rig.set_origin(DVec3::new(3.0, 70.0, -2.0));
        // An identity OpenXR head in stage space faces stage -Z.
        let stage_from_head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let world = rig.stage_world().head_pose_in_world(stage_from_head);
        let (yaw, pitch) = look_yaw_pitch(world.orientation);
        assert!(
            (yaw.to_degrees() - 90.0).abs() < 1e-3,
            "yaw {}",
            yaw.to_degrees()
        );
        assert!(pitch.abs() < 1e-5);
        assert_vec_close(world.position, Vec3::new(3.0, 71.6, -2.0), "head position");

        rig.update_head(stage_from_head);
        assert_dvec_close(
            rig.head_world_position(),
            DVec3::new(3.0, 71.6, -2.0),
            "f64 head position",
        );

        let helper = head_world(Vec3::new(3.0, 71.6, -2.0), 90f32.to_radians());
        assert_vec_close(helper.position, Vec3::new(3.0, 71.6, -2.0), "helper");
        let camera_world = DVec3::new(3.0, 71.6, -2.0);
        let projection = rig
            .eye_view(
                stage_from_head,
                Fov::symmetric(70f32.to_radians(), 1.0),
                0.05,
                512.0,
                camera_world,
            )
            .projection;
        let expected = horizon_xr::math::asymmetric_projection(
            Fov::symmetric(70f32.to_radians(), 1.0),
            0.05,
            512.0,
        );
        assert_mat_close(projection, expected, "projection");
    }

    #[test]
    fn roomscale_moves_head_and_view_while_frame_camera_stays_the_origin() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        let head0 = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let camera0 = DVec3::new(10.0, 64.0, -3.0);
        rig.place_head_at(head0, camera0);
        rig.update_head(head0);
        let origin_after_anchor = rig.origin();
        assert_dvec_close(rig.head_world_position(), camera0, "anchored head");

        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let left0 = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::IDENTITY);
        let view_before = rig.eye_view(left0, fov, 0.05, 512.0, camera0).view;
        assert_dvec_close(
            rig.update_roomscale(head0),
            DVec3::ZERO,
            "first roomscale sample at anchor",
        );

        // Stage forward is -Z; at rig yaw 0, R_y(PI) maps it to world +Z.
        let head1 = Pose::new(Vec3::new(0.25, 1.6, -0.4), Quat::IDENTITY);
        let delta = rig.update_roomscale(head1);
        let expected_delta = DVec3::new(-0.25, 0.0, 0.4);
        assert_dvec_close(delta, expected_delta, "roomscale walk delta");
        // Persistent origin/translation and Starling's camera origin did not re-anchor.
        assert_dvec_close(
            rig.translation,
            DVec3::new(10.0, 64.0, -3.0) - DVec3::new(0.0, 1.6, 0.0),
            "raw origin persisted",
        );
        assert_dvec_close(rig.origin(), origin_after_anchor, "origin persisted");
        assert_dvec_close(
            rig.head_world_position(),
            camera0 + expected_delta,
            "physical head followed HMD",
        );

        // Rendering still uses the unchanged camera0 as the camera-relative geometry origin.
        let left1 = Pose::new(
            head1.position + Vec3::new(-0.0315, 0.0, 0.0),
            Quat::IDENTITY,
        );
        let view_after = rig.eye_view(left1, fov, 0.05, 512.0, camera0).view;
        assert_ne!(view_before, view_after);
        let transform = rig.world_from_stage();
        let eye_world_position = transform.point(left1.position.as_dvec3());
        let eye_world_orientation = transform.orientation(left1.orientation);
        let relative = Vec3::new(0.0, 0.0, 2.0);
        let world = camera0 + DVec3::from(relative);
        let expected_eye_space =
            (eye_world_orientation.conjugate() * (world - eye_world_position)).as_vec3();
        assert_vec_close(
            view_after.transform_point3(relative),
            expected_eye_space,
            "view moved with physical eye while camera_world stayed put",
        );

        // If the game applies the roomscale delta to its player/camera, an explicit anchor
        // with that coherent camera keeps the persistent origin unchanged (idempotent).
        let camera1 = camera0 + expected_delta;
        let mut anchored = rig;
        anchored.anchor_to_camera(camera1);
        assert_dvec_close(
            anchored.origin(),
            origin_after_anchor,
            "coherent re-anchor keeps origin",
        );
        assert_dvec_close(
            anchored.head_world_position(),
            camera1,
            "anchored to new camera",
        );
    }

    #[test]
    fn roomscale_crouch_and_lean_are_preserved() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.rig_yaw = 0.0;
        let head0 = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let camera = DVec3::new(5.0, 70.0, 2.0);
        rig.place_head_at(head0, camera);
        rig.update_head(head0);
        assert_dvec_close(
            rig.roomscale_offset(),
            DVec3::new(0.0, 1.6, 0.0),
            "standing head offset",
        );

        let crouched = Pose::new(Vec3::new(0.3, 1.0, 0.1), Quat::IDENTITY);
        let delta = rig.update_roomscale(crouched);
        // Stage (0.3, -0.6, 0.1) rotated by R_y(PI) -> (-0.3, -0.6, -0.1).
        assert_dvec_close(delta, DVec3::new(-0.3, -0.6, -0.1), "crouch/lean delta");
        assert_dvec_close(
            rig.head_world_position(),
            camera + delta,
            "crouch/lean moves the physical head",
        );
        assert_dvec_close(
            rig.roomscale_offset(),
            DVec3::new(-0.3, 1.0, -0.1),
            "crouch/lean offset",
        );
        assert!((rig.roomscale_head_height() - 1.0).abs() < 1e-6);

        // Vertical motion stays vertical (and crouch reduces height) under rig yaw.
        rig.rig_yaw = 90f32.to_radians();
        let crouched_more = Pose::new(Vec3::new(0.3, 0.7, 0.1), Quat::IDENTITY);
        let delta = rig.update_roomscale(crouched_more);
        assert!((delta.y + 0.3).abs() < 1e-6, "crouch y {}", delta.y);
        assert!(
            delta.x.abs() < 1e-6 && delta.z.abs() < 1e-6,
            "pure vertical {delta:?}"
        );
        assert!((rig.roomscale_head_height() - 0.7).abs() < 1e-6);
    }

    #[test]
    fn origin_offset_and_seated_mode_affect_anchor_and_roomscale() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.rig_yaw = 0.0;
        // Height/recenter calibration offset in stage space.
        rig.set_origin_offset(Vec3::new(0.0, 0.12, 0.0));
        let head = Pose::new(Vec3::new(0.0, 1.5, 0.0), Quat::IDENTITY);
        let camera = DVec3::new(5.0, 64.0, -7.0);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        assert_dvec_close(
            rig.head_world_position(),
            camera,
            "anchored with origin offset",
        );
        assert_dvec_close(
            rig.translation,
            camera - DVec3::new(0.0, 1.62, 0.0),
            "raw origin folded offset",
        );
        assert_dvec_close(
            rig.roomscale_offset(),
            DVec3::new(0.0, 1.62, 0.0),
            "calibrated head height",
        );

        // Seated mode keeps physical roomscale movement and 6DoF head tracking.
        rig.set_seated(true);
        let moved = Pose::new(Vec3::new(0.2, 1.5, -0.1), Quat::IDENTITY);
        let seated_delta = rig.update_roomscale(moved);
        assert!(
            seated_delta.length() > 0.2,
            "seated roomscale must still move: {seated_delta:?}"
        );
        assert!(
            (rig.head_world_position() - camera).length() > 0.2,
            "seated head still tracks"
        );
        rig.set_seated(false);
        let moved2 = Pose::new(Vec3::new(0.2, 1.5, -0.2), Quat::IDENTITY);
        let delta = rig.update_roomscale(moved2);
        // Only the movement since the seated sample (-0.1 stage z) is returned; stage -Z
        // maps to world +Z at rig yaw 0.
        assert_dvec_close(delta, DVec3::new(0.0, 0.0, 0.1), "post-seated delta");
    }

    #[test]
    fn turn_pivots_about_the_head_and_normalizes_yaw() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 0.0;
        rig.set_world_scale(2.0f64);
        rig.set_origin_offset(Vec3::new(0.1, -0.05, 0.2));
        let head = Pose::new(Vec3::new(0.4, 1.6, 0.2), Quat::IDENTITY);
        let camera = DVec3::new(12.0, 70.0, -4.0);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        let origin_before = rig.origin();
        let head_before = rig.head_world_position();
        assert_vec_close(
            rig.head_forward(),
            Vec3::new(0.0, 0.0, 1.0),
            "initial forward",
        );

        rig.turn(45f32.to_radians());
        assert_dvec_close(
            rig.head_world_position(),
            head_before,
            "head fixed during turn",
        );
        assert!(
            (rig.rig_yaw.to_degrees() - 45.0).abs() < 1e-3,
            "rig yaw {}",
            rig.rig_yaw.to_degrees()
        );
        assert!(
            (rig.game_yaw.to_degrees() - 45.0).abs() < 1e-3,
            "game yaw followed turn {}",
            rig.game_yaw.to_degrees()
        );
        let origin_after = rig.origin();
        assert!(
            (origin_after - origin_before).length() > 0.1,
            "origin moved to pivot around head"
        );
        let old_rotation = DQuat::from_rotation_y(PI_F64);
        let new_rotation = DQuat::from_rotation_y(PI_F64 - f64::from(45f32.to_radians()));
        let stage_head = DVec3::from(head.position) * 2.0;
        let expected_shift = old_rotation * stage_head - new_rotation * stage_head;
        assert_dvec_close(
            origin_after,
            origin_before + expected_shift,
            "origin pivot update",
        );
        let (sy, cy) = 45f32.to_radians().sin_cos();
        assert_vec_close(
            rig.head_forward(),
            Vec3::new(-sy, 0.0, cy),
            "forward turned right",
        );

        // Negative turn normalizes via rem_euclid: 45 - 90 = -45 -> 315 degrees.
        rig.turn(-90f32.to_radians());
        assert!(
            (rig.rig_yaw.to_degrees() - 315.0).abs() < 1e-3,
            "wrapped yaw {}",
            rig.rig_yaw.to_degrees()
        );
        assert_dvec_close(rig.head_world_position(), head_before, "head still fixed");

        // Snap input uses the same head pivot.
        let mut snap_rig = rig;
        snap_rig.reset_turn_latch();
        snap_rig.apply_input(
            &VrInputFrame {
                right_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert_dvec_close(
            snap_rig.head_world_position(),
            head_before,
            "snap turn pivot",
        );
        assert!(
            (snap_rig.rig_yaw.to_degrees() - 0.0).abs() < 1e-3,
            "315 + 45 wraps to 0, got {}",
            snap_rig.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn world_rotation_degrees_normalizes_to_315_and_pivots_about_head() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        let head = Pose::new(Vec3::new(0.3, 1.6, -0.2), Quat::IDENTITY);
        let camera = DVec3::new(-8.0, 70.0, 4.0);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        let head_before = rig.head_world_position();

        rig.set_world_rotation_degrees(-45.0);
        assert!(
            (rig.world_rotation_degrees() - 315.0).abs() < 1e-3,
            "normalized world rotation {}",
            rig.world_rotation_degrees()
        );
        assert_dvec_close(
            rig.head_world_position(),
            head_before,
            "world rotation pivots around head",
        );

        rig.set_world_rotation_degrees(720.0);
        assert!(rig.world_rotation_degrees().abs() < 1e-3);
        assert_dvec_close(rig.head_world_position(), head_before, "still fixed");
        rig.set_world_rotation_degrees(f32::NAN);
        assert!(rig.world_rotation_degrees().abs() < 1e-3);
        rig.set_world_rotation_degrees(-720.0);
        assert!(rig.world_rotation_degrees().abs() < 1e-3);
        assert_dvec_close(rig.head_world_position(), head_before, "still fixed");
    }

    #[test]
    fn world_from_stage_f64_applies_translation_rotation_and_scale() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.rig_yaw = 35f32.to_radians();
        rig.set_world_scale(2.5f32);
        rig.set_origin(DVec3::new(10.0, 64.0, -5.0));
        assert_eq!(rig.world_scale, 2.5);

        let transform = rig.world_from_stage();
        let expected_rotation = DQuat::from_rotation_y(PI_F64 - f64::from(rig.sanitized_yaw()));
        assert_dvec_close(transform.origin, rig.origin(), "transform origin");
        assert!(
            transform.rotation.dot(expected_rotation).abs() > 1.0 - 1e-9,
            "rotation {:?} != {:?}",
            transform.rotation,
            expected_rotation
        );
        let stage_point = DVec3::new(0.25, 1.6, -0.4);
        let expected_point = transform.origin + expected_rotation * (stage_point * 2.5);
        assert_dvec_close(transform.point(stage_point), expected_point, "point");
        assert_dvec_close(
            rig.world_position(stage_point),
            expected_point,
            "rig world_position",
        );
        let expected_matrix = DMat4::from_translation(transform.origin)
            * DMat4::from_quat(expected_rotation)
            * DMat4::from_scale(DVec3::splat(2.5));
        assert_dmat_close(transform.matrix(), expected_matrix, "T*R*S matrix");
        assert_dvec_close(
            transform.matrix().transform_point3(stage_point),
            expected_point,
            "matrix point",
        );
        // Directions rotate but are not scaled or translated.
        let direction = DVec3::new(0.0, 0.0, -1.0);
        assert_dvec_close(
            transform.direction(direction),
            expected_rotation * direction,
            "direction rotation only",
        );
        assert_dvec_close(
            DVec3::from(rig.world_direction(Vec3::NEG_Z)),
            expected_rotation * direction,
            "rig direction",
        );
        // Displacements rotate and scale; inverse round-trips both.
        let displacement = DVec3::new(0.1, 0.2, -0.3);
        assert_dvec_close(
            transform.displacement(displacement),
            expected_rotation * (displacement * 2.5),
            "displacement",
        );
        assert_dvec_close(
            transform.inverse_point(expected_point),
            stage_point,
            "inverse point",
        );
        assert_dvec_close(
            transform.inverse_displacement(transform.displacement(displacement)),
            displacement,
            "inverse displacement",
        );

        // Poses use the same scaled position and rotated orientation.
        let stage_pose = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        let world_pose = rig.world_pose(stage_pose);
        let expected_pose_position = transform.point(stage_pose.position.as_dvec3());
        assert_vec_close(
            world_pose.position,
            expected_pose_position.as_vec3(),
            "pose position",
        );
        let expected_pose_orientation = expected_rotation * stage_pose.orientation.as_dquat();
        let got_q = world_pose.orientation.as_dquat();
        assert!(
            got_q.dot(expected_pose_orientation).abs() > 1.0 - 1e-6,
            "pose orientation {got_q:?} != {expected_pose_orientation:?}"
        );
    }

    #[test]
    fn world_scale_clamps_to_supported_range_and_default_is_one() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        assert_eq!(rig.world_scale, 1.0);
        assert_eq!(rig.snap_yaw_degrees, 45.0);
        rig.set_world_scale(0.001f64);
        assert_eq!(rig.world_scale, WORLD_SCALE_MIN);
        rig.set_world_scale(100.0f64);
        assert_eq!(rig.world_scale, WORLD_SCALE_MAX);
        rig.set_world_scale(f64::NAN);
        assert_eq!(rig.world_scale, 1.0);
        rig.set_world_scale(1.5f32);
        assert_eq!(rig.world_scale, 1.5);
        // Direct field mutation cannot break the transform: sanitized on read.
        rig.world_scale = f64::INFINITY;
        assert_eq!(rig.world_from_stage().scale, 1.0);
        rig.world_scale = 0.0;
        assert_eq!(rig.world_from_stage().scale, 0.1);
        rig.rig_yaw = f32::NAN;
        assert_eq!(rig.world_rotation_degrees(), 0.0);
        assert_eq!(rig.world_from_stage().origin, rig.origin());
    }

    #[test]
    fn origin_offset_and_world_scale_apply_to_anchor_and_view() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.rig_yaw = 35f32.to_radians();
        rig.set_world_scale(2.0f64);
        rig.set_origin_offset(Vec3::new(0.1, 0.2, -0.05));
        rig.set_origin(DVec3::new(10.0, 64.0, -5.0));
        let transform = rig.world_from_stage();

        let camera_world = DVec3::new(11.0, 65.0, -3.0);
        let left = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        let right = Pose::new(Vec3::new(0.0315, 1.6, 0.0), Quat::from_rotation_y(0.10));
        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let left_view = rig.eye_view(left, fov, 0.05, 512.0, camera_world);
        let right_view = rig.eye_view(right, fov, 0.05, 512.0, camera_world);
        assert_eq!(left_view.projection, right_view.projection);
        assert_ne!(left_view.view, right_view.view);

        for (eye_pose, eye_view) in [(left, left_view), (right, right_view)] {
            let eye_position = transform.point(eye_pose.position.as_dvec3());
            let eye_orientation = transform.orientation(eye_pose.orientation);
            for relative in [
                DVec3::ZERO,
                DVec3::new(0.25, -0.1, -2.0),
                DVec3::new(-1.0, 0.5, 4.0),
            ] {
                let world = camera_world + relative;
                let got = eye_view.view.transform_point3(relative.as_vec3());
                // World geometry scales by 1 / world_scale into stage metres.
                let expected = (eye_orientation.conjugate()
                    * ((world - eye_position) / transform.scale))
                    .as_vec3();
                assert_vec_close(got, expected, "scaled/rotated eye view");
            }
        }
        // Anchor uses the scaled head offset and stage origin offset.
        let head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        rig.place_head_at(head, camera_world);
        rig.update_head(head);
        assert_dvec_close(
            rig.head_world_position(),
            camera_world,
            "anchored with scale and offset",
        );
        assert_dvec_close(
            transform.inverse_point(transform.point(DVec3::new(0.3, 0.4, -0.5))),
            DVec3::new(0.3, 0.4, -0.5),
            "scaled inverse roundtrip",
        );
    }

    #[test]
    fn large_world_camera_keeps_eye_precision_in_f64() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 0.7;
        rig.set_world_scale(1.75f64);
        rig.set_origin_offset(Vec3::new(0.05, -0.1, 0.2));
        let huge_origin = DVec3::new(29_999_999.9375, 128.0, -29_999_998.8125);
        rig.set_origin(huge_origin);
        assert_dvec_close(rig.origin(), huge_origin, "set_origin roundtrip f64");

        let head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::from_rotation_y(0.3));
        let camera = DVec3::new(30_000_000.25, 64.0, -30_000_000.75);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        // The f64 head position stays exact even though the legacy Pose field is f32/clamped.
        assert_dvec_close(
            rig.head_world_position(),
            camera,
            "head world position f64 at huge coordinates",
        );
        assert_dvec_close(
            rig.world_from_stage().inverse_point(camera),
            head.position.as_dvec3(),
            "inverse stage point precision",
        );

        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let eye = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::IDENTITY);
        let view = rig.eye_view(eye, fov, 0.05, 512.0, camera);
        let transform = rig.world_from_stage();
        let eye_position = transform.point(eye.position.as_dvec3());
        let eye_orientation = transform.orientation(eye.orientation);
        let relative = Vec3::new(0.0, 0.0, 2.0);
        let world = camera + DVec3::from(relative);
        let expected = (eye_orientation.conjugate()
            * ((world - eye_position) / transform.scale))
            .as_vec3();
        let got = view.view.transform_point3(relative);
        assert_vec_close(got, expected, "eye view precision at large coordinates");
        assert!(got.to_array().iter().all(|value| value.is_finite()));
        let origin = view.view.transform_point3(Vec3::ZERO);
        assert!(origin.length() < 10.0, "camera origin exploded: {origin:?}");
        assert!(origin.to_array().iter().all(|value| value.is_finite()));
    }

    #[test]
    fn merged_eye_poses_slerp_orientation_and_update_head() {
        let left = Pose::new(Vec3::new(-0.032, 1.6, 0.0), Quat::from_rotation_y(-0.2));
        let right = Pose::new(Vec3::new(0.032, 1.6, 0.0), Quat::from_rotation_y(0.2));
        let merged = head_pose_from_eye_poses(&[left, right]);
        assert_vec_close(
            merged.position,
            Vec3::new(0.0, 1.6, 0.0),
            "merged eye midpoint",
        );
        // Midpoint slerp of yaw -0.2 and +0.2 is identity: forward stays stage -Z.
        assert_vec_close(merged.forward(), Vec3::NEG_Z, "merged orientation");

        // Pitch average: straight + 20 degrees up -> 10 degrees up, not eye 0's value.
        let straight = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::IDENTITY);
        let up = Pose::new(
            Vec3::new(0.0315, 1.6, 0.0),
            Quat::from_rotation_x(20f32.to_radians()),
        );
        let mut rig = VrRig::from_config(&VrConfig::default());
        let returned = rig.update_head_from_poses([straight, up]);
        assert_vec_close(
            returned.position,
            Vec3::new(0.0, 1.6, 0.0),
            "update_head_from_poses midpoint",
        );
        let returned = rig.update_head_from_eyes(&[straight, up]);
        assert_vec_close(
            returned.position,
            Vec3::new(0.0, 1.6, 0.0),
            "update_head_from_eyes midpoint",
        );
        assert!(
            (rig.game_pitch.to_degrees() - 10.0).abs() < 1e-3,
            "merged pitch {}",
            rig.game_pitch.to_degrees()
        );
        assert!(rig.game_yaw.abs() < 1e-4, "merged yaw {}", rig.game_yaw);
        assert_dvec_close(
            rig.head_world_position(),
            rig.world_position(DVec3::new(0.0, 1.6, 0.0)),
            "merged head world position",
        );

        // Degenerate/single inputs.
        assert_eq!(head_pose_from_eye_poses(&[]), Pose::IDENTITY);
        let single = head_pose_from_eye_poses(&[left]);
        assert_vec_close(single.position, left.position, "single eye position");
        assert_vec_close(single.forward(), left.forward(), "single eye orientation");

        // Per-eye EyeView still uses each eye's exact pose, not the merged orientation.
        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let camera = rig.head_world_position();
        let left_view = rig.eye_view(straight, fov, 0.05, 512.0, camera);
        let right_view = rig.eye_view(up, fov, 0.05, 512.0, camera);
        assert_ne!(left_view.view, right_view.view);
        for (eye_pose, eye_view) in [(straight, left_view), (up, right_view)] {
            let transform = rig.world_from_stage();
            let eye_position = transform.point(eye_pose.position.as_dvec3());
            let eye_orientation = transform.orientation(eye_pose.orientation);
            let relative = Vec3::new(0.0, 0.0, -2.0);
            let expected = (eye_orientation.conjugate()
                * (camera + DVec3::from(relative) - eye_position))
                .as_vec3();
            assert_vec_close(
                eye_view.view.transform_point3(relative),
                expected,
                "exact per-eye pose",
            );
        }
    }

    #[test]
    fn move_origin_and_set_origin_keep_roomscale_offset_and_views_coherent() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        let head = Pose::new(Vec3::new(0.2, 1.6, -0.3), Quat::IDENTITY);
        let camera = DVec3::new(1.0, 64.0, 1.0);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        let offset_before = rig.roomscale_offset();
        let origin_before = rig.origin();
        let head_before = rig.head_world_position();

        let locomotion = DVec3::new(4.0, 0.5, -2.0);
        rig.move_origin(locomotion);
        assert_dvec_close(rig.origin(), origin_before + locomotion, "moved origin");
        assert_dvec_close(
            rig.head_world_position(),
            head_before + locomotion,
            "head follows moved origin",
        );
        assert_dvec_close(
            rig.roomscale_offset(),
            offset_before,
            "physical roomscale offset preserved",
        );

        let new_origin = DVec3::new(-20.0, 80.0, 30.0);
        rig.set_origin(new_origin);
        assert_dvec_close(rig.origin(), new_origin, "set origin");
        assert_dvec_close(
            rig.head_world_position(),
            new_origin
                + rig
                    .world_from_stage()
                    .displacement(DVec3::from(head.position)),
            "head placed from new origin",
        );
        // A physical step after locomotion still returns the world delta from the new anchor.
        let moved = Pose::new(Vec3::new(0.2, 1.6, -0.4), Quat::IDENTITY);
        let delta = rig.update_roomscale(moved);
        assert_dvec_close(
            delta,
            rig.world_from_stage()
                .displacement(DVec3::new(0.0, 0.0, -0.1)),
            "roomscale delta after origin move",
        );
    }

    #[test]
    fn conservative_fov_covers_both_axes_and_aspect() {
        let aspect = 0.9f32;
        let (half_h, half_v) = (1.15f32, 0.95f32);
        let fov = conservative_fov_degrees(half_h, half_v, aspect);
        assert!(fov > 90.0 && fov < 179.0, "{fov}");
        let tan_half_v = (fov.to_radians() * 0.5).tan();
        assert!(tan_half_v >= half_v, "vertical {tan_half_v} < {half_v}");
        assert!(
            tan_half_v * aspect >= half_h,
            "horizontal {} < {half_h}",
            tan_half_v * aspect
        );
        // A horizontal-heavy field widens the vertical cull on a narrow eye image.
        let wide = conservative_fov_degrees(2.0, 0.5, 0.8);
        let expected = 2.0f32.atan2(0.8).to_degrees() * 2.0;
        assert!(wide >= expected, "{wide} < {expected}");
        assert_eq!(conservative_fov_degrees(f32::NAN, 1.0, 1.0), 90.0);
        assert_eq!(conservative_fov_degrees(1.0, 1.0, 0.0).is_finite(), true);
    }

    #[test]
    fn culling_fov_is_separate_from_the_real_camera_fov() {
        let real = 70.0f32;
        let culling = effective_culling_fov_degrees(real, false, Some(112.0));
        assert_eq!(real, 70.0, "the real FOV must not be overwritten");
        assert_eq!(culling, 112.0);
        assert_eq!(effective_culling_fov_degrees(real, false, None), real);
        assert_eq!(effective_culling_fov_degrees(real, true, Some(112.0)), real);
    }
    #[test]
    fn recenter_puts_the_head_on_the_camera_and_keeps_the_character_yaw() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.set_rig_yaw(0.3);
        let head = Pose::new(
            Vec3::new(0.4, 1.5, -0.2),
            Quat::from_rotation_y(0.5) * Quat::from_rotation_x(0.15),
        );
        let camera = DVec3::new(12.0, 64.0, -3.0);
        let keep_yaw = 1.0f32;
        rig.recenter_to_camera(head, camera, keep_yaw);
        assert!(
            (rig.head_world_position() - camera).length() < 1e-5,
            "view recentered"
        );
        let (yaw, _) = look_yaw_pitch(rig.head_world_orientation());
        let diff = (yaw - keep_yaw + PI_F64 as f32).rem_euclid(TAU_F32) - PI_F64 as f32;
        assert!(diff.abs() < 1e-3, "character yaw kept: {yaw} vs {keep_yaw}");
    }

    #[test]
    fn free_y_tracking_keeps_xz_on_camera_and_lowers_the_view_physically() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.set_world_scale(1.25f64);
        rig.set_rig_yaw(0.4);
        let head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let camera = DVec3::new(10.0, 64.0, -5.0);
        rig.anchor_head_to_camera(head, camera);
        assert_dvec_close(rig.head_world_position(), camera, "anchored head at camera");
        assert!(
            rig.head_camera_offset().length() < 1e-6,
            "zero offset at anchor"
        );

        // Physical crouch: lower the tracked head 0.40 m (0.50 world blocks at scale 1.25).
        let lowered = Pose::new(Vec3::new(0.0, 1.2, 0.0), Quat::IDENTITY);
        rig.follow_camera_free_y(lowered, camera);
        assert_vec_close(
            rig.head_camera_offset_for(lowered),
            Vec3::new(0.0, -0.5, 0.0),
            "vertical H-C offset",
        );
        assert_dvec_close(
            rig.head_world_position(),
            DVec3::new(camera.x, camera.y - 0.5, camera.z),
            "crouched head world",
        );

        // Physical horizontal displacement stays anchored to the game camera XZ.
        let leaned = Pose::new(Vec3::new(0.3, 1.2, -0.2), Quat::IDENTITY);
        rig.follow_camera_free_y(leaned, camera);
        assert_dvec_close(
            rig.head_world_position(),
            DVec3::new(camera.x, camera.y - 0.5, camera.z),
            "horizontal head motion anchored to camera XZ",
        );

        // Game camera vertical motion (jump/fall or controller sneak) moves the view too,
        // keeping the physical crouch offset on top of it.
        let jumped_camera = camera + DVec3::new(0.0, 0.8, 0.0);
        rig.follow_camera_free_y(leaned, jumped_camera);
        assert_dvec_close(
            rig.head_world_position(),
            DVec3::new(camera.x, jumped_camera.y - 0.5, camera.z),
            "free-Y keeps physical offset while following camera Y",
        );

        // Explicit recenter resets the baseline: the current head maps to the camera again
        // and a new physical crouch is measured from the new height.
        rig.recenter_to_camera(leaned, jumped_camera, 0.0);
        assert_dvec_close(
            rig.head_world_position(),
            jumped_camera,
            "recenter resets the height baseline",
        );
        assert!(rig.head_camera_offset_for(leaned).length() < 1e-6);
        let crouched_again = Pose::new(Vec3::new(0.3, 0.9, -0.2), Quat::IDENTITY);
        rig.follow_camera_free_y(crouched_again, jumped_camera);
        assert_vec_close(
            rig.head_camera_offset_for(crouched_again),
            Vec3::new(0.0, -0.375, 0.0),
            "offset measured from the recentered baseline",
        );
    }

    #[test]
    fn joystick_turn_pivots_about_body_and_keeps_roomscale_offset_without_drift() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        let head = Pose::new(Vec3::new(0.3, 1.6, 0.1), Quat::IDENTITY);
        let body = DVec3::new(10.0, 64.0, -5.0);
        rig.anchor_head_to_camera(head, body);
        rig.update_head(head);
        let head_before = rig.head_world_position();
        let offset_before = head_before - body;
        let step = config.comfort.snap_turn_degrees.to_radians();
        for _ in 0..8 {
            rig.turn_about(step, body);
        }
        // A full circle returns the head's roomscale offset exactly; it never drifts from
        // the body pivot.
        let head_after = rig.head_world_position();
        assert!(
            (head_after - head_before).length() < 1e-5,
            "head drifted: {head_before:?} -> {head_after:?}"
        );
        assert!(
            ((head_after - body) - offset_before).length() < 1e-5,
            "roomscale offset drifted after full turn"
        );
        // A quarter turn keeps the distance from the body and rotates the offset 90 degrees.
        rig.turn_about(step * 2.0, body);
        let quarter = rig.head_world_position() - body;
        assert!((quarter.length() - offset_before.length()).abs() < 1e-5);
        assert!((quarter.y - offset_before.y).abs() < 1e-5);
        let horizontal_dot = quarter.x * offset_before.x + quarter.z * offset_before.z;
        assert!(
            horizontal_dot.abs() < 1e-4,
            "horizontal offset did not rotate 90 degrees: {offset_before:?} -> {quarter:?}"
        );
    }

    #[test]
    fn world_scale_and_player_height_preserve_the_view_when_changed_live() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        let head = Pose::new(Vec3::new(0.2, 1.6, -0.3), Quat::IDENTITY);
        let camera = DVec3::new(4.0, 65.0, -2.0);
        rig.anchor_head_to_camera(head, camera);
        rig.update_head(head);
        let before = rig.head_world_position();
        rig.set_world_scale_preserving_head(2.0);
        assert_dvec_close(rig.head_world_position(), before, "head stays put");
        let view_2x = rig.eye_view(
            head,
            Fov::symmetric(90f32.to_radians(), 1.0),
            0.05,
            256.0,
            camera,
        );
        rig.set_world_scale_preserving_head(1.0);
        let view_1x = rig.eye_view(
            head,
            Fov::symmetric(90f32.to_radians(), 1.0),
            0.05,
            512.0,
            camera,
        );
        let point = Vec3::new(1.0, 2.0, 3.0);
        let at_2x = view_2x.view.transform_point3(point);
        let at_1x = view_1x.view.transform_point3(point);
        // With 2 blocks per physical metre, the same world offset is half as far in view
        // space: World Scale now visibly changes the world's size.
        assert_vec_close(at_2x, at_1x * 0.5, "world scale changes rendered size");
        assert!(at_2x.length() < at_1x.length());

        // Positive eye-height calibration offset raises the rendered eye relative to camera.
        rig.set_eye_height_offset(0.28);
        rig.anchor_head_to_camera(head, camera);
        assert!(
            (rig.head_world_position() - (camera + DVec3::new(0.0, 0.28, 0.0))).length() < 1e-6
        );
        assert!((rig.head_camera_offset().y - 0.28).abs() < 1e-5);
        // Crouching below the anchor keeps the calibration offset plus physical drop.
        let lowered = Pose::new(Vec3::new(0.2, 1.2, -0.3), Quat::IDENTITY);
        rig.update_head(lowered);
        assert!((rig.head_camera_offset_for(lowered).y - (0.28 - 0.4)).abs() < 1e-5);
    }

    #[test]
    fn free_y_first_frame_uses_head_height_as_baseline() {
        let mut rig = VrRig::from_config(&VrConfig::default());
        rig.set_world_scale(2.0);
        let head = Pose::new(Vec3::new(0.1, 1.4, -0.2), Quat::IDENTITY);
        let camera = DVec3::new(3.0, 70.0, 4.0);
        rig.follow_camera_free_y(head, camera);
        assert_dvec_close(
            rig.head_world_position(),
            camera,
            "first tracked frame maps the head to the camera without a stale offset",
        );
        assert!(rig.head_camera_offset().length() < 1e-6);
        let lower = Pose::new(Vec3::new(0.1, 1.1, -0.2), Quat::IDENTITY);
        rig.follow_camera_free_y(lower, camera);
        assert_vec_close(
            rig.head_camera_offset_for(lower),
            Vec3::new(0.0, -0.6, 0.0),
            "crouch after first frame scales with world_scale",
        );
    }
}
