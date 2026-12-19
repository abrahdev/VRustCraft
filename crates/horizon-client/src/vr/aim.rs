//! Pure VR controller aim rays relative to the player's eyes, and active-hand selection.
//!
//! OpenXR stage/local poses are right-handed with `+Y` up, `-Z` forward and one metre per
//! unit; game world space is right-handed with one block per metre and game yaw `0` facing
//! `+Z`. [`aim_from_poses`] composes the tracked head and controller aim poses with the
//! rig's `world_from_stage` rotation:
//!
//! * `offset = R · (aim.position - head.position)` — the controller aim origin relative to
//!   the player's eyes. The rig's translation cancels in the difference, so the ray does not
//!   depend on `VrRig::translation` or on where the world sits relative to the stage origin.
//! * `dir = normalize(R · (aim.orientation · -Z))` — the aim direction in world space, in
//!   the game's yaw/pitch convention (`aim`'s `-Z` is its forward axis).
//!
//! [`Game::aim`](crate::game::Game) adds `offset` to the player's eye position and uses `dir`
//! for every targeting path (blocks, fluids, entities, use and interaction rotation), keeping
//! the vanilla reach, pick and server rules intact.
//!
//! Hand selection follows the controller input: right trigger/grip aims with the right hand,
//! left trigger/grip with the left, otherwise the dominant hand; when the selected hand's aim
//! pose is invalid the result is `None`, which tells the caller to fall back to the head/gaze
//! ray (clearing `Game::set_vr_aim(None)`).

use glam::{DQuat, DVec3, Quat};
use horizon_xr::VrHand;
use horizon_xr::input::{VrButton, VrInputFrame};
use horizon_xr::math::Pose as XrPose;

use super::input::{HandPose, HandPoses, VrInputState};

/// Default dominant controller hand when no trigger or grip selects a hand.
pub const DEFAULT_DOMINANT_HAND: VrHand = VrHand::Right;
/// Default analog trigger/grip press threshold for selecting the aiming hand, matching
/// `InputConfig::trigger_threshold`.
pub const DEFAULT_AIM_HAND_THRESHOLD: f32 = 0.5;
/// Smallest squared quaternion length accepted as a finite, non-degenerate orientation.
const MIN_QUAT_LENGTH_SQUARED: f64 = 1.0e-12;
/// Smallest squared world-space aim vector length accepted as a direction.
const MIN_DIRECTION_LENGTH_SQUARED: f64 = 1.0e-12;

/// The controller aim ray in game-relative form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VrAim {
    /// Controller aim origin relative to the player's eyes, in world blocks/metres.
    pub offset: DVec3,
    /// Unit world-space aim direction (game yaw `0` along `+Z`, positive pitch looks down).
    pub dir: DVec3,
    /// The controller whose aim pose supplied this ray.
    pub hand: VrHand,
}

impl VrAim {
    /// The world-space aim origin for a player at `eye` (the eye position).
    pub fn origin(&self, eye: [f64; 3]) -> [f64; 3] {
        [
            eye[0] + self.offset.x,
            eye[1] + self.offset.y,
            eye[2] + self.offset.z,
        ]
    }

    /// The normalized world-space aim direction.
    pub fn direction(&self) -> [f64; 3] {
        self.dir.to_array()
    }
}

fn finite_vec3(v: DVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn finite_quat(q: DQuat) -> bool {
    q.x.is_finite() && q.y.is_finite() && q.z.is_finite() && q.w.is_finite()
}

/// Normalizes an f32 quaternion into f64, rejecting non-finite or degenerate input.
fn normalized_rotation(q: Quat) -> Option<DQuat> {
    if !q.is_finite() {
        return None;
    }
    let raw = DQuat::from_xyzw(
        f64::from(q.x),
        f64::from(q.y),
        f64::from(q.z),
        f64::from(q.w),
    );
    let length_squared = raw.x * raw.x + raw.y * raw.y + raw.z * raw.z + raw.w * raw.w;
    if !length_squared.is_finite() || length_squared <= MIN_QUAT_LENGTH_SQUARED {
        return None;
    }
    let inverse = 1.0 / length_squared.sqrt();
    let normalized = DQuat::from_xyzw(
        raw.x * inverse,
        raw.y * inverse,
        raw.z * inverse,
        raw.w * inverse,
    );
    finite_quat(normalized).then_some(normalized)
}

/// Whether a pose's position and orientation are finite and its orientation is non-degenerate.
fn pose_is_finite(position: glam::Vec3, orientation: Quat) -> bool {
    position.is_finite() && orientation.is_finite() && orientation.length_squared() > 1.0e-12
}

/// Builds the controller aim ray from the head pose (`stage_from_head`) and a controller's
/// `aim` pose (`stage_from_aim`) using only the world-from-stage rotation.
///
/// Returns `None` when either pose is invalid/non-finite, the aim pose is marked invalid, the
/// rotation is non-finite/degenerate, or the resulting offset/direction is non-finite or has no
/// usable direction. The returned direction is normalized and stored in f64; `offset` is a
/// pure rotation of the stage-space difference, so it never depends on the rig translation.
pub fn aim_from_poses(
    head: XrPose,
    aim: HandPose,
    world_from_stage_rotation: Quat,
    hand: VrHand,
) -> Option<VrAim> {
    if !aim.valid
        || !pose_is_finite(head.position, head.orientation)
        || !pose_is_finite(aim.position, aim.orientation)
    {
        return None;
    }
    let rotation = normalized_rotation(world_from_stage_rotation)?;
    // Validate the head orientation too; the ray offset uses only its position.
    normalized_rotation(head.orientation)?;
    let aim_rotation = normalized_rotation(aim.orientation)?;

    let head_position = DVec3::new(
        f64::from(head.position.x),
        f64::from(head.position.y),
        f64::from(head.position.z),
    );
    let aim_position = DVec3::new(
        f64::from(aim.position.x),
        f64::from(aim.position.y),
        f64::from(aim.position.z),
    );
    let offset = rotation * (aim_position - head_position);
    let forward = rotation * (aim_rotation * DVec3::new(0.0, 0.0, -1.0));
    let length_squared = forward.x * forward.x + forward.y * forward.y + forward.z * forward.z;
    if !finite_vec3(offset)
        || !finite_vec3(forward)
        || !length_squared.is_finite()
        || length_squared <= MIN_DIRECTION_LENGTH_SQUARED
    {
        return None;
    }
    let inverse = 1.0 / length_squared.sqrt();
    let dir = DVec3::new(
        forward.x * inverse,
        forward.y * inverse,
        forward.z * inverse,
    );
    if !finite_vec3(dir) {
        return None;
    }
    Some(VrAim { offset, dir, hand })
}

fn sanitize_hand_threshold(threshold: f32) -> f32 {
    if threshold.is_finite() {
        threshold.clamp(0.01, 1.0)
    } else {
        DEFAULT_AIM_HAND_THRESHOLD
    }
}

fn control_down(
    frame: &VrInputFrame,
    hand: VrHand,
    button: VrButton,
    value: f32,
    threshold: f32,
) -> bool {
    frame.is_pressed(hand, button) || value >= threshold
}

fn hand_is_active(frame: &VrInputFrame, hand: VrHand, threshold: f32) -> bool {
    // `trigger`/`grip` clamp non-finite and out-of-range readings to 0..=1.
    control_down(
        frame,
        hand,
        VrButton::Trigger,
        frame.trigger(hand),
        threshold,
    ) || control_down(frame, hand, VrButton::Grip, frame.grip(hand), threshold)
}

/// The hand selected by the frame's controls, before checking pose validity:
/// right trigger/grip selects [`VrHand::Right`], else left trigger/grip selects
/// [`VrHand::Left`], else `dominant`. Right takes priority when both hands' controls are down.
pub fn hand_from_input(frame: &VrInputFrame, dominant: VrHand, threshold: f32) -> VrHand {
    let threshold = sanitize_hand_threshold(threshold);
    if hand_is_active(frame, VrHand::Right, threshold) {
        VrHand::Right
    } else if hand_is_active(frame, VrHand::Left, threshold) {
        VrHand::Left
    } else {
        dominant
    }
}

/// Selects the controller hand whose aim pose should steer the game this frame.
///
/// The control-selected hand from [`hand_from_input`] is returned only when its aim pose is
/// valid; otherwise `None` tells the caller to fall back to the head/gaze ray (`set_vr_aim(None)`).
pub fn active_hand(
    frame: &VrInputFrame,
    poses: &HandPoses,
    dominant: VrHand,
    threshold: f32,
) -> Option<VrHand> {
    let hand = hand_from_input(frame, dominant, threshold);
    let pose = poses.aim(hand);
    (pose.valid && pose_is_finite(pose.position, pose.orientation)).then_some(hand)
}

/// [`active_hand`] for a mapped [`VrInputState`], using its latest raw frame.
pub fn active_hand_from_state(
    input: &VrInputState,
    poses: &HandPoses,
    dominant: VrHand,
    threshold: f32,
) -> Option<VrHand> {
    active_hand(input.frame(), poses, dominant, threshold)
}

/// Builds the active hand's aim ray for one raw [`VrInputFrame`].
///
/// Returns `None` when the selected hand has no valid aim pose, so the caller should clear
/// the game aim (`Game::set_vr_aim(None)`) to use the head/gaze ray.
pub fn aim_from_frame(
    head: XrPose,
    poses: &HandPoses,
    frame: &VrInputFrame,
    world_from_stage_rotation: Quat,
    dominant: VrHand,
    threshold: f32,
) -> Option<VrAim> {
    let hand = active_hand(frame, poses, dominant, threshold)?;
    aim_from_poses(head, poses.aim(hand), world_from_stage_rotation, hand)
}

/// Builds the active hand's aim ray for a mapped [`VrInputState`].
pub fn aim_from_state(
    head: XrPose,
    poses: &HandPoses,
    input: &VrInputState,
    world_from_stage_rotation: Quat,
    dominant: VrHand,
    threshold: f32,
) -> Option<VrAim> {
    aim_from_frame(
        head,
        poses,
        input.frame(),
        world_from_stage_rotation,
        dominant,
        threshold,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec3, vec3};
    use horizon_xr::input::InputConfig;

    fn assert_close(a: f64, b: f64, eps: f64, what: &str) {
        assert!((a - b).abs() <= eps, "{what}: {a} != {b}");
    }

    fn assert_vec_close(a: DVec3, b: DVec3, eps: f64, what: &str) {
        assert!((a - b).length() <= eps, "{what}: {a:?} != {b:?}");
    }

    fn valid_poses() -> HandPoses {
        HandPoses {
            aim: [
                HandPose::new(Vec3::new(-0.2, 1.1, -0.3), Quat::IDENTITY),
                HandPose::new(Vec3::new(0.2, 1.1, -0.3), Quat::IDENTITY),
            ],
            grip: [
                HandPose::new(Vec3::new(-0.2, 1.0, -0.2), Quat::IDENTITY),
                HandPose::new(Vec3::new(0.2, 1.0, -0.2), Quat::IDENTITY),
            ],
        }
    }

    #[test]
    fn aim_from_poses_rotates_offset_and_direction_without_rig_translation() {
        let head = XrPose::new(vec3(0.0, 1.6, 0.0), Quat::IDENTITY);
        let hand_rotation = Quat::from_rotation_x(0.4);
        let aim = HandPose::new(vec3(0.5, 1.2, -0.7), hand_rotation);

        // Identity rig yaw 0 maps stage -Z (forward) to world +Z and stage +X to world -X.
        let world_rotation = Quat::from_rotation_y(std::f32::consts::PI);
        let aim = aim_from_poses(head, aim, world_rotation, VrHand::Right).expect("valid aim");
        assert_eq!(aim.hand, VrHand::Right);

        // R == rotation_y(pi): (x, y, z) -> (-x, y, -z).
        let expected_offset = DVec3::new(-0.5, -0.4, 0.7);
        assert_vec_close(aim.offset, expected_offset, 1e-6, "offset");
        // Stage forward -Z rotated by hand_rotation (angle 0.4 about +X):
        // (0, sin(0.4), -cos(0.4)); then R_y(pi) maps it to (0, sin(0.4), cos(0.4)).
        let expected_dir = DVec3::new(0.0, 0.4_f64.sin(), 0.4_f64.cos());
        assert_vec_close(aim.dir, expected_dir, 1e-6, "dir");
        assert_close(aim.dir.length(), 1.0, 1e-6, "unit direction");

        // The offset is eye-relative and adds to the eye in game space.
        let eye = [10.5, 64.62, -3.25];
        let origin = aim.origin(eye);
        for (got, expected) in origin
            .into_iter()
            .zip([eye[0] - 0.5, eye[1] - 0.4, eye[2] + 0.7])
        {
            assert_close(got, expected, 1e-6, "origin");
        }
        assert_eq!(aim.direction(), aim.dir.to_array());

        // Yaw 90 (rig rotation_y(pi/2)) turns the forward ray toward world -X.
        let yaw_90 = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let turned = aim_from_poses(
            head,
            HandPose::new(Vec3::ZERO, Quat::IDENTITY),
            yaw_90,
            VrHand::Left,
        )
        .unwrap();
        assert_eq!(turned.hand, VrHand::Left);
        assert_vec_close(turned.dir, DVec3::new(-1.0, 0.0, 0.0), 1e-6, "yaw 90 dir");

        // The result depends only on the rotation: changing the world translation does not
        // enter the API or alter either value.
        let again = aim_from_poses(
            head,
            HandPose::new(vec3(0.5, 1.2, -0.7), hand_rotation),
            world_rotation,
            VrHand::Right,
        )
        .unwrap();
        assert_eq!(again, aim);
    }

    #[test]
    fn aim_from_poses_rejects_invalid_or_degenerate_inputs() {
        let head = XrPose::new(vec3(0.0, 1.6, 0.0), Quat::IDENTITY);
        let good_aim = HandPose::new(vec3(0.2, 1.1, -0.3), Quat::IDENTITY);
        let rotation = Quat::from_rotation_y(0.3);

        assert!(!HandPose::INVALID.valid);
        assert!(aim_from_poses(head, HandPose::INVALID, rotation, VrHand::Right).is_none());

        // Invalid pose flag even with finite values.
        let flagged = HandPose {
            valid: false,
            ..good_aim
        };
        assert!(aim_from_poses(head, flagged, rotation, VrHand::Right).is_none());

        // Non-finite head position/orientation or hand position/orientation.
        let bad_head = XrPose {
            position: Vec3::splat(f32::NAN),
            orientation: Quat::IDENTITY,
        };
        assert!(aim_from_poses(bad_head, good_aim, rotation, VrHand::Right).is_none());
        let bad_head_q = XrPose {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        };
        assert!(aim_from_poses(bad_head_q, good_aim, rotation, VrHand::Right).is_none());
        let bad_aim_pos = HandPose {
            position: Vec3::splat(f32::INFINITY),
            orientation: Quat::IDENTITY,
            valid: true,
        };
        assert!(aim_from_poses(head, bad_aim_pos, rotation, VrHand::Right).is_none());
        let bad_aim_q = HandPose {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            valid: true,
        };
        assert!(aim_from_poses(head, bad_aim_q, rotation, VrHand::Right).is_none());
        let nan_aim_q = HandPose {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
            valid: true,
        };
        assert!(aim_from_poses(head, nan_aim_q, rotation, VrHand::Right).is_none());

        // Bad world-from-stage rotations.
        assert!(
            aim_from_poses(
                head,
                good_aim,
                Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                VrHand::Right
            )
            .is_none()
        );
        assert!(
            aim_from_poses(
                head,
                good_aim,
                Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
                VrHand::Right
            )
            .is_none()
        );
        assert!(
            aim_from_poses(
                head,
                good_aim,
                Quat::from_xyzw(f32::INFINITY, 0.0, 0.0, 1.0),
                VrHand::Right
            )
            .is_none()
        );

        // A degenerate direct aim pose has no valid orientation even if marked valid by hand.
        let degenerate = HandPose {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            valid: true,
        };
        assert!(aim_from_poses(head, degenerate, rotation, VrHand::Left).is_none());
    }

    #[test]
    fn hand_selection_uses_controllers_then_dominant_hand_and_requires_valid_pose() {
        let poses = valid_poses();
        let empty = VrInputFrame::default();
        let threshold = DEFAULT_AIM_HAND_THRESHOLD;

        // No trigger/grip: dominant hand.
        assert_eq!(
            hand_from_input(&empty, VrHand::Right, threshold),
            VrHand::Right
        );
        assert_eq!(
            hand_from_input(&empty, VrHand::Left, threshold),
            VrHand::Left
        );
        assert_eq!(
            active_hand(&empty, &poses, VrHand::Right, threshold),
            Some(VrHand::Right)
        );

        // Right trigger, grip and digital Trigger/Grip bits select the right hand.
        for frame in [
            VrInputFrame {
                right_trigger: 0.8,
                ..Default::default()
            },
            VrInputFrame {
                right_grip: 0.8,
                ..Default::default()
            },
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::Trigger),
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::Grip),
        ] {
            assert_eq!(
                hand_from_input(&frame, VrHand::Left, threshold),
                VrHand::Right
            );
            assert_eq!(
                active_hand(&frame, &poses, VrHand::Left, threshold),
                Some(VrHand::Right)
            );
        }
        // Left trigger, grip and digital bits select the left hand.
        for frame in [
            VrInputFrame {
                left_trigger: 0.8,
                ..Default::default()
            },
            VrInputFrame {
                left_grip: 0.8,
                ..Default::default()
            },
            VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Trigger),
            VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Grip),
        ] {
            assert_eq!(
                hand_from_input(&frame, VrHand::Right, threshold),
                VrHand::Left
            );
            assert_eq!(
                active_hand(&frame, &poses, VrHand::Right, threshold),
                Some(VrHand::Left)
            );
        }

        // Both hands down: right wins (listed priority), and below-threshold/NaN readings do
        // not select a hand.
        let both = VrInputFrame {
            left_trigger: 1.0,
            left_grip: 1.0,
            right_trigger: 1.0,
            right_grip: 1.0,
            ..Default::default()
        };
        assert_eq!(
            hand_from_input(&both, VrHand::Left, threshold),
            VrHand::Right
        );
        let weak = VrInputFrame {
            right_trigger: 0.3,
            left_grip: 0.2,
            ..Default::default()
        };
        assert_eq!(
            hand_from_input(&weak, VrHand::Left, threshold),
            VrHand::Left
        );
        let custom = VrInputFrame {
            right_trigger: 0.3,
            ..Default::default()
        };
        assert_eq!(
            hand_from_input(&custom, VrHand::Left, threshold),
            VrHand::Left
        );
        assert_eq!(hand_from_input(&custom, VrHand::Left, 0.25), VrHand::Right);
        let nan = VrInputFrame {
            right_trigger: f32::NAN,
            left_grip: f32::INFINITY,
            ..Default::default()
        };
        assert_eq!(hand_from_input(&nan, VrHand::Left, threshold), VrHand::Left);
        // A non-finite threshold falls back to the default instead of accepting everything.
        assert_eq!(
            hand_from_input(&VrInputFrame::default(), VrHand::Right, f32::NAN),
            VrHand::Right
        );

        // Invalid selected pose: no hand aim, caller falls back to the head ray. A valid other
        // hand does not override an explicitly selected invalid hand.
        let mut one_invalid = poses;
        one_invalid.aim[VrHand::Right.index()] = HandPose::INVALID;
        assert_eq!(
            active_hand(&empty, &one_invalid, VrHand::Right, threshold),
            None
        );
        assert_eq!(
            hand_from_input(&empty, VrHand::Right, threshold),
            VrHand::Right
        );
        let right_trigger = VrInputFrame {
            right_trigger: 1.0,
            ..Default::default()
        };
        assert_eq!(
            active_hand(&right_trigger, &one_invalid, VrHand::Left, threshold),
            None
        );
        let left_trigger = VrInputFrame {
            left_trigger: 1.0,
            ..Default::default()
        };
        assert_eq!(
            active_hand(&left_trigger, &one_invalid, VrHand::Right, threshold),
            Some(VrHand::Left)
        );
        assert_eq!(
            active_hand(&empty, &HandPoses::EMPTY, VrHand::Right, threshold),
            None
        );

        // VrInputState helper uses the mapped frame.
        let config = InputConfig::default();
        let mut state = VrInputState::new();
        state.update(
            &config,
            VrInputFrame {
                left_trigger: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(
            active_hand_from_state(&state, &poses, VrHand::Right, threshold),
            Some(VrHand::Left)
        );
    }

    #[test]
    fn aim_from_frame_and_state_pick_active_hand_and_fall_back_to_none() {
        let head = XrPose::new(vec3(0.0, 1.6, 0.0), Quat::IDENTITY);
        let mut poses = valid_poses();
        // Distinct aim orientations: right looks along stage -Z, left along stage -X.
        poses.aim[VrHand::Right.index()] = HandPose::new(Vec3::new(0.2, 1.1, -0.3), Quat::IDENTITY);
        poses.aim[VrHand::Left.index()] = HandPose::new(
            Vec3::new(-0.2, 1.1, -0.3),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        let rotation = Quat::from_rotation_y(std::f32::consts::PI);
        let threshold = DEFAULT_AIM_HAND_THRESHOLD;

        let right = aim_from_frame(
            head,
            &poses,
            &VrInputFrame {
                right_trigger: 1.0,
                ..Default::default()
            },
            rotation,
            VrHand::Left,
            threshold,
        )
        .expect("right aim");
        assert_eq!(right.hand, VrHand::Right);
        assert_vec_close(right.dir, DVec3::new(0.0, 0.0, 1.0), 1e-6, "right aim dir");
        assert_vec_close(
            right.offset,
            DVec3::new(-0.2, -0.5, 0.3),
            1e-6,
            "right offset",
        );

        let left = aim_from_frame(
            head,
            &poses,
            &VrInputFrame {
                left_grip: 1.0,
                ..Default::default()
            },
            rotation,
            VrHand::Right,
            threshold,
        )
        .expect("left aim");
        assert_eq!(left.hand, VrHand::Left);
        assert_vec_close(left.dir, DVec3::new(1.0, 0.0, 0.0), 1e-6, "left aim dir");
        assert_vec_close(left.offset, DVec3::new(0.2, -0.5, 0.3), 1e-6, "left offset");

        // No control: dominant hand.
        let dominant = aim_from_frame(
            head,
            &poses,
            &VrInputFrame::default(),
            rotation,
            VrHand::Left,
            threshold,
        )
        .unwrap();
        assert_eq!(dominant.hand, VrHand::Left);

        // Invalid selected pose falls back to None (head ray), not the other hand.
        poses.aim[VrHand::Right.index()] = HandPose::INVALID;
        assert!(
            aim_from_frame(
                head,
                &poses,
                &VrInputFrame {
                    right_trigger: 1.0,
                    ..Default::default()
                },
                rotation,
                VrHand::Right,
                threshold,
            )
            .is_none()
        );
        assert_eq!(
            aim_from_frame(
                head,
                &poses,
                &VrInputFrame::default(),
                rotation,
                VrHand::Left,
                threshold,
            )
            .map(|a| a.hand),
            Some(VrHand::Left)
        );

        // State helper returns the same aim as its raw frame.
        let config = InputConfig::default();
        let mut state = VrInputState::new();
        let frame = VrInputFrame {
            left_trigger: 1.0,
            ..Default::default()
        };
        state.update(&config, frame.clone());
        assert_eq!(
            aim_from_state(head, &poses, &state, rotation, VrHand::Right, threshold),
            aim_from_frame(head, &poses, &frame, rotation, VrHand::Right, threshold)
        );
    }
}
