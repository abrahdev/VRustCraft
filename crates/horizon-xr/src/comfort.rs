//! Comfort features: snap-turn hysteresis, vignette intensity, teleport arc and floor
//! calibration.
//!
//! Everything here is pure and time-step driven; the renderer and input layer feed the
//! results into the camera and the vignette pass.

use glam::Vec3;

use crate::math::floor_offset;

/// Turn rate (degrees per second) at which the comfort vignette reaches full strength.
pub const VIGNETTE_FULL_TURN_DPS: f32 = 120.0;

/// Hysteresis state for snap turning from an analog stick's horizontal axis.
///
/// The detector fires at most once per push: after a threshold crossing it stays disarmed
/// until the stick returns inside the release threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapTurnState {
    disarmed: bool,
}

impl SnapTurnState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a snap is still disarmed after a push until the stick is released.
    pub fn is_disarmed(&self) -> bool {
        self.disarmed
    }

    /// Clears the hysteresis, as if the stick were centred.
    pub fn reset(&mut self) {
        self.disarmed = false;
    }

    /// Returns `Some(1.0)` for a right snap, `Some(-1.0)` for a left snap, or `None`.
    ///
    /// `stick_x > 0` is a right push and `stick_x < 0` a left push. `threshold` is the
    /// magnitude at which a snap fires; `release` is the magnitude at or below which the
    /// detector re-arms. Multiply the returned direction by the configured snap step in
    /// radians.
    pub fn snap_turn_direction(
        &mut self,
        stick_x: f32,
        threshold: f32,
        release: f32,
    ) -> Option<f32> {
        if !stick_x.is_finite()
            || !threshold.is_finite()
            || !release.is_finite()
            || threshold <= 0.0
        {
            return None;
        }
        // Keep release strictly below threshold so a stick resting exactly on the threshold
        // cannot alternate between re-arming and firing every frame.
        let release = release.clamp(0.0, threshold * 0.9);
        if self.disarmed {
            if stick_x.abs() <= release {
                self.disarmed = false;
            }
            return None;
        }
        if stick_x >= threshold {
            self.disarmed = true;
            Some(1.0)
        } else if stick_x <= -threshold {
            self.disarmed = true;
            Some(-1.0)
        } else {
            None
        }
    }
}

/// Free-function form of [`SnapTurnState::snap_turn_direction`].
pub fn snap_turn_direction(
    state: &mut SnapTurnState,
    stick_x: f32,
    threshold: f32,
    release: f32,
) -> Option<f32> {
    state.snap_turn_direction(stick_x, threshold, release)
}

/// Comfort vignette strength for a turn rate in degrees per second.
///
/// Zero with no turn (or when disabled), rising smoothly with absolute turn rate and
/// saturating at [`VIGNETTE_FULL_TURN_DPS`]. The smoothstep curve has zero slope at rest,
/// so the vignette fades in and out softly instead of popping. The result lies in
/// `0..=strength` after clamping `strength` to `0..=1`.
pub fn vignette_intensity(turn_rate_dps: f32, enabled: bool, strength: f32) -> f32 {
    if !enabled || !turn_rate_dps.is_finite() || !strength.is_finite() || strength <= 0.0 {
        return 0.0;
    }
    let strength = strength.clamp(0.0, 1.0);
    let t = (turn_rate_dps.abs() / VIGNETTE_FULL_TURN_DPS).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    strength * smooth
}

/// Directions whose squared length is at or below this are treated as zero.
const DIRECTION_EPSILON_SQUARED: f32 = f32::MIN_POSITIVE;

fn normalize_direction(direction: Vec3) -> Vec3 {
    let length_squared = direction.length_squared();
    if length_squared.is_finite() {
        direction / length_squared.sqrt()
    } else {
        // Very large finite components overflow length_squared; rescale first.
        let max = direction
            .x
            .abs()
            .max(direction.y.abs())
            .max(direction.z.abs());
        if max.is_finite() && max > 0.0 {
            (direction / max).normalize()
        } else {
            Vec3::ZERO
        }
    }
}

/// Samples a teleport-aim parabola from `origin` along `direction`.
///
/// The horizontal component of `direction` sets the travel direction; the horizontal speed
/// is `max_distance` per second, so an unobstructed arc ends at `max_distance` after one
/// second. A direction with no horizontal component (`direction.x == direction.z == 0`)
/// travels vertically with no horizontal displacement. The vertical speed is the normalized
/// direction's Y component times `max_distance`, and `gravity` (positive, m/s², falling back
/// to `9.8` when invalid) bends the arc down. The arc is sampled every `dt` seconds (falling
/// back to `1/60`), stops at `max_distance` or where it reaches the floor (`y = 0`), and
/// never produces a sample below `y = 0`. The first sample is always `origin`.
///
/// Any finite non-zero direction magnitude is accepted and normalized. A zero/non-finite
/// direction, a non-positive `max_distance`, or an origin already on or below the floor
/// returns a single point (`[origin]` when the origin is on or below the floor).
pub fn teleport_arc(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    gravity: f32,
    dt: f32,
) -> Vec<Vec3> {
    if !origin.is_finite() {
        return Vec::new();
    }
    if origin.y <= 0.0 {
        return vec![origin];
    }
    if !max_distance.is_finite()
        || max_distance <= 0.0
        || !direction.is_finite()
        || direction.length_squared() <= DIRECTION_EPSILON_SQUARED
    {
        return vec![origin];
    }
    let dir = normalize_direction(direction);
    if !dir.is_finite() {
        return vec![origin];
    }
    let flat = Vec3::new(dir.x, 0.0, dir.z);
    let flat_length_squared = flat.length_squared();
    let horizontal =
        if flat_length_squared.is_finite() && flat_length_squared > DIRECTION_EPSILON_SQUARED {
            flat / flat_length_squared.sqrt()
        } else {
            Vec3::ZERO
        };
    let gravity = if gravity.is_finite() && gravity > 0.0 {
        gravity
    } else {
        9.8
    };
    let dt = if dt.is_finite() && dt > 0.0 {
        dt
    } else {
        1.0 / 60.0
    };
    let vertical_speed = dir.y * max_distance;
    let height = |t: f32| origin.y + vertical_speed * t - 0.5 * gravity * t * t;
    // The arc is concave down and starts above zero, so it has at most one root in (0, 1].
    let ground_hit = if height(1.0) <= 0.0 {
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..32 {
            let mid = (lo + hi) * 0.5;
            if height(mid) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some((lo + hi) * 0.5)
    } else {
        None
    };
    let end_time = ground_hit.unwrap_or(1.0);
    if end_time <= 0.0 {
        return vec![origin];
    }
    let sample = |t: f32| -> Vec3 {
        let y = if ground_hit.is_some() && t >= end_time {
            0.0
        } else {
            height(t).max(0.0)
        };
        let distance = max_distance * t;
        Vec3::new(
            origin.x + horizontal.x * distance,
            y,
            origin.z + horizontal.z * distance,
        )
    };
    const MAX_STEPS: usize = 10_000;
    let max_points = if (end_time / dt).is_finite() {
        ((end_time / dt).ceil() as usize).min(MAX_STEPS)
    } else {
        MAX_STEPS
    };
    let mut points = Vec::with_capacity(max_points + 2);
    points.push(origin);
    let mut t = dt;
    let mut steps = 0usize;
    while t < end_time - 1e-6 && steps < MAX_STEPS {
        points.push(sample(t));
        t += dt;
        steps += 1;
    }
    let last_point = sample(end_time);
    if let Some(previous) = points.last()
        && (*previous - last_point).length_squared() > 1e-12
    {
        points.push(last_point);
    }
    points
}

/// Floor calibration offset for a measured eye height in world space.
///
/// Returns the offset to add so the eye reaches `target_height` (for example the vanilla
/// `1.62` blocks), using [`crate::math::floor_offset`]. This is the value to store in
/// `ComfortConfig::floor_height_offset`.
pub fn calibrate_floor(eye_height_world: f32, target_height: f32) -> f32 {
    floor_offset(target_height, eye_height_world)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() <= eps, "{a} != {b} (eps {eps})");
    }

    #[test]
    fn snap_turn_fires_once_per_push_until_released() {
        let mut state = SnapTurnState::new();
        // Below threshold: nothing.
        assert_eq!(state.snap_turn_direction(0.2, 0.6, 0.25), None);
        assert_eq!(state.snap_turn_direction(0.59, 0.6, 0.25), None);
        // Threshold crossing fires once.
        assert_eq!(state.snap_turn_direction(0.6, 0.6, 0.25), Some(1.0));
        assert!(state.is_disarmed());
        assert_eq!(state.snap_turn_direction(0.95, 0.6, 0.25), None);
        // Still disarmed while above the release threshold, even on the other side.
        assert_eq!(state.snap_turn_direction(0.4, 0.6, 0.25), None);
        assert!(state.is_disarmed());
        assert_eq!(state.snap_turn_direction(-0.5, 0.6, 0.25), None);
        assert!(state.is_disarmed());
        // Releasing at or below the release threshold re-arms without firing.
        assert_eq!(state.snap_turn_direction(0.1, 0.6, 0.25), None);
        assert!(!state.is_disarmed());
        // A fresh left push gives the correct sign.
        assert_eq!(state.snap_turn_direction(-0.65, 0.6, 0.25), Some(-1.0));
        assert_eq!(state.snap_turn_direction(-0.8, 0.6, 0.25), None);
        // Free function drives the same state: release re-arms, then snap.
        assert_eq!(snap_turn_direction(&mut state, 0.1, 0.6, 0.25), None);
        assert_eq!(snap_turn_direction(&mut state, 0.7, 0.6, 0.25), Some(1.0));
        state.reset();
        assert_eq!(snap_turn_direction(&mut state, 0.7, 0.6, 0.25), Some(1.0));
        // Invalid inputs never fire.
        assert_eq!(snap_turn_direction(&mut state, f32::NAN, 0.6, 0.25), None);
        assert_eq!(snap_turn_direction(&mut state, 0.8, 0.0, 0.25), None);
        assert_eq!(snap_turn_direction(&mut state, 0.8, 0.6, f32::NAN), None);
    }

    #[test]
    fn vignette_rises_with_turn_rate_and_fades_smoothly() {
        assert_eq!(vignette_intensity(0.0, true, 0.75), 0.0);
        assert_eq!(vignette_intensity(90.0, false, 0.75), 0.0);
        assert_eq!(vignette_intensity(f32::NAN, true, 0.75), 0.0);
        assert_eq!(vignette_intensity(90.0, true, 0.0), 0.0);
        assert_eq!(vignette_intensity(90.0, true, -1.0), 0.0);
        let full = vignette_intensity(VIGNETTE_FULL_TURN_DPS, true, 0.75);
        assert_close(full, 0.75, 1e-6);
        // Strength is clamped to 1 and turn rate saturates at the full-turn rate.
        assert_close(vignette_intensity(1000.0, true, 4.0), 1.0, 1e-6);
        assert_close(
            vignette_intensity(-VIGNETTE_FULL_TURN_DPS, true, 0.75),
            full,
            1e-6,
        );
        // Monotonic increase with rate.
        let rates = [1.0, 15.0, 30.0, 60.0, 90.0, 120.0];
        let values: Vec<f32> = rates
            .iter()
            .map(|&rate| vignette_intensity(rate, true, 0.75))
            .collect();
        for pair in values.windows(2) {
            assert!(pair[1] > pair[0], "{values:?}");
        }
        // Soft fade: near rest the smoothstep is far below linear.
        let near_rest = vignette_intensity(1.0, true, 0.75);
        assert!(near_rest > 0.0);
        assert!(near_rest < 0.75 * (1.0 / VIGNETTE_FULL_TURN_DPS));
        // Fading the turn back down approaches zero without popping.
        let mut remaining = f32::INFINITY;
        for rate in [120.0, 60.0, 30.0, 10.0, 0.0] {
            let now = vignette_intensity(rate, true, 0.75);
            assert!(now < remaining);
            remaining = now;
        }
        assert_eq!(remaining, 0.0);
    }

    #[test]
    fn teleport_arc_lands_above_or_on_the_floor_within_range() {
        let origin = Vec3::new(2.0, 1.6, -3.0);
        let max = 12.0f32;
        let flat = Vec3::new(0.0, 0.0, 1.0);
        let points = teleport_arc(origin, flat, max, 9.8, 1.0 / 60.0);
        assert!(points.len() > 10, "too few samples: {}", points.len());
        assert_eq!(points[0], origin);
        assert!(
            points.iter().all(|p| p.y >= 0.0),
            "crossed the floor: {points:?}"
        );
        for pair in points.windows(2) {
            assert!(pair[1].z >= pair[0].z, "not moving forward: {pair:?}");
            assert!(pair[1].y <= pair[0].y, "flat arc rose: {pair:?}");
        }
        let last = *points.last().expect("non-empty arc");
        assert_close(last.y, 0.0, 1e-6);
        let horizontal = ((last.x - origin.x).powi(2) + (last.z - origin.z).powi(2)).sqrt();
        assert!(horizontal > max * 0.25, "arc ended too early: {horizontal}");
        assert!(
            horizontal <= max + 1e-4,
            "arc exceeded max_distance: {horizontal}"
        );

        // Aiming upward keeps the arc alive to max_distance.
        let upward = Vec3::new(0.0, 0.5, 1.0);
        let up_points = teleport_arc(origin, upward, max, 9.8, 1.0 / 30.0);
        assert!(up_points.iter().all(|p| p.y > 0.0), "{up_points:?}");
        let up_last = *up_points.last().expect("non-empty upward arc");
        let up_horizontal =
            ((up_last.x - origin.x).powi(2) + (up_last.z - origin.z).powi(2)).sqrt();
        assert_close(up_horizontal, max, 1e-3);

        // Aiming down lands earlier but still never goes below the floor.
        let downward = Vec3::new(0.0, -0.5, 1.0);
        let down_points = teleport_arc(origin, downward, max, 9.8, 1.0 / 60.0);
        assert!(down_points.iter().all(|p| p.y >= 0.0), "{down_points:?}");
        let down_last = *down_points.last().expect("non-empty downward arc");
        assert_close(down_last.y, 0.0, 1e-6);
        let down_horizontal =
            ((down_last.x - origin.x).powi(2) + (down_last.z - origin.z).powi(2)).sqrt();
        assert!(down_horizontal < horizontal);
        // Invalid inputs collapse to the start instead of panicking or hanging.
        assert_eq!(
            teleport_arc(origin, Vec3::ZERO, max, 9.8, 0.1),
            vec![origin]
        );
        assert_eq!(teleport_arc(origin, flat, 0.0, 9.8, 0.1), vec![origin]);
        assert!(teleport_arc(origin, flat, max, 9.8, 0.0).len() > 2);
        assert!(teleport_arc(Vec3::NAN, flat, max, 9.8, 0.1).is_empty());
    }

    #[test]
    fn calibrate_floor_offsets_measured_eye_height() {
        assert_close(calibrate_floor(1.5, 1.62), 0.12, 1e-6);
        assert_close(calibrate_floor(1.8, 1.62), -0.18, 1e-6);
        assert_eq!(calibrate_floor(1.62, 1.62), 0.0);
        assert_eq!(calibrate_floor(f32::NAN, 1.62), 0.0);
        let measured = 1.4;
        assert_close(measured + calibrate_floor(measured, 1.62), 1.62, 1e-6);
    }

    #[test]
    fn teleport_arc_handles_vertical_directions_small_vectors_and_underground_origin() {
        let origin = Vec3::new(2.0, 1.6, -3.0);
        let max = 10.0f32;
        let dt = 1.0 / 60.0;

        // Looking straight up or straight down keeps the arc over the origin horizontally.
        for direction in [Vec3::Y, Vec3::NEG_Y] {
            let points = teleport_arc(origin, direction, max, 9.8, dt);
            assert!(points.len() > 1, "vertical arc collapsed: {points:?}");
            assert_eq!(points[0], origin);
            for point in &points {
                assert!(point.is_finite(), "non-finite sample {point:?}");
                assert_close(point.x, origin.x, 1e-5);
                assert_close(point.z, origin.z, 1e-5);
                assert!(point.y >= 0.0, "crossed floor: {point:?}");
            }
        }

        // A small but valid direction still normalizes to a unit travel direction.
        let small = Vec3::new(1.0e-5, 0.0, 0.0);
        let points = teleport_arc(origin, small, max, 9.8, dt);
        assert!(points.len() > 1, "small direction rejected: {points:?}");
        assert_eq!(points[0], origin);
        let last = *points.last().expect("non-empty arc");
        assert!(
            last.x > origin.x + 1.0,
            "small direction did not move: {last:?}"
        );
        assert_close(last.z, origin.z, 1e-5);
        assert!(last.y >= 0.0);

        // An origin below the floor returns exactly the origin, not a point clamped to y = 0.
        let underground = Vec3::new(1.0, -2.0, 4.0);
        assert_eq!(
            teleport_arc(underground, Vec3::Z, max, 9.8, 0.1),
            vec![underground]
        );
    }
}
