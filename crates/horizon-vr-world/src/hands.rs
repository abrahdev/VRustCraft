//! Hand/controller pose tracking, two-bone arm IK and two-handed grip helpers.
//!
//! Poses follow the same OpenXR convention as `horizon-xr`: `-Z` is forward, `+Y` up and
//! `+X` right, with one block equal to one metre. The arm solver is a closed-form
//! two-bone solve: it keeps the configured segment lengths, clamps unreachable targets
//! along the target direction and bends the elbow toward the configured pole hint.

use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Largest absolute pose coordinate accepted (mirrors `horizon_xr::math`).
pub const MAX_POSE_COORDINATE: f32 = 1.0e6;
/// Hand separation at or below which [`two_hand_grip`] reports no valid grip.
pub const MIN_TWO_HAND_DISTANCE: f32 = 1.0e-4;

/// Default shoulder-to-elbow length in metres.
pub const DEFAULT_UPPER_ARM_LENGTH: f32 = 0.30;
/// Default elbow-to-hand length in metres.
pub const DEFAULT_LOWER_ARM_LENGTH: f32 = 0.28;

const MIN_ARM_LENGTH: f32 = 0.01;
const MAX_ARM_LENGTH: f32 = 100.0;
const REACH_EPSILON: f32 = 1.0e-4;
/// Minimum perpendicular residual relative to the hint's largest component.
const PERPENDICULAR_RELATIVE_EPSILON: f32 = 1.0e-5;

/// Left or right hand/controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandSide {
    Left,
    Right,
}

impl HandSide {
    pub const ALL: [HandSide; 2] = [HandSide::Left, HandSide::Right];

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A hand/controller pose in world space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HandPose {
    pub position: Vec3,
    pub orientation: Quat,
}

impl HandPose {
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
    };

    /// Builds a pose with a finite, bounded position and a unit orientation.
    ///
    /// Non-finite coordinates become 0, coordinates outside
    /// `±`[`MAX_POSE_COORDINATE`] are clamped and degenerate/non-finite quaternions
    /// fall back to identity.
    pub fn new(position: Vec3, orientation: Quat) -> Self {
        Self {
            position: sanitize_vec3(position),
            orientation: sanitize_orientation(orientation),
        }
    }

    /// Builds a pose from an OpenXR `(x, y, z, w)` quaternion and `(x, y, z)` position.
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

    /// The pose in OpenXR `(x, y, z, w)` quaternion and `(x, y, z)` position form.
    pub fn to_xr_quat_pos(self) -> ([f32; 4], [f32; 3]) {
        let orientation = sanitize_orientation(self.orientation);
        (
            [orientation.x, orientation.y, orientation.z, orientation.w],
            sanitize_vec3(self.position).to_array(),
        )
    }

    /// Forward (`-Z`) direction in world space.
    pub fn forward(self) -> Vec3 {
        sanitize_orientation(self.orientation) * Vec3::NEG_Z
    }

    /// Up (`+Y`) direction in world space.
    pub fn up(self) -> Vec3 {
        sanitize_orientation(self.orientation) * Vec3::Y
    }

    /// Right (`+X`) direction in world space.
    pub fn right(self) -> Vec3 {
        sanitize_orientation(self.orientation) * Vec3::X
    }
}

/// Configurable arm lengths and elbow pole hint.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArmConfig {
    /// Shoulder-to-elbow length in metres.
    pub upper_length: f32,
    /// Elbow-to-hand length in metres.
    pub lower_length: f32,
    /// Direction the elbow bends toward (projected perpendicular to the shoulder-hand line).
    pub pole_hint: Vec3,
}

impl Default for ArmConfig {
    fn default() -> Self {
        Self {
            upper_length: DEFAULT_UPPER_ARM_LENGTH,
            lower_length: DEFAULT_LOWER_ARM_LENGTH,
            pole_hint: Vec3::new(0.0, -1.0, 0.0),
        }
    }
}

impl ArmConfig {
    /// Clamps lengths into `0.01..=100` (invalid values use defaults) and sanitizes the
    /// pole hint.
    pub fn sanitize(&mut self) {
        self.upper_length = sanitize_arm_length(self.upper_length, DEFAULT_UPPER_ARM_LENGTH);
        self.lower_length = sanitize_arm_length(self.lower_length, DEFAULT_LOWER_ARM_LENGTH);
        self.pole_hint = sanitize_vec3(self.pole_hint);
    }

    /// Sanitized copy of this configuration.
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    /// Solves the arm for a world-space `shoulder` and desired `hand` target.
    pub fn solve(&self, shoulder: Vec3, target: Vec3) -> ArmPose {
        let config = self.sanitized();
        solve_two_bone(
            shoulder,
            target,
            config.upper_length,
            config.lower_length,
            config.pole_hint,
        )
    }
}

/// Solved arm chain: shoulder, elbow and hand in world space plus whether the target was
/// reachable without clamping.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmPose {
    pub shoulder: Vec3,
    pub elbow: Vec3,
    pub hand: Vec3,
    pub reached: bool,
}

/// Closed-form two-bone IK.
///
/// The arm chain keeps `|elbow - shoulder| == upper_length` and
/// `|hand - elbow| == lower_length`. If `target` is farther than
/// `upper_length + lower_length`, `hand` stops at full extension along the normalized
/// shoulder-to-target direction. If `target` is closer than
/// `|upper_length - lower_length|`, `hand` is pushed out to that minimum distance along
/// the same direction. In both cases [`ArmPose::reached`] is false. The elbow bends
/// toward `pole_hint` projected perpendicular to the shoulder-hand line; if that hint is
/// degenerate, a deterministic perpendicular axis is chosen.
///
/// Invalid lengths fall back to [`ArmConfig`] defaults, invalid coordinates become 0 and
/// coordinates are bounded like [`HandPose::new`], so the result is always finite.
pub fn solve_two_bone(
    shoulder: Vec3,
    target: Vec3,
    upper_length: f32,
    lower_length: f32,
    pole_hint: Vec3,
) -> ArmPose {
    let shoulder = sanitize_vec3(shoulder);
    let target = sanitize_vec3(target);
    let upper = sanitize_arm_length(upper_length, DEFAULT_UPPER_ARM_LENGTH);
    let lower = sanitize_arm_length(lower_length, DEFAULT_LOWER_ARM_LENGTH);
    let pole = sanitize_vec3(pole_hint);

    let offset = target - shoulder;
    let raw_distance = offset.length();
    let max_reach = upper + lower;
    let min_reach = (upper - lower).abs();

    let (direction, distance) = if raw_distance.is_finite() && raw_distance > 1.0e-6 {
        match normalize_finite(offset) {
            Some(direction) => (direction, raw_distance.clamp(min_reach, max_reach)),
            None => (Vec3::Z, min_reach.min(max_reach)),
        }
    } else {
        (Vec3::Z, min_reach.min(max_reach))
    };

    let hand = shoulder + direction * distance;
    let along = if distance > 1.0e-6 {
        (upper * upper - lower * lower + distance * distance) / (2.0 * distance)
    } else {
        0.0
    };
    let bend_height = (upper * upper - along * along).max(0.0).sqrt();
    let bend = pole_perpendicular(direction, pole);
    let elbow = shoulder + direction * along + bend * bend_height;
    let reached = raw_distance.is_finite()
        && raw_distance >= min_reach - REACH_EPSILON
        && raw_distance <= max_reach + REACH_EPSILON;

    ArmPose {
        shoulder,
        elbow,
        hand,
        reached,
    }
}

/// Tracks left/right hand poses and solves their arm chains.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandTracker {
    config: ArmConfig,
    shoulders: [Vec3; 2],
    hands: [Option<HandPose>; 2],
    arms: [Option<ArmPose>; 2],
}

impl Default for HandTracker {
    fn default() -> Self {
        Self::new(ArmConfig::default())
    }
}

impl HandTracker {
    /// Creates a tracker with both shoulders at the world origin until set.
    pub fn new(config: ArmConfig) -> Self {
        Self {
            config: config.sanitized(),
            shoulders: [Vec3::ZERO; 2],
            hands: [None; 2],
            arms: [None; 2],
        }
    }

    /// Creates a tracker with explicit left and right shoulder positions.
    pub fn with_shoulders(config: ArmConfig, left_shoulder: Vec3, right_shoulder: Vec3) -> Self {
        let mut tracker = Self::new(config);
        tracker.shoulders[HandSide::Left.index()] = sanitize_vec3(left_shoulder);
        tracker.shoulders[HandSide::Right.index()] = sanitize_vec3(right_shoulder);
        tracker
    }

    pub fn config(&self) -> ArmConfig {
        self.config
    }

    /// Replaces the arm configuration and recomputes tracked arms.
    pub fn set_config(&mut self, config: ArmConfig) {
        self.config = config.sanitized();
        self.recompute_all();
    }

    pub fn shoulder(&self, side: HandSide) -> Vec3 {
        self.shoulders[side.index()]
    }

    /// Moves a shoulder and recomputes that side's arm if the hand is tracked.
    pub fn set_shoulder(&mut self, side: HandSide, shoulder: Vec3) {
        self.shoulders[side.index()] = sanitize_vec3(shoulder);
        self.recompute(side);
    }

    /// Stores a new hand pose and solves its arm chain.
    pub fn update_hand(&mut self, side: HandSide, pose: HandPose) {
        let sanitized = HandPose::new(pose.position, pose.orientation);
        let index = side.index();
        self.hands[index] = Some(sanitized);
        self.arms[index] = Some(self.config.solve(self.shoulders[index], sanitized.position));
    }

    /// Marks a hand as no longer tracked and clears its arm.
    pub fn clear_hand(&mut self, side: HandSide) {
        let index = side.index();
        self.hands[index] = None;
        self.arms[index] = None;
    }

    /// Clears both tracked hands and arms (configuration and shoulders are kept).
    pub fn clear(&mut self) {
        self.hands = [None; 2];
        self.arms = [None; 2];
    }

    pub fn hand(&self, side: HandSide) -> Option<HandPose> {
        self.hands[side.index()]
    }

    pub fn arm(&self, side: HandSide) -> Option<ArmPose> {
        self.arms[side.index()]
    }

    pub fn hands(&self) -> [Option<HandPose>; 2] {
        self.hands
    }

    pub fn arms(&self) -> [Option<ArmPose>; 2] {
        self.arms
    }

    /// Two-handed grip state when both hands are tracked.
    pub fn two_hand_grip(&self) -> Option<TwoHandGrip> {
        let left = self.hands[HandSide::Left.index()]?;
        let right = self.hands[HandSide::Right.index()]?;
        two_hand_grip(&left, &right)
    }

    /// Distance between the tracked hands when both are present.
    pub fn two_hand_distance(&self) -> Option<f32> {
        let left = self.hands[HandSide::Left.index()]?;
        let right = self.hands[HandSide::Right.index()]?;
        Some(two_hand_distance(&left, &right))
    }

    fn recompute(&mut self, side: HandSide) {
        let index = side.index();
        self.arms[index] =
            self.hands[index].map(|pose| self.config.solve(self.shoulders[index], pose.position));
    }

    fn recompute_all(&mut self) {
        for side in HandSide::ALL {
            self.recompute(side);
        }
    }
}

/// Result of [`two_hand_grip`]: midpoint, hand separation, left-to-right axis and a
/// world orientation whose local `-Z` points along the axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwoHandGrip {
    pub midpoint: Vec3,
    pub distance: f32,
    /// Unit vector from the left hand toward the right hand.
    pub axis: Vec3,
    /// Unit orientation mapping local `-Z` to [`TwoHandGrip::axis`] and local `+Y` as
    /// close as possible to the average of both hands' up vectors.
    pub orientation: Quat,
}

/// Euclidean distance between the two hand positions.
pub fn two_hand_distance(left: &HandPose, right: &HandPose) -> f32 {
    let left = sanitize_vec3(left.position);
    let right = sanitize_vec3(right.position);
    (right - left).length()
}

/// Midpoint between the two hand positions.
pub fn two_hand_midpoint(left: &HandPose, right: &HandPose) -> Vec3 {
    let left = sanitize_vec3(left.position);
    let right = sanitize_vec3(right.position);
    (left + right) * 0.5
}

/// Two-handed grip state, or `None` when the hands coincide (separation at or below
/// [`MIN_TWO_HAND_DISTANCE`]) or inputs are unusable.
///
/// The grip orientation's local `-Z` (forward) is the unit vector from the left hand to
/// the right hand. Its local `+Y` aligns with the average of both hands' up vectors
/// projected perpendicular to the axis; if that average is zero or parallel to the axis,
/// a deterministic perpendicular fallback axis is used so the quaternion is always finite
/// and unit length.
pub fn two_hand_grip(left: &HandPose, right: &HandPose) -> Option<TwoHandGrip> {
    let left_position = sanitize_vec3(left.position);
    let right_position = sanitize_vec3(right.position);
    let delta = right_position - left_position;
    let distance = delta.length();
    if !distance.is_finite() || distance <= MIN_TWO_HAND_DISTANCE {
        return None;
    }
    let axis = normalize_finite(delta)?;
    let midpoint = (left_position + right_position) * 0.5;
    let average_up = sanitize_orientation(left.orientation) * Vec3::Y
        + sanitize_orientation(right.orientation) * Vec3::Y;
    let up = perpendicular_unit(axis, average_up)
        .or_else(|| perpendicular_unit(axis, Vec3::Y))
        .or_else(|| perpendicular_unit(axis, Vec3::Z))
        .or_else(|| perpendicular_unit(axis, Vec3::X))?;
    let right_axis = normalize_finite(axis.cross(up))?;
    let up = normalize_finite(right_axis.cross(axis))?;
    let back = -axis;
    let basis = Mat3::from_cols(right_axis, up, back);
    let orientation = Quat::from_mat3(&basis);
    if !orientation.is_finite() {
        return None;
    }
    let orientation = sanitize_orientation(orientation);
    Some(TwoHandGrip {
        midpoint,
        distance,
        axis,
        orientation,
    })
}

/// The grip orientation for two hand poses, when [`two_hand_grip`] returns a valid grip.
pub fn two_hand_orientation(left: &HandPose, right: &HandPose) -> Option<Quat> {
    two_hand_grip(left, right).map(|grip| grip.orientation)
}

fn solve_perpendicular(axis: Vec3, hint: Vec3) -> Option<Vec3> {
    perpendicular_unit(axis, hint)
        .or_else(|| perpendicular_unit(axis, Vec3::Y))
        .or_else(|| perpendicular_unit(axis, Vec3::Z))
        .or_else(|| perpendicular_unit(axis, Vec3::X))
}

fn pole_perpendicular(direction: Vec3, pole: Vec3) -> Vec3 {
    solve_perpendicular(direction, pole).unwrap_or(Vec3::X)
}

fn perpendicular_unit(axis: Vec3, hint: Vec3) -> Option<Vec3> {
    if !axis.is_finite() || !hint.is_finite() {
        return None;
    }
    let hint_scale = hint.x.abs().max(hint.y.abs()).max(hint.z.abs());
    if hint_scale <= 0.0 {
        return None;
    }
    let projected = hint - axis * hint.dot(axis);
    let projected_scale = projected
        .x
        .abs()
        .max(projected.y.abs())
        .max(projected.z.abs());
    if !projected_scale.is_finite()
        || projected_scale <= hint_scale * PERPENDICULAR_RELATIVE_EPSILON
    {
        return None;
    }
    normalize_finite(projected)
}

fn sanitize_arm_length(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.clamp(MIN_ARM_LENGTH, MAX_ARM_LENGTH)
    } else {
        default
    }
}

fn sanitize_coordinate(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-MAX_POSE_COORDINATE, MAX_POSE_COORDINATE)
    } else {
        0.0
    }
}

fn sanitize_vec3(value: Vec3) -> Vec3 {
    Vec3::new(
        sanitize_coordinate(value.x),
        sanitize_coordinate(value.y),
        sanitize_coordinate(value.z),
    )
}

fn sanitize_orientation(orientation: Quat) -> Quat {
    if !orientation.is_finite() {
        return Quat::IDENTITY;
    }
    let max = orientation
        .x
        .abs()
        .max(orientation.y.abs())
        .max(orientation.z.abs())
        .max(orientation.w.abs());
    if max > 0.0 {
        let scaled = Quat::from_xyzw(
            orientation.x / max,
            orientation.y / max,
            orientation.z / max,
            orientation.w / max,
        );
        let length_squared = scaled.length_squared();
        if length_squared.is_finite() && length_squared > 0.0 {
            let normalized = scaled / length_squared.sqrt();
            if normalized.is_finite() {
                return normalized;
            }
        }
    }
    Quat::IDENTITY
}

fn normalize_finite(vector: Vec3) -> Option<Vec3> {
    if !vector.is_finite() {
        return None;
    }
    let length_squared = vector.length_squared();
    if length_squared.is_finite() && length_squared > 1.0e-12 {
        let normalized = vector / length_squared.sqrt();
        if normalized.is_finite() {
            return Some(normalized);
        }
    }
    let max = vector.x.abs().max(vector.y.abs()).max(vector.z.abs());
    if max.is_finite() && max > 0.0 {
        let scaled = vector / max;
        let length = scaled.length();
        if length.is_finite() && length > 0.0 {
            let normalized = scaled / length;
            if normalized.is_finite() {
                return Some(normalized);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32, what: &str) {
        assert!((a - b).abs() <= eps, "{what}: {a} != {b} (eps {eps})");
    }

    fn assert_vec_close(a: Vec3, b: Vec3, eps: f32, what: &str) {
        assert!(
            vec_distance(a, b) <= eps,
            "{what}: {a:?} != {b:?} (eps {eps})"
        );
    }

    fn vec_distance(a: Vec3, b: Vec3) -> f32 {
        (a - b).length()
    }

    #[test]
    fn two_bone_arm_uses_configured_lengths_and_bends_toward_pole() {
        let shoulder = Vec3::new(0.0, 1.5, 0.0);
        let target = Vec3::new(0.4, 1.2, 0.3);
        let upper = 0.33;
        let lower = 0.31;
        let arm = solve_two_bone(shoulder, target, upper, lower, Vec3::new(0.0, -1.0, 0.0));
        assert!(arm.reached, "reachable target should not clamp");
        assert_vec_close(arm.shoulder, shoulder, 1e-6, "shoulder");
        assert_vec_close(arm.hand, target, 1e-5, "hand reaches target");
        assert_close(
            (arm.elbow - arm.shoulder).length(),
            upper,
            1e-4,
            "upper length",
        );
        assert_close((arm.hand - arm.elbow).length(), lower, 1e-4, "lower length");
        // With the pole pointing down, the elbow bends below the shoulder-hand line.
        let line_mid = (arm.shoulder + arm.hand) * 0.5;
        assert!(
            arm.elbow.y < line_mid.y,
            "elbow should bend toward -Y: {:?}",
            arm.elbow
        );

        // Exact reachable target with unambiguous geometry and direction.
        let straight = solve_two_bone(
            Vec3::ZERO,
            Vec3::new(0.5, 0.0, 0.0),
            1.0,
            1.0,
            Vec3::new(0.0, -1.0, 0.0),
        );
        assert!(straight.reached);
        assert_vec_close(straight.hand, Vec3::new(0.5, 0.0, 0.0), 1e-5, "hand +X");
        assert!(straight.elbow.x > 0.0 && straight.elbow.x < 0.5);
        assert!(straight.elbow.y < 0.0);
        assert_close(straight.elbow.z, 0.0, 1e-5, "elbow stays in XY plane");

        let along_z = solve_two_bone(
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -0.4),
            0.4,
            0.4,
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert!(along_z.reached);
        assert_vec_close(along_z.hand, Vec3::new(0.0, 0.0, -0.4), 1e-5, "hand -Z");
        assert!(along_z.elbow.y > 0.0, "elbow bends +Y");
        assert_close(
            (along_z.elbow - along_z.shoulder).length(),
            0.4,
            1e-4,
            "upper length -Z",
        );
        assert_close(
            (along_z.hand - along_z.elbow).length(),
            0.4,
            1e-4,
            "lower length -Z",
        );
    }

    #[test]
    fn two_bone_arm_clamps_unreachable_and_too_close_targets() {
        let shoulder = Vec3::ZERO;
        let far_target = Vec3::new(3.0, 0.0, 0.0);
        let far = solve_two_bone(shoulder, far_target, 0.3, 0.3, Vec3::new(0.0, -1.0, 0.0));
        assert!(!far.reached);
        assert_vec_close(far.hand, Vec3::new(0.6, 0.0, 0.0), 1e-5, "clamped hand");
        assert_vec_close(far.elbow, Vec3::new(0.3, 0.0, 0.0), 1e-5, "straight elbow");
        assert_close(
            (far.elbow - far.shoulder).length(),
            0.3,
            1e-4,
            "far upper length",
        );
        assert_close(
            (far.hand - far.elbow).length(),
            0.3,
            1e-4,
            "far lower length",
        );
        // The arm points toward the target.
        let hand_dir = (far.hand - far.shoulder).normalize();
        assert_vec_close(hand_dir, Vec3::X, 1e-5, "far hand direction");

        // Target inside the inner reach sphere: pushed out to |upper - lower|.
        let near = solve_two_bone(
            shoulder,
            Vec3::new(0.01, 0.0, 0.0),
            0.5,
            0.2,
            Vec3::new(0.0, 0.0, -1.0),
        );
        assert!(!near.reached);
        assert_vec_close(near.hand, Vec3::new(0.3, 0.0, 0.0), 1e-5, "inner clamp");
        assert_close(
            vec_distance(near.elbow, near.shoulder),
            0.5,
            1e-4,
            "near upper length",
        );
        assert_close(
            vec_distance(near.hand, near.elbow),
            0.2,
            1e-4,
            "near lower length",
        );
        assert_vec_close(near.elbow, Vec3::new(0.5, 0.0, 0.0), 1e-5, "near elbow");
        assert_close(near.elbow.z, 0.0, 1e-5, "degenerate elbow on line");
    }

    #[test]
    fn two_bone_arm_handles_upper_shorter_than_lower() {
        let shoulder = Vec3::new(1.0, 2.0, 3.0);
        let arm = solve_two_bone(shoulder, shoulder, 0.2, 0.5, Vec3::new(0.0, -1.0, 0.0));
        assert!(!arm.reached);
        assert!(arm.elbow.is_finite() && arm.hand.is_finite());
        assert_vec_close(arm.shoulder, shoulder, 1e-6, "shoulder");
        assert_close(
            vec_distance(arm.elbow, arm.shoulder),
            0.2,
            1e-4,
            "upper<lower upper",
        );
        assert_close(
            vec_distance(arm.hand, arm.elbow),
            0.5,
            1e-4,
            "upper<lower lower",
        );
        assert_close(
            vec_distance(arm.hand, arm.shoulder),
            0.3,
            1e-4,
            "inner clamp distance",
        );

        let near = solve_two_bone(
            shoulder,
            shoulder + Vec3::new(0.01, 0.0, 0.0),
            0.2,
            0.5,
            Vec3::new(0.0, 0.0, 1.0),
        );
        assert!(!near.reached);
        assert_vec_close(
            near.hand,
            shoulder + Vec3::new(0.3, 0.0, 0.0),
            1e-5,
            "upper<lower hand",
        );
        assert_close(
            vec_distance(near.elbow, near.shoulder),
            0.2,
            1e-4,
            "upper<lower near upper",
        );
        assert_close(
            vec_distance(near.hand, near.elbow),
            0.5,
            1e-4,
            "upper<lower near lower",
        );
    }

    #[test]
    fn tracker_follows_hand_poses_and_recomputes_arms() {
        let mut tracker = HandTracker::with_shoulders(
            ArmConfig {
                upper_length: 0.3,
                lower_length: 0.3,
                pole_hint: Vec3::new(0.0, -1.0, 0.0),
            },
            Vec3::new(-0.2, 1.4, 0.0),
            Vec3::new(0.2, 1.4, 0.0),
        );
        assert_eq!(tracker.hand(HandSide::Left), None);
        assert_eq!(tracker.arm(HandSide::Right), None);
        assert_eq!(tracker.two_hand_grip(), None);

        let left_pose = HandPose::new(Vec3::new(-0.35, 1.1, 0.25), Quat::from_rotation_y(0.5));
        tracker.update_hand(HandSide::Left, left_pose);
        assert_eq!(tracker.hand(HandSide::Left), Some(left_pose));
        let arm = tracker.arm(HandSide::Left).expect("left arm");
        assert!(arm.reached);
        assert_vec_close(arm.hand, left_pose.position, 1e-5, "tracker hand");
        assert_vec_close(
            arm.shoulder,
            Vec3::new(-0.2, 1.4, 0.0),
            1e-6,
            "tracker shoulder",
        );
        assert_close(
            (arm.elbow - arm.shoulder).length(),
            0.3,
            1e-4,
            "tracked upper length",
        );
        assert_close(
            (arm.hand - arm.elbow).length(),
            0.3,
            1e-4,
            "tracked lower length",
        );
        assert_eq!(tracker.arm(HandSide::Right), None);
        assert_eq!(tracker.two_hand_grip(), None);

        // Changing the arm lengths recomputes the existing tracked arm.
        tracker.set_config(ArmConfig {
            upper_length: 0.5,
            lower_length: 0.5,
            pole_hint: Vec3::new(0.0, -1.0, 0.0),
        });
        let longer = tracker.arm(HandSide::Left).expect("recomputed arm");
        assert_close(
            (longer.elbow - longer.shoulder).length(),
            0.5,
            1e-4,
            "recomputed upper",
        );
        assert_close(
            (longer.hand - longer.elbow).length(),
            0.5,
            1e-4,
            "recomputed lower",
        );

        // Moving a shoulder recomputes that side's elbow and hand only.
        let right_pose = HandPose::new(Vec3::new(-0.05, 1.1, 0.25), Quat::IDENTITY);
        tracker.update_hand(HandSide::Right, right_pose);
        let left_before = tracker.arm(HandSide::Left).expect("left arm before move");
        let right_before = tracker.arm(HandSide::Right).expect("right arm before move");
        let moved_shoulder = Vec3::new(-2.0, 1.3, 0.0);
        tracker.set_shoulder(HandSide::Left, moved_shoulder);
        let left_after = tracker.arm(HandSide::Left).expect("moved arm");
        let expected_left = tracker.config().solve(moved_shoulder, left_pose.position);
        assert_vec_close(left_after.shoulder, moved_shoulder, 1e-6, "moved shoulder");
        assert_vec_close(
            left_after.elbow,
            expected_left.elbow,
            1e-6,
            "recomputed elbow",
        );
        assert_vec_close(left_after.hand, expected_left.hand, 1e-6, "recomputed hand");
        assert_ne!(left_after.elbow, left_before.elbow);
        assert_ne!(left_after.hand, left_before.hand);
        let right_after = tracker.arm(HandSide::Right).expect("unchanged right arm");
        assert_eq!(right_after.elbow, right_before.elbow);
        assert_eq!(right_after.hand, right_before.hand);

        // Both hands tracked: two-hand distance and grip become available.
        assert_close(
            tracker.two_hand_distance().expect("both hands"),
            0.30,
            1e-5,
            "tracker two-hand distance",
        );
        let grip = tracker.two_hand_grip().expect("two-hand grip");
        assert_close(grip.distance, 0.30, 1e-5, "grip distance");
        assert_vec_close(grip.axis, Vec3::X, 1e-5, "grip axis");

        tracker.clear_hand(HandSide::Left);
        assert_eq!(tracker.hand(HandSide::Left), None);
        assert_eq!(tracker.arm(HandSide::Left), None);
        assert_eq!(tracker.two_hand_grip(), None);
        tracker.clear();
        assert_eq!(tracker.hand(HandSide::Right), None);
        assert_eq!(tracker.arm(HandSide::Right), None);
    }

    #[test]
    fn hand_pose_sanitizes_and_exposes_openxr_axes() {
        let identity = HandPose::IDENTITY;
        assert_vec_close(identity.forward(), Vec3::NEG_Z, 1e-6, "forward -Z");
        assert_vec_close(identity.up(), Vec3::Y, 1e-6, "up +Y");
        assert_vec_close(identity.right(), Vec3::X, 1e-6, "right +X");

        let q = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.2);
        let pose = HandPose::from_xr_quat_pos(
            [q.x * 2.0, q.y * 2.0, q.z * 2.0, q.w * 2.0],
            [1.0, 2.0, 3.0],
        );
        let expected_forward = q.normalize() * Vec3::NEG_Z;
        assert_vec_close(pose.forward(), expected_forward, 1e-5, "rotated forward");
        let (xyzw, pos) = pose.to_xr_quat_pos();
        assert_vec_close(Vec3::from_array(pos), Vec3::new(1.0, 2.0, 3.0), 1e-6, "pos");
        assert!((xyzw[3] - q.normalize().w).abs() < 1e-5);

        // A large finite quaternion whose length_squared overflows f32 still normalizes.
        let big = 1.0e30_f32;
        let huge = Quat::from_xyzw(q.x * big, q.y * big, q.z * big, q.w * big);
        assert!(huge.is_finite());
        assert!(huge.length_squared().is_infinite());
        let huge_pose = HandPose::new(Vec3::ZERO, huge);
        assert!(huge_pose.orientation.is_finite());
        assert!(
            huge_pose.orientation.dot(q.normalize()).abs() > 0.99999,
            "large quaternion keeps rotation: {:?}",
            huge_pose.orientation
        );
        assert_vec_close(
            huge_pose.forward(),
            expected_forward,
            1e-5,
            "large orientation forward",
        );

        let broken = HandPose::new(
            Vec3::new(f32::NAN, 1.0e9, f32::NEG_INFINITY),
            Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        );
        assert_eq!(broken.position.x, 0.0);
        assert_eq!(broken.position.y, MAX_POSE_COORDINATE);
        assert_eq!(broken.position.z, 0.0);
        assert_eq!(broken.orientation, Quat::IDENTITY);

        // Invalid lengths fall back to defaults and the solve stays finite.
        let arm = solve_two_bone(
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
            f32::NAN,
            -1.0,
            Vec3::ZERO,
        );
        assert!(arm.shoulder.is_finite());
        assert!(arm.elbow.is_finite());
        assert!(arm.hand.is_finite());
        assert_close(
            (arm.elbow - arm.shoulder).length(),
            DEFAULT_UPPER_ARM_LENGTH,
            1e-4,
            "fallback upper length",
        );
        assert_close(
            (arm.hand - arm.elbow).length(),
            DEFAULT_LOWER_ARM_LENGTH,
            1e-4,
            "fallback lower length",
        );
    }

    #[test]
    fn two_hand_grip_reports_distance_midpoint_and_orientation() {
        let left = HandPose::new(Vec3::ZERO, Quat::IDENTITY);
        let right = HandPose::new(Vec3::new(0.5, 0.0, 0.0), Quat::IDENTITY);
        assert_close(two_hand_distance(&left, &right), 0.5, 1e-6, "distance");
        assert_vec_close(
            two_hand_midpoint(&left, &right),
            Vec3::new(0.25, 0.0, 0.0),
            1e-6,
            "midpoint",
        );
        let grip = two_hand_grip(&left, &right).expect("valid grip");
        assert_close(grip.distance, 0.5, 1e-6, "grip distance");
        assert_vec_close(
            grip.midpoint,
            Vec3::new(0.25, 0.0, 0.0),
            1e-6,
            "grip midpoint",
        );
        assert_vec_close(grip.axis, Vec3::X, 1e-6, "grip axis");
        assert_close(grip.orientation.length(), 1.0, 1e-5, "unit orientation");
        assert_vec_close(
            grip.orientation * Vec3::NEG_Z,
            Vec3::X,
            1e-4,
            "grip forward",
        );
        assert_vec_close(grip.orientation * Vec3::Y, Vec3::Y, 1e-4, "grip up");
        assert_eq!(two_hand_orientation(&left, &right), Some(grip.orientation));

        // Swapping hands reverses the axis and the grip orientation's forward.
        let swapped = two_hand_grip(&right, &left).expect("swapped grip");
        assert_vec_close(swapped.axis, Vec3::NEG_X, 1e-6, "swapped axis");
        assert_vec_close(
            swapped.orientation * Vec3::NEG_Z,
            Vec3::NEG_X,
            1e-4,
            "swapped forward",
        );
        assert_close(
            two_hand_distance(&right, &left),
            two_hand_distance(&left, &right),
            1e-6,
            "distance is symmetric",
        );

        // Controller up vectors contribute to the grip's roll.
        let tilted_left = HandPose::new(Vec3::ZERO, Quat::from_rotation_x(0.5));
        let tilted_right = HandPose::new(Vec3::new(0.4, 0.0, 0.0), Quat::from_rotation_x(0.5));
        let tilted = two_hand_grip(&tilted_left, &tilted_right).expect("tilted grip");
        assert_vec_close(
            tilted.orientation * Vec3::NEG_Z,
            Vec3::X,
            1e-4,
            "tilted forward",
        );
        let expected_up = tilted_left.up();
        let actual_up = tilted.orientation * Vec3::Y;
        assert!(
            actual_up.dot(expected_up) > 0.99,
            "{actual_up:?} vs {expected_up:?}"
        );
    }

    #[test]
    fn two_hand_grip_handles_degenerate_and_vertical_axis() {
        let same = HandPose::new(Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY);
        assert_close(two_hand_distance(&same, &same), 0.0, 1e-6, "zero distance");
        assert_eq!(two_hand_grip(&same, &same), None);
        assert_eq!(two_hand_orientation(&same, &same), None);

        // Axis parallel to both controllers' up vectors exercises the fallback basis.
        let left = HandPose::new(Vec3::ZERO, Quat::IDENTITY);
        let right = HandPose::new(Vec3::new(0.0, 0.5, 0.0), Quat::IDENTITY);
        let grip = two_hand_grip(&left, &right).expect("vertical grip");
        assert_vec_close(grip.axis, Vec3::Y, 1e-6, "vertical axis");
        assert_close(grip.orientation.length(), 1.0, 1e-5, "vertical unit quat");
        assert_vec_close(
            grip.orientation * Vec3::NEG_Z,
            Vec3::Y,
            1e-4,
            "vertical forward",
        );

        // Non-finite input positions sanitize to finite output.
        let broken = HandPose {
            position: Vec3::new(f32::NAN, f32::INFINITY, 0.0),
            orientation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        };
        let valid = HandPose::new(Vec3::X, Quat::IDENTITY);
        let distance = two_hand_distance(&broken, &valid);
        assert!(distance.is_finite());
        let grip = two_hand_grip(&broken, &valid).expect("sanitized grip");
        assert!(grip.orientation.is_finite());
        assert!(grip.axis.is_finite());
    }

    #[test]
    fn perpendicular_unit_rejects_tiny_relative_residuals() {
        // A hint almost parallel to the axis leaves a tiny residual whose normalized
        // direction is rounding noise; it must be rejected in favor of a fallback.
        assert_eq!(
            perpendicular_unit(Vec3::Y, Vec3::new(1.0e-4, 100.0, 0.0)),
            None
        );
        assert_eq!(perpendicular_unit(Vec3::Y, Vec3::new(0.0, 1.0, 0.0)), None);
        assert_eq!(perpendicular_unit(Vec3::Y, Vec3::ZERO), None);
        let z = perpendicular_unit(Vec3::Y, Vec3::new(0.0, 0.0, 2.0)).expect("perpendicular");
        assert_vec_close(z, Vec3::Z, 1e-6, "perpendicular direction");
        let x = perpendicular_unit(Vec3::Y, Vec3::new(1.0, 100.0, 0.0)).expect("clear residual");
        assert_vec_close(x, Vec3::X, 1e-5, "clear perpendicular");
    }

    #[test]
    fn public_api_rejects_nearly_parallel_pole_hint() {
        // Pole hint almost parallel to the shoulder-hand axis: its perpendicular residual
        // is below the relative threshold, so the deterministic +Y fallback is used.
        let arm = solve_two_bone(
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            1.0,
            Vec3::new(1.0, 0.0, 2.0e-6),
        );
        assert!(arm.reached);
        assert_close(arm.hand.x, 1.0, 1e-5, "near-parallel hand x");
        assert!(
            arm.elbow.y > 0.8,
            "fallback should bend +Y: {:?}",
            arm.elbow
        );
        assert_close(arm.elbow.z, 0.0, 1e-4, "near-parallel elbow z");

        // HandTracker uses the same pole hint path for its elbow solve.
        let mut tracker = HandTracker::with_shoulders(
            ArmConfig {
                upper_length: 1.0,
                lower_length: 1.0,
                pole_hint: Vec3::new(1.0, 0.0, 2.0e-6),
            },
            Vec3::ZERO,
            Vec3::ZERO,
        );
        tracker.update_hand(
            HandSide::Left,
            HandPose::new(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY),
        );
        let tracked = tracker.arm(HandSide::Left).expect("tracked arm");
        assert!(
            tracked.elbow.y > 0.8,
            "tracker fallback should bend +Y: {:?}",
            tracked.elbow
        );
        assert_close(tracked.elbow.z, 0.0, 1e-4, "tracker near-parallel elbow z");

        // TwoHandGrip: controller up hints almost parallel to the grip axis fall back to +Y.
        let up_hint = Vec3::new(1.0, 0.0, 2.0e-6).normalize();
        let orientation = Quat::from_rotation_arc(Vec3::Y, up_hint);
        let left = HandPose::new(Vec3::ZERO, orientation);
        let right = HandPose::new(Vec3::new(0.5, 0.0, 0.0), orientation);
        let grip = two_hand_grip(&left, &right).expect("valid grip");
        assert_vec_close(
            grip.orientation * Vec3::Y,
            Vec3::Y,
            1e-4,
            "grip up fallback",
        );
        assert_vec_close(
            grip.orientation * Vec3::NEG_Z,
            Vec3::X,
            1e-4,
            "grip forward",
        );
    }
}
