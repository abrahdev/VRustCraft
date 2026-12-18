//! Pure pose, look and stereo projection math.
//!
//! # Conventions
//!
//! * **OpenXR stage space** is right-handed with `+Y` up, `-Z` forward and `+X` right. An
//!   identity [`Pose`] looks along `-Z`.
//! * **Minecraft world space** is right-handed (`+X` east, `+Y` up, `+Z` south), with one
//!   block equal to one metre. A player with yaw `0` looks along `+Z`; increasing yaw turns
//!   clockwise from above, toward `-X` (yaw `90°` looks west). In this crate pitch is
//!   positive looking **up**.
//! * **Starling's camera** (`camera::view_matrix(yaw, pitch)` in `horizon-client-render`)
//!   uses the same yaw but the opposite pitch sign: its `pitch` is positive looking down.
//!   Negate the pitch from [`look_yaw_pitch`] when feeding the game camera.
//! * **Clip space** follows the renderer's reversed-Z convention: x/y NDC span
//!   `-1..=1`, depth `0` is the far plane and depth `1` is the near plane.
//!
//! The projection convention is easy to get backwards: `glam` 0.30's signature is
//! `Mat4::perspective_rh(fov_y, aspect, z_near, z_far)`, while Starling's
//! `world_projection` calls
//! `Mat4::perspective_rh(fov_degrees.to_radians(), aspect, far, NEAR_PLANE)`. Passing the
//! far plane as glam's `z_near` and the near plane as its `z_far` turns glam's standard
//! `[0, 1]` matrix into reversed-Z (near maps to `1`, far maps to `0`), which is what the
//! world pass and `Globals.view_proj` use. [`asymmetric_projection`] matches that exact call
//! for a symmetric FOV; [`asymmetric_projection_zero_to_one`] is the standard
//! near-to-0/far-to-1 variant when a caller wants it.

use std::f32::consts::PI;

use glam::{Mat4, Quat, Vec3, Vec4};

/// Degrees-to-radians conversion factor.
pub const DEG_TO_RAD: f32 = PI / 180.0;
/// Vanilla player eye height above the feet, in blocks (metres).
pub const EYE_HEIGHT: f32 = 1.62;
/// Largest absolute position coordinate accepted for a [`Pose`], in metres.
///
/// Non-finite coordinates become `0` and larger magnitudes are clamped component-wise so
/// transforms stay finite even if the runtime reports a glitched pose.
pub const MAX_POSE_COORDINATE: f32 = 1.0e6;
/// Maximum absolute pitch returned by [`look_yaw_pitch`] (`π/2 - 1e-4` radians).
pub const MAX_LOOK_PITCH: f32 = PI * 0.5 - 1e-4;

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
/// For a `world_from_eye` pose, `position` is the eye in world space and `orientation` maps
/// eye-local axes to world axes. [`Pose::transform_point`] applies the pose to a local point.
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

    /// Builds a pose with a sanitized position and orientation.
    ///
    /// Non-finite position components become `0` and coordinates outside
    /// `±`[`MAX_POSE_COORDINATE`] are clamped. The orientation is normalized only when its
    /// squared length is finite and greater than `1e-12`; otherwise it falls back to
    /// identity instead of producing NaNs or a zero quaternion.
    pub fn new(position: Vec3, orientation: Quat) -> Self {
        Self {
            position: sanitize_position(position),
            orientation: sanitize_orientation(orientation),
        }
    }

    /// Builds a pose from an OpenXR `(x, y, z, w)` quaternion and `(x, y, z)` position.
    ///
    /// Position and orientation are sanitized as in [`Pose::new`]: non-finite or gigantic
    /// values cannot produce NaNs or a degenerate quaternion.
    pub fn from_xr_quat_pos(orientation: [f32; 4], position: [f32; 3]) -> Self {
        let q = Quat::from_xyzw(
            orientation[0],
            orientation[1],
            orientation[2],
            orientation[3],
        );
        Self::new(Vec3::from_array(position), q)
    }

    /// The pose in OpenXR `(x, y, z, w)` quaternion and `(x, y, z)` position form.
    pub fn to_xr_quat_pos(self) -> ([f32; 4], [f32; 3]) {
        let q = self.normalized_orientation();
        (
            [q.x, q.y, q.z, q.w],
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
}

impl std::ops::Mul for Pose {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        self.compose(rhs)
    }
}

/// Asymmetric field of view in radians, as OpenXR reports it.
///
/// Left and down angles are negative; right and up angles are positive, relative to the
/// optical axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fov {
    pub angle_left: f32,
    pub angle_right: f32,
    pub angle_up: f32,
    pub angle_down: f32,
}

impl Fov {
    /// A symmetric FOV from a vertical FOV and an aspect ratio (`width / height`).
    pub fn symmetric(vertical_fov_radians: f32, aspect: f32) -> Self {
        let half_y = vertical_fov_radians * 0.5;
        let half_x = (half_y.tan() * aspect).atan();
        Self {
            angle_left: -half_x,
            angle_right: half_x,
            angle_up: half_y,
            angle_down: -half_y,
        }
    }

    /// Total horizontal FOV in radians.
    pub fn horizontal(self) -> f32 {
        self.angle_right - self.angle_left
    }

    /// Total vertical FOV in radians.
    pub fn vertical(self) -> f32 {
        self.angle_up - self.angle_down
    }
}

/// Builds the asymmetric stereo projection used by Starling's world pass.
///
/// The depth range matches `glam::Mat4::perspective_rh(fov_y, aspect, far, near)` (the call
/// in `world_projection`): reversed-Z with near mapped to `1` and far mapped to `0`.
///
/// Requires finite `near > 0`, `far > near` or `far = +infinity`, a finite FOV and
/// `angle_right > angle_left`, `angle_up > angle_down`. Invalid inputs (including an
/// overflowed or non-finite depth range or tangent) return a finite fallback:
/// [`Mat4::IDENTITY`].
pub fn asymmetric_projection(fov: Fov, near: f32, far: f32) -> Mat4 {
    if !valid_depth_range(near, far) {
        return Mat4::IDENTITY;
    }
    let (depth_zz, depth_wz) = if far.is_infinite() {
        // Limit t = near / far -> 0: reversed-Z far -> 0, near -> 1.
        (0.0, near)
    } else {
        let t = near / far;
        let denominator = 1.0 - t;
        if !denominator.is_finite() || denominator <= 0.0 {
            return Mat4::IDENTITY;
        }
        // Reversed-Z: near -> 1, far -> 0, stable against near * far overflow.
        (t / denominator, near / denominator)
    };
    asymmetric_with_depth(fov, near, depth_zz, depth_wz)
}

/// Standard `[0, 1]` depth variant of [`asymmetric_projection`]: near maps to `0`, far to
/// `1`.
///
/// Starling's world pass is reversed-Z, so most game callers want [`asymmetric_projection`].
/// This variant is provided for passes that use standard `0..=1` depth. It accepts an
/// infinite `far` and returns [`Mat4::IDENTITY`] for invalid inputs, like
/// [`asymmetric_projection`].
pub fn asymmetric_projection_zero_to_one(fov: Fov, near: f32, far: f32) -> Mat4 {
    if !valid_depth_range(near, far) {
        return Mat4::IDENTITY;
    }
    let (depth_zz, depth_wz) = if far.is_infinite() {
        // Limit t = near / far -> 0: standard near -> 0, far -> 1.
        (-1.0, -near)
    } else {
        let t = near / far;
        let denominator = 1.0 - t;
        if !denominator.is_finite() || denominator <= 0.0 {
            return Mat4::IDENTITY;
        }
        // Standard near-to-0 / far-to-1 depth, stable against near * far overflow.
        (-1.0 / denominator, -near / denominator)
    };
    asymmetric_with_depth(fov, near, depth_zz, depth_wz)
}

fn valid_depth_range(near: f32, far: f32) -> bool {
    near.is_finite() && near > 0.0 && (far == f32::INFINITY || (far.is_finite() && far > near))
}

fn asymmetric_with_depth(fov: Fov, near: f32, depth_zz: f32, depth_wz: f32) -> Mat4 {
    if !fov.angle_left.is_finite()
        || !fov.angle_right.is_finite()
        || !fov.angle_up.is_finite()
        || !fov.angle_down.is_finite()
        || fov.angle_right <= fov.angle_left
        || fov.angle_up <= fov.angle_down
        || !depth_zz.is_finite()
        || !depth_wz.is_finite()
    {
        return Mat4::IDENTITY;
    }
    let l = fov.angle_left.tan() * near;
    let r = fov.angle_right.tan() * near;
    let b = fov.angle_down.tan() * near;
    let t = fov.angle_up.tan() * near;
    let rl = r - l;
    let tb = t - b;
    if !l.is_finite()
        || !r.is_finite()
        || !b.is_finite()
        || !t.is_finite()
        || !rl.is_finite()
        || !tb.is_finite()
        || rl <= 0.0
        || tb <= 0.0
    {
        return Mat4::IDENTITY;
    }
    let matrix = Mat4::from_cols(
        Vec4::new(2.0 * near / rl, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 * near / tb, 0.0, 0.0),
        Vec4::new((r + l) / rl, (t + b) / tb, depth_zz, -1.0),
        Vec4::new(0.0, 0.0, depth_wz, 0.0),
    );
    if matrix.to_cols_array().iter().all(|value| value.is_finite()) {
        matrix
    } else {
        Mat4::IDENTITY
    }
}

/// The world-to-eye view matrix for an eye pose (`world_from_eye`).
pub fn eye_view(eye_pose: Pose) -> Mat4 {
    let inverse = eye_pose.inverse();
    Mat4::from_translation(inverse.position) * Mat4::from_quat(inverse.orientation)
}

/// The clip-space transform `projection * view`.
pub fn view_projection(view: Mat4, projection: Mat4) -> Mat4 {
    projection * view
}

/// The world-from-stage transform for a player facing game `yaw_radians` with the stage
/// origin at `translation`.
///
/// OpenXR's stage forward is `-Z` while game yaw `0` faces `+Z`, hence the `PI - yaw`
/// rotation about `+Y`.
pub fn world_from_stage(yaw_radians: f32, translation: Vec3) -> Pose {
    Pose {
        position: translation,
        orientation: Quat::from_rotation_y(PI - yaw_radians),
    }
}

/// The head pose in the world from the stage rig and the OpenXR `stage_from_head` pose.
pub fn head_pose_in_world(world_from_stage: Pose, stage_from_head: Pose) -> Pose {
    world_from_stage * stage_from_head
}

/// The game rig: the stage's placement in the world plus tracking preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageWorld {
    pub world_from_stage: Pose,
    pub snap_yaw_degrees: f32,
}

impl StageWorld {
    pub fn new(world_from_stage: Pose, snap_yaw_degrees: f32) -> Self {
        Self {
            world_from_stage,
            snap_yaw_degrees,
        }
    }

    /// A rig facing `yaw_radians` with the stage origin at `translation`.
    pub fn from_yaw_translation(
        yaw_radians: f32,
        translation: Vec3,
        snap_yaw_degrees: f32,
    ) -> Self {
        Self::new(world_from_stage(yaw_radians, translation), snap_yaw_degrees)
    }

    /// The head pose in the world for an OpenXR `stage_from_head` pose.
    pub fn head_pose_in_world(&self, stage_from_head: Pose) -> Pose {
        head_pose_in_world(self.world_from_stage, stage_from_head)
    }
}

/// The unit gaze direction for game yaw/pitch (radians, yaw `0` = `+Z`, pitch positive up).
pub fn look_direction(yaw_radians: f32, pitch_radians: f32) -> Vec3 {
    let (sy, cy) = yaw_radians.sin_cos();
    let (sp, cp) = pitch_radians.sin_cos();
    Vec3::new(-sy * cp, sp, cy * cp)
}

/// The head quaternion for game yaw/pitch (radians, yaw `0` = `+Z`, pitch positive up).
///
/// The result follows OpenXR's orientation convention (`-Z` forward): its forward vector is
/// [`look_direction`].
pub fn yaw_pitch_quat(yaw_radians: f32, pitch_radians: f32) -> Quat {
    Quat::from_rotation_y(PI - yaw_radians) * Quat::from_rotation_x(pitch_radians)
}

/// Converts an OpenXR/world orientation into game yaw/pitch in radians.
///
/// Yaw `0` looks along `+Z` and increasing yaw turns right (toward `-X`). Pitch is positive
/// looking up, clamped to `±`[`MAX_LOOK_PITCH`] (`±(π/2 - 1e-4)`) so yaw stays stable at
/// gimbal lock. The orientation is interpreted in OpenXR convention (`-Z` forward); an
/// identity orientation therefore faces `-Z`, which is game yaw `PI`. Non-finite,
/// degenerate or gigantic orientations fall back to identity.
///
/// Starling's camera `pitch` is positive looking down, so negate this pitch when driving
/// `camera::view_matrix`.
pub fn look_yaw_pitch(orientation: Quat) -> (f32, f32) {
    let q = sanitize_orientation(orientation);
    let forward = q * Vec3::NEG_Z;
    // atan2(y, horizontal) avoids asin's precision loss near ±1 at gimbal lock.
    let horizontal = (forward.x * forward.x + forward.z * forward.z).sqrt();
    let raw_pitch = forward.y.atan2(horizontal);
    let pitch = raw_pitch.clamp(-MAX_LOOK_PITCH, MAX_LOOK_PITCH);
    let yaw = if raw_pitch.abs() <= MAX_LOOK_PITCH {
        (-forward.x).atan2(forward.z)
    } else {
        // Near vertical the forward horizontal component is rounding noise, so atan2 can
        // jump by half a turn. The rotation's +X axis is unaffected by pitch, so use it to
        // recover yaw continuously for a yaw-pitch orientation.
        let right_x = 1.0 - 2.0 * (q.y * q.y + q.z * q.z);
        let right_z = 2.0 * (q.x * q.z - q.w * q.y);
        wrap_angle(PI - (-right_z).atan2(right_x))
    };
    (yaw, pitch)
}

fn wrap_angle(angle: f32) -> f32 {
    let two_pi = 2.0 * PI;
    let wrapped = angle.rem_euclid(two_pi);
    if wrapped > PI {
        wrapped - two_pi
    } else {
        wrapped
    }
}

/// A discrete snap turn emitted when the accumulated turn angle reaches `step_degrees`.
///
/// `angle_radians` is the accumulated turn angle; the returned angle is `+step` for positive
/// accumulation and `-step` for negative accumulation (in radians). Returns `None` below the
/// threshold or for invalid inputs.
pub fn snap_turn(angle_radians: f32, step_degrees: f32) -> Option<f32> {
    if !angle_radians.is_finite()
        || !step_degrees.is_finite()
        || step_degrees <= 0.0
        || angle_radians == 0.0
    {
        return None;
    }
    let step = step_degrees * DEG_TO_RAD;
    if angle_radians >= step {
        Some(step)
    } else if angle_radians <= -step {
        Some(-step)
    } else {
        None
    }
}

/// Accumulates analog turn deltas until one snap step fires.
///
/// After a snap fires the accumulator resets, so one fast update emits one snap rather than
/// a queue of them. Reversing the stick before the threshold walks the accumulator back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapTurnAccumulator {
    accumulated_radians: f32,
}

impl SnapTurnAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accumulated_radians(&self) -> f32 {
        self.accumulated_radians
    }

    pub fn reset(&mut self) {
        self.accumulated_radians = 0.0;
    }

    /// Adds `delta_radians` and returns a signed snap step in radians if the threshold was
    /// crossed this update.
    ///
    /// Invalid `delta_radians` or `step_degrees` return `None` without changing the
    /// accumulator. If the sum overflows to a non-finite value, the accumulator resets to
    /// `0`.
    pub fn push(&mut self, delta_radians: f32, step_degrees: f32) -> Option<f32> {
        if !delta_radians.is_finite() || !step_degrees.is_finite() || step_degrees <= 0.0 {
            return None;
        }
        self.accumulated_radians += delta_radians;
        if !self.accumulated_radians.is_finite() {
            self.accumulated_radians = 0.0;
            return None;
        }
        let turn = snap_turn(self.accumulated_radians, step_degrees)?;
        self.accumulated_radians = 0.0;
        Some(turn)
    }
}

/// Smooth-turn angular delta in radians from a stick's horizontal axis.
///
/// `delta_stick_x` is clamped to `-1..=1`, passed through a radial deadzone and rescaled so
/// full deflection reaches `speed_rad_s`. The result is `stick * speed_rad_s * dt`; negative
/// or non-finite `dt`/`speed_rad_s` and invalid inputs yield `0`. A deadzone `>= 1` disables
/// turning.
pub fn smooth_turn(delta_stick_x: f32, deadzone: f32, speed_rad_s: f32, dt: f32) -> f32 {
    if !delta_stick_x.is_finite()
        || !deadzone.is_finite()
        || !speed_rad_s.is_finite()
        || !dt.is_finite()
        || speed_rad_s <= 0.0
        || dt <= 0.0
        || deadzone >= 1.0
    {
        return 0.0;
    }
    let dz = deadzone.max(0.0);
    let x = delta_stick_x.clamp(-1.0, 1.0);
    let magnitude = x.abs();
    if magnitude <= dz {
        return 0.0;
    }
    let rescaled = ((magnitude - dz) / (1.0 - dz)).clamp(0.0, 1.0);
    let signed = rescaled.copysign(x);
    signed * speed_rad_s * dt
}

/// Offset to add to a measured eye height so it reaches `desired_eye_height`.
///
/// With one Minecraft block equal to one metre, a measured height of `1.5` and the vanilla
/// eye height of `1.62` give `+0.12`; a taller headset gives a negative offset.
pub fn floor_offset(desired_eye_height: f32, measured_eye_height: f32) -> f32 {
    if !desired_eye_height.is_finite() || !measured_eye_height.is_finite() {
        return 0.0;
    }
    desired_eye_height - measured_eye_height
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    fn assert_close(a: f32, b: f32, eps: f32, what: &str) {
        assert!((a - b).abs() <= eps, "{what}: {a} != {b} (eps {eps})");
    }

    fn ndc(matrix: Mat4, point: Vec3) -> Vec3 {
        let clip = matrix * Vec4::new(point.x, point.y, point.z, 1.0);
        assert!(clip.w > 0.0, "point behind camera: {point:?}");
        Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w)
    }

    #[test]
    fn pose_transforms_points_and_inverts() {
        let q = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.2);
        let pose = Pose::from_xr_quat_pos(
            [q.x * 2.0, q.y * 2.0, q.z * 2.0, q.w * 2.0],
            [1.0, 2.0, 3.0],
        );
        let local = Vec3::new(0.5, -0.25, -4.0);
        let world = pose.transform_point(local);
        let back = pose.inverse().transform_point(world);
        assert!((back - local).length() < 1e-5, "{back:?} != {local:?}");
        let round = pose * pose.inverse();
        assert!(round.position.length() < 1e-5);
        let (xyzw, pos) = pose.to_xr_quat_pos();
        assert!((Vec3::from_array(pos) - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
        assert!((xyzw[3] - q.w).abs() < 1e-6);
        // An invalid quaternion falls back to identity instead of NaN.
        let broken = Pose::from_xr_quat_pos([0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(broken.orientation, Quat::IDENTITY);
    }

    #[test]
    fn symmetric_stereo_matches_starling_world_projection() {
        let aspect = 16.0 / 9.0;
        let fov_y = 70f32.to_radians();
        let near = 0.05;
        let far = 512.0;
        let fov = Fov::symmetric(fov_y, aspect);
        let asymmetric = asymmetric_projection(fov, near, far);
        // The exact call Starling's `world_projection` makes (far passed as glam's z_near).
        let starling = Mat4::perspective_rh(fov_y, aspect, far, near);
        for (i, (a, b)) in asymmetric
            .to_cols_array()
            .iter()
            .zip(starling.to_cols_array().iter())
            .enumerate()
        {
            assert!(
                (a - b).abs() < 1e-5,
                "element {i}: {a} != {b}\n{asymmetric:?}\n{starling:?}"
            );
        }
    }

    #[test]
    fn asymmetric_projection_maps_frustum_to_clip_space() {
        let fov = Fov {
            angle_left: -50f32.to_radians(),
            angle_right: 40f32.to_radians(),
            angle_up: 35f32.to_radians(),
            angle_down: -30f32.to_radians(),
        };
        let near = 0.1f32;
        let far = 100.0f32;
        let proj = asymmetric_projection(fov, near, far);
        let point = |angle_x: f32, angle_y: f32, z: f32| {
            Vec3::new(angle_x.tan() * -z, angle_y.tan() * -z, z)
        };
        let right = ndc(proj, point(fov.angle_right, 0.0, -near));
        let left = ndc(proj, point(fov.angle_left, 0.0, -near));
        let up = ndc(proj, point(0.0, fov.angle_up, -near));
        let down = ndc(proj, point(0.0, fov.angle_down, -near));
        assert_close(right.x, 1.0, 1e-5, "right edge x");
        assert_close(left.x, -1.0, 1e-5, "left edge x");
        assert_close(up.y, 1.0, 1e-5, "up edge y");
        assert_close(down.y, -1.0, 1e-5, "down edge y");
        // Reversed-Z matches Starling: near -> 1, far -> 0.
        assert_close(right.z, 1.0, 1e-5, "near depth");
        let far_center = ndc(proj, Vec3::new(0.0, 0.0, -far));
        assert_close(far_center.z, 0.0, 1e-5, "far depth");
        // Interior points stay inside [-1, 1] on all axes.
        for x in [-0.5, 0.0, 0.5] {
            for y in [-0.5, 0.0, 0.5] {
                for z in [-near, -(near + far) * 0.5, -far * 0.9] {
                    let p = ndc(proj, Vec3::new(x * z.abs(), y * z.abs(), z));
                    assert!(
                        p.x.abs() <= 1.0 + 1e-5
                            && p.y.abs() <= 1.0 + 1e-5
                            && p.z >= -1e-5
                            && p.z <= 1.0 + 1e-5,
                        "interior point escaped frustum: {p:?}"
                    );
                }
            }
        }
        // The standard variant has near -> 0 and far -> 1.
        let standard = asymmetric_projection_zero_to_one(fov, near, far);
        assert_close(
            ndc(standard, Vec3::new(0.0, 0.0, -near)).z,
            0.0,
            1e-5,
            "standard near depth",
        );
        assert_close(
            ndc(standard, Vec3::new(0.0, 0.0, -far)).z,
            1.0,
            1e-5,
            "standard far depth",
        );
        let symmetric = asymmetric_projection_zero_to_one(
            Fov::symmetric(70f32.to_radians(), 16.0 / 9.0),
            0.05,
            512.0,
        );
        let glam_standard = Mat4::perspective_rh(70f32.to_radians(), 16.0 / 9.0, 0.05, 512.0);
        for (a, b) in symmetric
            .to_cols_array()
            .iter()
            .zip(glam_standard.to_cols_array().iter())
        {
            assert!((a - b).abs() < 1e-5, "{a} != {b}");
        }
    }

    #[test]
    fn asymmetry_shifts_the_projection_center_toward_the_wider_side() {
        let near = 0.5f32;
        let ahead = Vec3::new(0.0, 0.0, -near);
        let right_heavy = Fov {
            angle_left: -20f32.to_radians(),
            angle_right: 40f32.to_radians(),
            angle_up: 30f32.to_radians(),
            angle_down: -30f32.to_radians(),
        };
        let left_heavy = Fov {
            angle_left: -40f32.to_radians(),
            angle_right: 20f32.to_radians(),
            angle_up: 30f32.to_radians(),
            angle_down: -30f32.to_radians(),
        };
        let p_right = ndc(asymmetric_projection(right_heavy, near, 100.0), ahead);
        let p_left = ndc(asymmetric_projection(left_heavy, near, 100.0), ahead);
        // More frustum on the right pushes the straight-ahead point left of centre, and
        // vice versa for a left-heavy eye.
        assert!(p_right.x < -0.05, "{p_right:?}");
        assert!(p_left.x > 0.05, "{p_left:?}");
        assert_close(p_right.x, -p_left.x, 1e-4, "mirrored shift");
        // Vertical asymmetry moves the centre vertically in the same way.
        let up_heavy = Fov {
            angle_left: -30f32.to_radians(),
            angle_right: 30f32.to_radians(),
            angle_up: 45f32.to_radians(),
            angle_down: -15f32.to_radians(),
        };
        let p_up = ndc(asymmetric_projection(up_heavy, near, 100.0), ahead);
        assert!(p_up.y < -0.05, "{p_up:?}");
        let symmetric = ndc(
            asymmetric_projection(Fov::symmetric(60f32.to_radians(), 1.0), near, 100.0),
            ahead,
        );
        assert_close(symmetric.x, 0.0, 1e-6, "symmetric x");
        assert_close(symmetric.y, 0.0, 1e-6, "symmetric y");
    }

    #[test]
    fn eye_view_maps_world_points_into_eye_space() {
        let pose = Pose {
            position: Vec3::new(10.0, 64.0, -5.0),
            orientation: Quat::from_rotation_y(1.1) * Quat::from_rotation_x(-0.2),
        };
        let view = eye_view(pose);
        for local in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.5, -0.25, -4.0),
            Vec3::new(-2.0, 3.0, 1.0),
        ] {
            let world = pose.transform_point(local);
            let seen = view.transform_point3(world);
            assert!((seen - local).length() < 1e-5, "{seen:?} != {local:?}");
        }
        assert_eq!(eye_view(Pose::IDENTITY), Mat4::IDENTITY);
        // The rendered transform is projection * view.
        let projection =
            asymmetric_projection(Fov::symmetric(70f32.to_radians(), 16.0 / 9.0), 0.05, 512.0);
        assert_eq!(view_projection(view, projection), projection * view);
    }

    #[test]
    fn stage_world_maps_openxr_orientation_to_game_yaw_and_pitch() {
        let translation = Vec3::new(10.0, 70.0, -5.0);
        let rig = world_from_stage(0.0, translation);
        assert_eq!(rig.position, translation);
        // Identity OpenXR head (facing -Z) placed with yaw 0 faces game +Z.
        let head = Pose::IDENTITY;
        let world = head_pose_in_world(rig, head);
        assert!(
            (world.forward() - Vec3::Z).length() < 1e-5,
            "{:?}",
            world.forward()
        );
        let (yaw, pitch) = look_yaw_pitch(world.orientation);
        assert!(yaw.abs() < 1e-5 && pitch.abs() < 1e-5, "{yaw} {pitch}");
        // Yaw 90 looks toward -X, matching the game camera's yaw convention.
        let rig90 = world_from_stage(90f32.to_radians(), Vec3::ZERO);
        let f90 = head_pose_in_world(rig90, head).forward();
        assert!((f90 - Vec3::NEG_X).length() < 1e-5, "{f90:?}");
        // A head offset in stage space is rotated and translated into the world.
        let stage_from_head = Pose {
            position: Vec3::new(0.3, 1.6, -0.2),
            orientation: Quat::from_rotation_y(-0.5) * Quat::from_rotation_x(0.1),
        };
        let world_head = head_pose_in_world(rig, stage_from_head);
        let expected_pos = rig.transform_point(stage_from_head.position);
        assert!((world_head.position - expected_pos).length() < 1e-5);
        let stage = StageWorld::from_yaw_translation(0.0, translation, 30.0);
        assert_eq!(stage.world_from_stage, rig);
        assert_eq!(stage.snap_yaw_degrees, 30.0);
        assert_eq!(stage.head_pose_in_world(stage_from_head), world_head);
    }

    #[test]
    fn look_yaw_pitch_round_trips_yaw_pitch_quaternions() {
        let angle_diff = |a: f32, b: f32| (a - b + PI).rem_euclid(2.0 * PI) - PI;
        for yaw_deg in [-170.0f32, -90.0, -35.0, 0.0, 45.0, 90.0, 170.0] {
            for pitch_deg in [-70.0f32, -15.0, 0.0, 20.0, 70.0] {
                let yaw = yaw_deg.to_radians();
                let pitch = pitch_deg.to_radians();
                let q = yaw_pitch_quat(yaw, pitch);
                let (got_yaw, got_pitch) = look_yaw_pitch(q);
                assert!(
                    angle_diff(got_yaw, yaw).abs() < 1e-4,
                    "yaw {yaw_deg}: {got_yaw} vs {yaw}"
                );
                assert!(
                    (got_pitch - pitch).abs() < 1e-4,
                    "pitch {pitch_deg}: {got_pitch} vs {pitch}"
                );
                let forward = q * Vec3::NEG_Z;
                let expected = look_direction(yaw, pitch);
                assert!(
                    (forward - expected).length() < 1e-5,
                    "{forward:?} {expected:?}"
                );
            }
        }
        // Pitch positive looks up, and a raw OpenXR identity faces -Z (yaw PI).
        let (_, up) = look_yaw_pitch(yaw_pitch_quat(0.0, 30f32.to_radians()));
        assert!(up > 0.4);
        let (yaw_identity, pitch_identity) = look_yaw_pitch(Quat::IDENTITY);
        assert!(angle_diff(yaw_identity, PI).abs() < 1e-5);
        assert!(pitch_identity.abs() < 1e-5);
    }

    #[test]
    fn snap_turn_fires_signed_steps_from_the_accumulator() {
        let step = 30.0f32.to_radians();
        assert_eq!(snap_turn(0.0, 30.0), None);
        assert_eq!(snap_turn(0.2, 30.0), None);
        assert_eq!(snap_turn(-0.2, 30.0), None);
        let positive = snap_turn(0.6, 30.0).expect("positive threshold");
        assert_close(positive, step, 1e-6, "positive step");
        let negative = snap_turn(-0.6, 30.0).expect("negative threshold");
        assert_close(negative, -step, 1e-6, "negative step");
        assert_eq!(snap_turn(0.6, 0.0), None);
        assert_eq!(snap_turn(f32::NAN, 30.0), None);

        let mut positive_acc = SnapTurnAccumulator::new();
        let mut emitted = Vec::new();
        for _ in 0..12 {
            if let Some(turn) = positive_acc.push(0.12, 30.0) {
                emitted.push(turn);
            }
        }
        // 0.12 rad per tick reaches 0.60 rad at the 5th and 10th ticks.
        assert_eq!(emitted.len(), 2, "{emitted:?}");
        assert!(emitted.iter().all(|&turn| (turn - step).abs() < 1e-6));

        let mut negative_acc = SnapTurnAccumulator::new();
        let mut emitted = Vec::new();
        for _ in 0..8 {
            if let Some(turn) = negative_acc.push(-0.12, 30.0) {
                emitted.push(turn);
            }
        }
        assert_eq!(emitted.len(), 1, "{emitted:?}");
        assert_close(emitted[0], -step, 1e-6, "accumulated negative step");
        // Reversing before the threshold walks the accumulator back down.
        let mut acc = SnapTurnAccumulator::new();
        assert_eq!(acc.push(0.4, 30.0), None);
        assert_eq!(acc.push(-0.3, 30.0), None);
        assert!(acc.accumulated_radians() < 0.2);
    }

    #[test]
    fn smooth_turn_applies_deadzone_clamping_and_dt() {
        let speed = 120f32.to_radians();
        let dt = 0.5f32;
        assert_eq!(smooth_turn(0.0, 0.2, speed, dt), 0.0);
        assert_eq!(smooth_turn(0.2, 0.2, speed, dt), 0.0);
        assert_eq!(smooth_turn(-0.2, 0.2, speed, dt), 0.0);
        let full = smooth_turn(1.0, 0.2, speed, dt);
        assert_close(full, speed * dt, 1e-6, "full deflection");
        // Stick values beyond 1 are clamped, not multiplied past full speed.
        assert_close(
            smooth_turn(5.0, 0.2, speed, dt),
            full,
            1e-6,
            "clamped stick",
        );
        assert_close(
            smooth_turn(-5.0, 0.2, speed, dt),
            -full,
            1e-6,
            "negative clamp",
        );
        // Above deadzone, 0.6 of the remaining 0.8 travel is half speed.
        assert_close(
            smooth_turn(0.6, 0.2, speed, dt),
            full * 0.5,
            1e-6,
            "rescaled",
        );
        assert_close(
            smooth_turn(-0.6, 0.2, speed, dt),
            -full * 0.5,
            1e-6,
            "negative rescaled",
        );
        assert_eq!(smooth_turn(1.0, 0.2, speed, 0.0), 0.0);
        assert_eq!(smooth_turn(1.0, 0.2, speed, -1.0), 0.0);
        assert_eq!(smooth_turn(1.0, 0.2, -speed, dt), 0.0);
        assert_eq!(smooth_turn(1.0, 1.0, speed, dt), 0.0);
        assert_eq!(smooth_turn(f32::NAN, 0.2, speed, dt), 0.0);
        assert!(smooth_turn(1.0, 0.2, speed, dt).abs() <= speed * dt + 1e-6);
    }

    #[test]
    fn floor_offset_reaches_the_desired_eye_height() {
        assert_close(floor_offset(EYE_HEIGHT, 1.5), 0.12, 1e-6, "short player");
        assert_close(floor_offset(EYE_HEIGHT, 1.8), -0.18, 1e-6, "tall player");
        assert_eq!(floor_offset(EYE_HEIGHT, EYE_HEIGHT), 0.0);
        assert_eq!(floor_offset(f32::NAN, 1.6), 0.0);
        assert_eq!(floor_offset(1.62, f32::INFINITY), 0.0);
        let measured = 1.45;
        assert_close(
            measured + floor_offset(EYE_HEIGHT, measured),
            EYE_HEIGHT,
            1e-6,
            "calibrated",
        );
    }

    fn assert_finite_matrix(matrix: Mat4, what: &str) {
        for (index, value) in matrix.to_cols_array().iter().enumerate() {
            assert!(value.is_finite(), "{what}: element {index} = {value}");
        }
    }

    #[test]
    fn asymmetric_projection_handles_infinite_far_and_depth_overflow() {
        let fov = Fov::symmetric(70f32.to_radians(), 16.0 / 9.0);

        // far = infinity takes the t -> 0 limit and keeps every matrix entry finite.
        let reversed_inf = asymmetric_projection(fov, 0.05, f32::INFINITY);
        assert_finite_matrix(reversed_inf, "reversed infinite far");
        assert_close(
            ndc(reversed_inf, Vec3::new(0.0, 0.0, -0.05)).z,
            1.0,
            1e-5,
            "infinite far near depth",
        );
        assert_close(
            ndc(reversed_inf, Vec3::new(0.0, 0.0, -1.0e6)).z,
            0.0,
            1e-4,
            "infinite far far depth",
        );
        assert_close(reversed_inf.col(2).z, 0.0, 1e-6, "reversed infinite zz");
        assert_close(reversed_inf.col(3).z, 0.05, 1e-6, "reversed infinite wz");

        let standard_inf = asymmetric_projection_zero_to_one(fov, 0.05, f32::INFINITY);
        assert_finite_matrix(standard_inf, "standard infinite far");
        assert_close(
            ndc(standard_inf, Vec3::new(0.0, 0.0, -0.05)).z,
            0.0,
            1e-5,
            "standard infinite far near depth",
        );
        let mid = ndc(standard_inf, Vec3::new(0.0, 0.0, -10.0)).z;
        assert!(mid > 0.0 && mid < 1.0, "standard infinite mid depth: {mid}");
        let far = ndc(standard_inf, Vec3::new(0.0, 0.0, -1.0e6)).z;
        assert!(
            far > 0.99 && far <= 1.0 + 1e-5,
            "standard infinite far: {far}"
        );
        assert_close(standard_inf.col(2).z, -1.0, 1e-6, "standard infinite zz");
        assert_close(standard_inf.col(3).z, -0.05, 1e-6, "standard infinite wz");

        // near * far overflows f32::MAX, but the t = near / far form stays finite.
        let near = 1.0e20f32;
        let far = 1.0e30f32;
        assert_eq!(near * far, f32::INFINITY);
        let reversed_overflow = asymmetric_projection(fov, near, far);
        assert_finite_matrix(reversed_overflow, "reversed overflow range");
        assert_close(
            ndc(reversed_overflow, Vec3::new(0.0, 0.0, -near)).z,
            1.0,
            1e-4,
            "overflow reversed near",
        );
        assert_close(
            ndc(reversed_overflow, Vec3::new(0.0, 0.0, -far)).z,
            0.0,
            1e-4,
            "overflow reversed far",
        );

        let standard_overflow = asymmetric_projection_zero_to_one(fov, near, far);
        assert_finite_matrix(standard_overflow, "standard overflow range");
        assert_close(
            ndc(standard_overflow, Vec3::new(0.0, 0.0, -near)).z,
            0.0,
            1e-4,
            "overflow standard near",
        );
        assert_close(
            ndc(standard_overflow, Vec3::new(0.0, 0.0, -far)).z,
            1.0,
            1e-4,
            "overflow standard far",
        );
    }

    #[test]
    fn asymmetric_projection_rejects_invalid_inputs_with_finite_fallback() {
        let valid_fov = Fov::symmetric(70f32.to_radians(), 16.0 / 9.0);
        let invalid_fovs = [
            Fov {
                angle_left: 0.0,
                angle_right: 0.0,
                ..valid_fov
            },
            Fov {
                angle_left: 0.5,
                angle_right: 0.4,
                ..valid_fov
            },
            Fov {
                angle_up: -0.5,
                angle_down: 0.5,
                ..valid_fov
            },
            Fov {
                angle_up: f32::NAN,
                ..valid_fov
            },
            Fov {
                angle_left: f32::NEG_INFINITY,
                ..valid_fov
            },
            Fov {
                angle_right: f32::INFINITY,
                ..valid_fov
            },
        ];
        for fov in invalid_fovs {
            for matrix in [
                asymmetric_projection(fov, 0.1, 100.0),
                asymmetric_projection_zero_to_one(fov, 0.1, 100.0),
            ] {
                assert_eq!(matrix, Mat4::IDENTITY);
                assert_finite_matrix(matrix, "invalid fov fallback");
            }
        }
        let invalid_ranges = [
            (0.0f32, 100.0f32),
            (-0.1, 100.0),
            (f32::NAN, 100.0),
            (f32::INFINITY, f32::INFINITY),
            (0.1, 0.1),
            (0.1, 0.05),
            (0.1, f32::NEG_INFINITY),
            (0.1, f32::NAN),
            (f32::NAN, f32::INFINITY),
        ];
        for (near, far) in invalid_ranges {
            for matrix in [
                asymmetric_projection(valid_fov, near, far),
                asymmetric_projection_zero_to_one(valid_fov, near, far),
            ] {
                assert_eq!(matrix, Mat4::IDENTITY);
                assert_finite_matrix(matrix, "invalid range fallback");
            }
        }
    }

    #[test]
    fn poses_and_look_sanitize_non_finite_and_huge_values() {
        let huge = Quat::from_xyzw(1.0e20, 0.0, 0.0, 0.0);
        let pose = Pose::new(Vec3::new(1.0e20, f32::NAN, -1.0e20), huge);
        assert!(pose.position.is_finite());
        assert!(pose.position.x.abs() <= MAX_POSE_COORDINATE);
        assert_eq!(pose.position.x, MAX_POSE_COORDINATE);
        assert_eq!(pose.position.y, 0.0);
        assert_eq!(pose.position.z, -MAX_POSE_COORDINATE);
        assert_eq!(pose.orientation, Quat::IDENTITY);

        let from_xr = Pose::from_xr_quat_pos(
            [f32::INFINITY, 0.0, 0.0, 0.0],
            [0.0, 1.0e20, f32::NEG_INFINITY],
        );
        assert!(from_xr.position.is_finite());
        assert_eq!(from_xr.position.y, MAX_POSE_COORDINATE);
        assert_eq!(from_xr.position.z, 0.0);
        assert_eq!(from_xr.orientation, Quat::IDENTITY);

        // A giant quaternion must normalize to identity, never to a zero quaternion or NaN.
        let (xyzw, pos) =
            Pose::from_xr_quat_pos([1.0e20, 0.0, 0.0, 0.0], [1.0, 2.0, 3.0]).to_xr_quat_pos();
        assert!(xyzw.iter().all(|value| value.is_finite()));
        assert_eq!(xyzw, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(pos, [1.0, 2.0, 3.0]);
        assert!(Pose::new(Vec3::ZERO, huge).orientation.length_squared() == 1.0);

        // A finite non-unit quaternion still normalizes.
        let q = Quat::from_rotation_y(0.4);
        let normalized = Pose::new(Vec3::new(1.0, 2.0, 3.0), q * 2.0);
        assert!((normalized.orientation.length() - 1.0).abs() < 1e-5);

        // look_yaw_pitch sanitizes instead of returning NaN.
        let (yaw, pitch) = look_yaw_pitch(huge);
        assert!(yaw.is_finite() && pitch.is_finite());
        let (nan_yaw, nan_pitch) = look_yaw_pitch(Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0));
        assert!(nan_yaw.is_finite() && nan_pitch.is_finite());

        // Methods on a directly constructed invalid Pose stay finite too.
        let direct = Pose {
            position: Vec3::new(1.0e20, 0.0, 0.0),
            orientation: huge,
        };
        assert!(direct.transform_point(Vec3::ZERO).is_finite());
        assert!(direct.inverse().position.is_finite());
        assert!(direct.forward().is_finite());
    }

    #[test]
    fn look_yaw_pitch_clamps_pitch_at_gimbal_lock_without_yaw_jump() {
        let angle_diff = |a: f32, b: f32| (a - b + PI).rem_euclid(2.0 * PI) - PI;
        for yaw_deg in [-170.0f32, -90.0, -45.0, 0.0, 30.0, 90.0, 135.0, 170.0] {
            let yaw = yaw_deg.to_radians();
            let pitches = [
                90f32.to_radians(),
                -90f32.to_radians(),
                (90f32 - 0.001).to_radians(),
                -(90f32 - 0.001).to_radians(),
                80f32.to_radians(),
            ];
            for pitch in pitches {
                let (got_yaw, got_pitch) = look_yaw_pitch(yaw_pitch_quat(yaw, pitch));
                assert!(
                    got_pitch.abs() <= MAX_LOOK_PITCH + 1e-6,
                    "pitch not clamped: {got_pitch} for {pitch}"
                );
                if pitch.abs() >= 90f32.to_radians() - 1e-3 {
                    assert!(
                        (got_pitch.abs() - MAX_LOOK_PITCH).abs() < 1e-4,
                        "pole pitch {} for yaw {yaw_deg} pitch {pitch}",
                        got_pitch
                    );
                }
                assert!(
                    angle_diff(got_yaw, yaw).abs() < 1e-3,
                    "yaw jumped at {yaw_deg}°, pitch {pitch}: got {got_yaw}, expected {yaw}"
                );
            }
        }
    }

    #[test]
    fn snap_turn_accumulator_validates_steps_and_recovers_from_overflow() {
        let mut acc = SnapTurnAccumulator::new();
        assert_eq!(acc.push(0.2, 30.0), None);
        let before = acc.accumulated_radians();
        for bad_step in [0.0, -30.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(acc.push(0.5, bad_step), None, "step {bad_step}");
            assert_eq!(acc.accumulated_radians(), before, "step {bad_step}");
        }
        for bad_delta in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(acc.push(bad_delta, 30.0), None, "delta {bad_delta}");
            assert_eq!(acc.accumulated_radians(), before, "delta {bad_delta}");
        }

        // A finite accumulation that overflows resets to zero instead of sticking at infinity.
        let mut overflow = SnapTurnAccumulator::new();
        assert_eq!(overflow.push(5.0e36, f32::MAX), None);
        assert_eq!(overflow.accumulated_radians(), 5.0e36);
        assert_eq!(overflow.push(f32::MAX, f32::MAX), None);
        assert_eq!(overflow.accumulated_radians(), 0.0);
        let step = 30.0f32.to_radians();
        let emitted = overflow
            .push(0.6, 30.0)
            .expect("accumulator still works after overflow");
        assert_close(emitted, step, 1e-6, "snap after overflow");
    }
}
