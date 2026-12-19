//! Comfort features: snap-turn hysteresis, vignette and FOV reduction, walk-in-place step
//! detection, teleport arc and floor calibration.
//!
//! Everything here is pure and time-step driven; the renderer and input layer feed the
//! results into the camera and the vignette pass. Behavior follows the public description in
//! `docs/vr/VIVECRAFT-REFERENCE.md` (clean-room).

use std::fmt;

use glam::Vec3;
use serde::{Deserialize, Deserializer, Serialize};

use crate::math::floor_offset;

/// Turn rate (degrees per second) at which the comfort vignette reaches full strength.
pub const VIGNETTE_FULL_TURN_DPS: f32 = 120.0;

/// Default fraction of the FOV removed at full locomotion speed.
pub const FOV_REDUCTION_STRENGTH: f32 = 0.25;
/// Default locomotion speed (blocks/s) at which FOV reduction saturates.
pub const FOV_REDUCTION_FULL_SPEED: f32 = 5.612;
/// Hard lower bound for the reduced/base FOV ratio (`VRSettings.fovReductionMin`).
pub const FOV_REDUCTION_MIN_SCALE: f32 = 0.25;
/// Default per-eye mask offset (`VRSettings.fovRedutioncOffset`, `0.1`).
pub const FOV_REDUCTION_OFFSET_DEFAULT: f32 = 0.1;
/// Default eye height target when calibrated in seated mode, in blocks/metres.
pub const SEATED_EYE_HEIGHT: f32 = 1.52;
/// `AutoCalibration.defaultHeight`: default player height used by Vivecraft's physical
/// sneak/jump thresholds, in blocks/metres.
pub const AUTO_CALIBRATION_DEFAULT_HEIGHT: f32 = 1.52;
/// `AutoCalibration.calibrateManual` averages `hmdPivotHistory` over this many seconds.
pub const AUTO_CALIBRATION_WINDOW_S: f32 = 0.5;

/// Whether the player uses standing roomscale controls or a seated/desktop-style setup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComfortMode {
    #[default]
    Standing,
    Seated,
}

impl ComfortMode {
    /// Parses a mode name case-insensitively, accepting common aliases.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "standing" | "stand" => Some(Self::Standing),
            "seated" | "seat" | "sitting" | "sit" => Some(Self::Seated),
            _ => None,
        }
    }

    /// The canonical snake_case name, matching the serde representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standing => "standing",
            Self::Seated => "seated",
        }
    }

    pub const fn is_seated(self) -> bool {
        matches!(self, Self::Seated)
    }

    /// Standing mode enables controllers and roomscale interactions; seated disables most
    /// roomscale features.
    pub const fn allows_roomscale(self) -> bool {
        matches!(self, Self::Standing)
    }
}

impl fmt::Display for ComfortMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ComfortMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_name(&raw).unwrap_or_default())
    }
}

/// Tuning for the Quest/desktop walk-in-place head-bob step detector.
///
/// Note: Vivecraft's `RunTracker` does **not** use head height; it derives run-in-place
/// speed from controller swing history (`controllerHistory[i].averageSpeed(0.33)`). This
/// height-based detector is kept as a Quest/desktop fallback; see
/// [`crate::locomotion::RunInPlaceTracker`] for the Vivecraft controller-swing tracker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WalkInPlaceConfig {
    /// Minimum upward/downward head excursion from the last extreme, in metres.
    pub min_amplitude: f32,
    /// Retrace absorbed before a peak counts as a step (keeps `min_amplitude - hysteresis`).
    pub hysteresis: f32,
    /// Minimum time between counted steps, in seconds.
    pub min_step_interval_s: f32,
}

impl Default for WalkInPlaceConfig {
    fn default() -> Self {
        Self {
            min_amplitude: 0.04,
            hysteresis: 0.01,
            min_step_interval_s: 0.2,
        }
    }
}

impl WalkInPlaceConfig {
    /// Clamps amplitude/interval and keeps hysteresis safely below the amplitude.
    pub fn sanitize(&mut self) {
        self.min_amplitude = if self.min_amplitude.is_finite() {
            self.min_amplitude.clamp(0.005, 0.5)
        } else {
            0.04
        };
        let max_hysteresis = self.min_amplitude * 0.9;
        self.hysteresis = if self.hysteresis.is_finite() {
            self.hysteresis.clamp(0.0, max_hysteresis)
        } else {
            0.01_f32.min(max_hysteresis)
        };
        self.min_step_interval_s = if self.min_step_interval_s.is_finite() {
            self.min_step_interval_s.clamp(0.0, 2.0)
        } else {
            0.2
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WalkPhase {
    Rising,
    Falling,
}

/// Detects walk-in-place steps from vertical head bob with hysteresis and a cooldown.
///
/// Fed the head height relative to the calibrated floor, the detector looks for a full
/// rise-down oscillation: a rise of at least `min_amplitude` arms the detector, and then a
/// drop of at least `min_amplitude - hysteresis` counts one step when at least
/// `min_step_interval_s` has passed since the previous step. After a step the detector resets
/// at the current low point, so noise around the thresholds cannot double-count.
#[derive(Clone, Debug, PartialEq)]
pub struct WalkInPlaceDetector {
    config: WalkInPlaceConfig,
    phase: WalkPhase,
    extreme: Option<f32>,
    since_step: f32,
    steps: u32,
}

impl Default for WalkInPlaceDetector {
    fn default() -> Self {
        Self::new(WalkInPlaceConfig::default())
    }
}

impl WalkInPlaceDetector {
    pub fn new(config: WalkInPlaceConfig) -> Self {
        let mut config = config;
        config.sanitize();
        let since_step = config.min_step_interval_s;
        Self {
            config,
            phase: WalkPhase::Rising,
            extreme: None,
            since_step,
            steps: 0,
        }
    }

    pub fn config(&self) -> WalkInPlaceConfig {
        self.config
    }

    /// Number of steps counted since the last reset.
    pub fn step_count(&self) -> u32 {
        self.steps
    }

    /// Clears the oscillation state and step count.
    pub fn reset(&mut self) {
        self.phase = WalkPhase::Rising;
        self.extreme = None;
        self.since_step = self.config.min_step_interval_s;
        self.steps = 0;
    }

    /// Feeds one head-height sample (metres above the calibrated floor) and `dt` seconds.
    ///
    /// Returns `true` when this sample completes a step. Non-finite heights are ignored.
    pub fn update(&mut self, height: f32, dt: f32) -> bool {
        if !height.is_finite() {
            return false;
        }
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        let interval = self.config.min_step_interval_s;
        self.since_step = (self.since_step + dt).min(interval);
        let Some(extreme) = self.extreme else {
            self.extreme = Some(height);
            return false;
        };
        let amplitude = self.config.min_amplitude;
        let retrace = (amplitude - self.config.hysteresis).max(0.0);
        match self.phase {
            WalkPhase::Rising => {
                if height < extreme {
                    self.extreme = Some(height);
                } else if height - extreme >= amplitude {
                    self.phase = WalkPhase::Falling;
                    self.extreme = Some(height);
                }
            }
            WalkPhase::Falling => {
                if height > extreme {
                    self.extreme = Some(height);
                } else if extreme - height >= retrace {
                    self.phase = WalkPhase::Rising;
                    self.extreme = Some(height);
                    if self.since_step >= interval {
                        self.since_step = 0.0;
                        self.steps += 1;
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Comfort-mode helpers for the reduced FOV angle during artificial locomotion.
///
/// Returns the base FOV angle in degrees unchanged when not moving, when `speed` is
/// zero/NaN, or when the reduction strength is zero. Otherwise the reduction follows a
/// smoothstep of `|speed| / full_speed` so it fades in softly and saturates at `full_speed`
/// (infinite speed therefore reaches full reduction); the reduced image never shrinks below
/// [`FOV_REDUCTION_MIN_SCALE`] of the base angle. Non-finite or non-positive angles yield `0`.
pub fn fov_reduction(angle_deg: f32, speed: f32, moving: bool) -> f32 {
    fov_reduction_with(
        angle_deg,
        speed,
        moving,
        FOV_REDUCTION_STRENGTH,
        FOV_REDUCTION_FULL_SPEED,
    )
}

/// Configurable form of [`fov_reduction`] with explicit strength and full-speed constants.
pub fn fov_reduction_with(
    angle_deg: f32,
    speed: f32,
    moving: bool,
    strength: f32,
    full_speed: f32,
) -> f32 {
    if !angle_deg.is_finite() || angle_deg <= 0.0 {
        return 0.0;
    }
    let amount = fov_reduction_amount(speed, moving, strength, full_speed);
    let scale = (1.0 - amount).clamp(FOV_REDUCTION_MIN_SCALE, 1.0);
    let reduced = angle_deg * scale;
    if reduced.is_finite() {
        reduced.clamp(0.0, angle_deg)
    } else {
        angle_deg
    }
}

/// Applied FOV/overlay reduction fraction in `0..=1` for a locomotion speed.
///
/// This is the fraction subtracted from the base FOV angle; the simple [`fov_reduction`]
/// multiplies the angle by `1 - amount` (floored by [`FOV_REDUCTION_MIN_SCALE`]). Zero when
/// not moving or when invalid/disabled.
pub fn fov_reduction_amount(speed: f32, moving: bool, strength: f32, full_speed: f32) -> f32 {
    if !moving || speed.is_nan() || speed == 0.0 {
        return 0.0;
    }
    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if strength <= 0.0 {
        return 0.0;
    }
    let full_speed = if full_speed.is_finite() && full_speed > 0.0 {
        full_speed
    } else {
        FOV_REDUCTION_FULL_SPEED
    };
    let t = (speed.abs() / full_speed).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    let amount = strength * smooth;
    amount.clamp(0.0, 1.0 - FOV_REDUCTION_MIN_SCALE)
}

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
    /// magnitude strictly above which a snap fires (Vivecraft `Math.abs(axis) > 0.5` on the
    /// raw axis); `release` is the magnitude at or below which the detector re-arms.
    /// Multiply the returned direction by the configured snap step in radians.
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
        if stick_x > threshold {
            self.disarmed = true;
            Some(1.0)
        } else if stick_x < -threshold {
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

/// World-space teleport-aim parabola sampler without any implicit floor plane.
///
/// The arc is traced in full world space, including negative Y (the world bottom is `-64`,
/// not `0`), and never fabricates a floor impact. Callers that need collisions (such as
/// [`crate::locomotion::plan_teleport`]) supply a collision callback or use
/// [`crate::locomotion::teleport_arc_vivecraft`] for the fixed-step Vivecraft arc.
fn trace_teleport_arc(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    gravity: f32,
    dt: f32,
) -> Vec<Vec3> {
    if !origin.is_finite() {
        return Vec::new();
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
    let gravity = if gravity.is_finite() && gravity >= 0.0 {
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
    let sample = |t: f32| -> Vec3 {
        let y = origin.y + vertical_speed * t - 0.5 * gravity * t * t;
        let distance = max_distance * t;
        Vec3::new(
            origin.x + horizontal.x * distance,
            y,
            origin.z + horizontal.z * distance,
        )
    };
    const MAX_STEPS: usize = 10_000;
    // Scale the step so the whole arc is always covered, even for a tiny `dt`: never
    // truncate the loop and then jump straight to the end (which would skip intermediate
    // collision segments for callers like `plan_teleport`).
    let raw_steps = 1.0 / dt;
    let steps = if raw_steps.is_finite() && raw_steps >= 0.0 {
        (raw_steps.ceil().max(1.0) as usize).min(MAX_STEPS)
    } else {
        MAX_STEPS
    };
    let step = 1.0 / steps as f32;
    let mut points = Vec::with_capacity(steps + 1);
    points.push(origin);
    for index in 1..=steps {
        let t = if index == steps {
            1.0
        } else {
            index as f32 * step
        };
        let point = sample(t);
        if point.is_finite() {
            points.push(point);
        }
    }
    points
}

/// Samples a teleport-aim parabola from `origin` along `direction` in world space.
///
/// The horizontal component of `direction` sets the travel direction; the horizontal speed
/// is `max_distance` per second, so an unobstructed arc ends at `max_distance` after one
/// second. A direction with no horizontal component (`direction.x == direction.z == 0`)
/// travels vertically with no horizontal displacement. The vertical speed is the normalized
/// direction's Y component times `max_distance`, and `gravity` (positive, m/s², falling back
/// to `9.8` when invalid) bends the arc down. The arc is sampled every `dt` seconds (falling
/// back to `1/60`); when `dt` would need more than 10 000 samples the step is scaled so the
/// whole arc is still sampled without gaps. The first sample is always `origin`.
///
/// There is no implicit `y = 0` floor: negative Y origins and samples below `y = 0` are
/// valid and the arc is never clamped or stopped by a fabricated ground plane. Collision
/// with real world geometry belongs to [`crate::locomotion::plan_teleport`] and
/// [`crate::locomotion::teleport_arc_vivecraft`] (fixed-step Vivecraft arc).
///
/// Any finite non-zero direction magnitude is accepted and normalized. A zero/non-finite
/// direction or a non-positive/non-finite `max_distance` returns a single point `[origin]`.
/// A non-finite origin returns an empty vector.
pub fn teleport_arc(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    gravity: f32,
    dt: f32,
) -> Vec<Vec3> {
    let gravity = if gravity.is_finite() && gravity > 0.0 {
        gravity
    } else {
        9.8
    };
    trace_teleport_arc(origin, direction, max_distance, gravity, dt)
}

/// Floor calibration offset for a measured eye height in world space.
///
/// Returns the offset to add so the eye reaches `target_height` (for example the vanilla
/// `1.62` blocks), using [`crate::math::floor_offset`]. This is the value to store in
/// `ComfortConfig::floor_height_offset`.
pub fn calibrate_floor(eye_height_world: f32, target_height: f32) -> f32 {
    floor_offset(target_height, eye_height_world)
}

/// Applies a stored floor-height offset to a measured tracked eye height.
pub fn calibrated_eye_height(measured_eye_height: f32, floor_height_offset: f32) -> f32 {
    if !measured_eye_height.is_finite() {
        return 0.0;
    }
    let offset = if floor_height_offset.is_finite() {
        floor_height_offset
    } else {
        0.0
    };
    measured_eye_height + offset
}

/// Averages height samples in the last `window_s` seconds ending at `now_s`.
///
/// Each sample is `(timestamp_seconds, height)`. This mirrors Vivecraft's
/// `AutoCalibration.calibrateManual`: it averages `hmdPivotHistory.averagePosition(0.5).y`,
/// ignoring samples older than the window (or in the future) and non-finite samples. Returns
/// `None` when no sample lies inside the window.
pub fn average_height_in_window(samples: &[(f32, f32)], now_s: f32, window_s: f32) -> Option<f32> {
    if !now_s.is_finite() || !window_s.is_finite() || window_s < 0.0 {
        return None;
    }
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for &(timestamp, height) in samples {
        if !timestamp.is_finite() || !height.is_finite() {
            continue;
        }
        let age = now_s - timestamp;
        if age < 0.0 || age > window_s {
            continue;
        }
        sum += height;
        count += 1;
    }
    (count > 0).then_some(sum / count as f32)
}

/// Player height for physical sneak/jump thresholds (`AutoCalibration.getPlayerHeight`).
///
/// Seated mode always reports the 1.52 default; standing mode reports the manual
/// calibration when present and finite, otherwise 1.52.
pub fn calibrated_player_height(seated: bool, manual_calibration: Option<f32>) -> f32 {
    if seated {
        return AUTO_CALIBRATION_DEFAULT_HEIGHT;
    }
    match manual_calibration {
        Some(height) if height.is_finite() && height > 0.0 => height,
        _ => AUTO_CALIBRATION_DEFAULT_HEIGHT,
    }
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
        // At or below threshold: nothing (Vivecraft uses strict `> 0.5` on the raw axis).
        assert_eq!(state.snap_turn_direction(0.2, 0.6, 0.25), None);
        assert_eq!(state.snap_turn_direction(0.59, 0.6, 0.25), None);
        assert_eq!(state.snap_turn_direction(0.6, 0.6, 0.25), None);
        // Strictly above threshold fires once.
        assert_eq!(state.snap_turn_direction(0.61, 0.6, 0.25), Some(1.0));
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
        // A fresh left push gives the correct sign; exactly -threshold does not fire.
        assert_eq!(state.snap_turn_direction(-0.6, 0.6, 0.25), None);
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
    fn teleport_arc_traces_world_space_without_a_magic_floor() {
        let origin = Vec3::new(2.0, 1.6, -3.0);
        let max = 12.0f32;
        let flat = Vec3::new(0.0, 0.0, 1.0);
        let points = teleport_arc(origin, flat, max, 9.8, 1.0 / 60.0);
        assert!(points.len() > 10, "too few samples: {}", points.len());
        assert_eq!(points[0], origin);
        for pair in points.windows(2) {
            assert!(pair[1].z >= pair[0].z, "not moving forward: {pair:?}");
            assert!(pair[1].y <= pair[0].y, "flat arc rose: {pair:?}");
        }
        let last = *points.last().expect("non-empty arc");
        // No magic y = 0 floor: the arc continues below sea level and finishes after 1 s.
        assert_close(last.y, origin.y - 0.5 * 9.8, 1e-4);
        let horizontal = ((last.x - origin.x).powi(2) + (last.z - origin.z).powi(2)).sqrt();
        assert_close(horizontal, max, 1e-3);

        // Aiming upward gives a higher apex while still covering the whole horizontal range.
        let upward = Vec3::new(0.0, 0.5, 1.0);
        let up_points = teleport_arc(origin, upward, max, 9.8, 1.0 / 30.0);
        let up_last = *up_points.last().expect("non-empty upward arc");
        assert!(
            up_points.iter().any(|p| p.y > origin.y),
            "upward arc never rose: {up_points:?}"
        );
        let dir_y = upward.normalize().y;
        assert_close(up_last.y, origin.y + dir_y * max - 0.5 * 9.8, 1e-3);
        let up_horizontal =
            ((up_last.x - origin.x).powi(2) + (up_last.z - origin.z).powi(2)).sqrt();
        assert_close(up_horizontal, max, 1e-3);

        // Aiming down ends much lower; there is no floor clamp or early stop.
        let downward = Vec3::new(0.0, -0.5, 1.0);
        let down_points = teleport_arc(origin, downward, max, 9.8, 1.0 / 60.0);
        let down_last = *down_points.last().expect("non-empty downward arc");
        assert!(down_last.y < last.y);
        assert_close(
            down_last.y,
            origin.y + downward.normalize().y * max - 0.5 * 9.8,
            1e-3,
        );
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
    fn teleport_arc_scales_tiny_dt_without_skipping_the_end() {
        let origin = Vec3::new(0.0, 1.6, 0.0);
        let max = 12.0f32;
        let points = teleport_arc(origin, Vec3::Z, max, 9.8, 1e-9);
        assert!(points.len() <= 10_001, "too many samples: {}", points.len());
        assert!(points.len() > 100, "arc was truncated: {}", points.len());
        assert!(points.iter().all(|point| point.is_finite()));
        assert_eq!(points[0], origin);
        let last = *points.last().expect("non-empty arc");
        assert_close(last.y, origin.y - 0.5 * 9.8, 1e-4);
        assert_close(last.z, max, 1e-4);
        // Consecutive samples stay close together; no giant jump to the end.
        let mut max_step = 0.0f32;
        for pair in points.windows(2) {
            assert!(pair[1].z >= pair[0].z, "not monotonic: {pair:?}");
            max_step = max_step.max((pair[1] - pair[0]).length());
        }
        let total = (last - origin).length();
        assert!(
            max_step < total / 100.0,
            "arc jumped from a truncated loop to the end: max_step {max_step}, total {total}"
        );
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
    fn teleport_arc_keeps_samples_for_tiny_max_distance_and_underflowed_steps() {
        let origin = Vec3::new(0.0, 1.6, 0.0);
        // Tiny max distances used to be wiped out by a fixed 1e-6 distance dedupe.
        for max in [1e-6f32, 1e-9f32] {
            let points = teleport_arc(origin, Vec3::Z, max, 9.8, 1.0 / 60.0);
            assert!(points.len() > 10, "max {max}: only {} points", points.len());
            assert_eq!(points[0], origin);
            assert!(points.iter().all(|point| point.is_finite()));
            let last = *points.last().expect("non-empty arc");
            assert!(last.z > origin.z, "max {max}: did not advance: {last:?}");
            assert!(last.z <= max * 1.001, "max {max}: overshoot {last:?}");
        }
        // end_time / dt that underflows to 0.0 must clamp to one step, not MAX_STEPS.
        let underflow = teleport_arc(Vec3::new(0.0, 1.0, 0.0), Vec3::Z, 10.0, f32::MAX, f32::MAX);
        assert!(
            underflow.len() <= 2,
            "underflowed steps produced {} samples",
            underflow.len()
        );
        assert_eq!(underflow[0], Vec3::new(0.0, 1.0, 0.0));
        assert!(underflow.iter().all(|point| point.is_finite()));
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
            }
            let last = *points.last().expect("non-empty vertical arc");
            if direction == Vec3::Y {
                assert!(last.y > origin.y, "upward arc did not rise: {last:?}");
            } else {
                assert!(last.y < origin.y, "downward arc did not fall: {last:?}");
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

        // An underground origin is valid and stays underground instead of collapsing to
        // a fabricated y = 0 plane.
        let underground = Vec3::new(1.0, -2.0, 4.0);
        let deep = teleport_arc(underground, Vec3::Z, max, 9.8, 0.1);
        assert!(deep.len() > 2, "underground arc collapsed: {deep:?}");
        assert_eq!(deep[0], underground);
        assert!(deep.iter().all(|point| point.is_finite()));
        let last = *deep.last().expect("non-empty underground arc");
        assert!(
            last.y < underground.y,
            "underground arc was clamped: {last:?}"
        );
        assert_close(last.y, underground.y - 0.5 * 9.8, 1e-4);
    }

    #[test]
    fn auto_calibration_averages_the_last_half_second_at_one_point_five_two() {
        assert_eq!(SEATED_EYE_HEIGHT, AUTO_CALIBRATION_DEFAULT_HEIGHT);
        assert_eq!(AUTO_CALIBRATION_DEFAULT_HEIGHT, 1.52);
        assert_eq!(AUTO_CALIBRATION_WINDOW_S, 0.5);
        let samples = [
            (0.0, 1.70),
            (0.4, 1.54),
            (0.5, 1.50),
            (0.9, 1.48),
            (1.0, 1.60),
        ];
        // Only samples within 0.5 s of now (0.5, 0.9, 1.0) are averaged.
        let avg = average_height_in_window(&samples, 1.0, AUTO_CALIBRATION_WINDOW_S)
            .expect("samples inside window");
        assert_close(avg, (1.50 + 1.48 + 1.60) / 3.0, 1e-5);
        // A sample exactly at the window boundary is included; older/ future are not.
        let boundary = average_height_in_window(&[(0.5, 1.0)], 1.0, 0.5).expect("boundary");
        assert_close(boundary, 1.0, 1e-6);
        assert_eq!(average_height_in_window(&[(0.0, 1.0)], 1.0, 0.5), None);
        assert_eq!(average_height_in_window(&[(1.1, 1.0)], 1.0, 0.5), None);
        assert_eq!(average_height_in_window(&[(f32::NAN, 1.6)], 1.0, 0.5), None);
        assert_eq!(average_height_in_window(&samples, f32::NAN, 0.5), None);
        assert_eq!(average_height_in_window(&samples, 1.0, -0.5), None);

        // AutoCalibration.getPlayerHeight: seated always 1.52; standing uses manual height.
        assert_eq!(calibrated_player_height(true, Some(1.8)), 1.52);
        assert_eq!(calibrated_player_height(false, None), 1.52);
        assert_close(calibrated_player_height(false, Some(1.71)), 1.71, 1e-6);
        assert_eq!(calibrated_player_height(false, Some(f32::NAN)), 1.52);
    }

    #[test]
    fn fov_reduction_fades_in_with_speed_and_clamps() {
        let base = 100.0f32;
        // Still or not moving: unchanged.
        assert_eq!(fov_reduction(base, 0.0, true), base);
        assert_eq!(fov_reduction(base, 5.0, false), base);
        assert_eq!(fov_reduction(base, f32::NAN, true), base);
        // Saturation at the full-speed constant removes the default strength.
        assert_close(
            fov_reduction(base, FOV_REDUCTION_FULL_SPEED, true),
            base * (1.0 - FOV_REDUCTION_STRENGTH),
            1e-4,
        );
        assert_close(
            fov_reduction(base, 1000.0, true),
            base * (1.0 - FOV_REDUCTION_STRENGTH),
            1e-4,
        );
        // Infinite speed saturates the reduction just like any finite speed past full speed.
        assert_close(
            fov_reduction(base, f32::INFINITY, true),
            base * (1.0 - FOV_REDUCTION_STRENGTH),
            1e-4,
        );
        assert_close(
            fov_reduction_amount(f32::INFINITY, true, 1.0, 1.0),
            1.0 - FOV_REDUCTION_MIN_SCALE,
            1e-4,
        );
        // Hard floor: even an extreme strength keeps at least the minimum scale.
        assert_close(
            fov_reduction_with(base, 1000.0, true, 1.0, 1.0),
            base * FOV_REDUCTION_MIN_SCALE,
            1e-4,
        );
        // Monotonic with speed, smooth near rest, and symmetric in speed sign.
        let speeds = [0.5, 1.0, 2.0, 3.5, 5.612];
        let values: Vec<f32> = speeds
            .iter()
            .map(|&speed| fov_reduction(base, speed, true))
            .collect();
        for pair in values.windows(2) {
            assert!(pair[1] < pair[0], "{values:?}");
        }
        assert!(values[0] < base);
        let near_rest = fov_reduction_amount(0.1, true, 0.25, 5.612);
        assert!(near_rest > 0.0);
        assert!(near_rest < 0.25 * (0.1 / 5.612));
        assert_eq!(
            fov_reduction(base, 2.0, true),
            fov_reduction(base, -2.0, true)
        );
        // Invalid angles, strengths and full speeds are safe.
        assert_eq!(fov_reduction(0.0, 5.0, true), 0.0);
        assert_eq!(fov_reduction(-10.0, 5.0, true), 0.0);
        assert_eq!(fov_reduction(f32::NAN, 5.0, true), 0.0);
        assert_eq!(fov_reduction_with(base, 5.0, true, 0.0, 5.0), base);
        assert_eq!(fov_reduction_with(base, 5.0, true, f32::NAN, 5.0), base);
        assert!(fov_reduction_with(base, 5.612, true, 0.25, f32::NAN) < base);
        assert!(fov_reduction_with(base, 5.612, true, 0.25, -1.0) < base);
        // Never enlarges FOV even with negative strength.
        assert_eq!(fov_reduction_with(base, 5.0, true, -2.0, 5.0), base);
        assert_eq!(fov_reduction_amount(2.0, false, 0.25, 5.612), 0.0);
        assert_eq!(
            fov_reduction_amount(2.0, true, 0.25, 0.0),
            fov_reduction_amount(2.0, true, 0.25, FOV_REDUCTION_FULL_SPEED)
        );
    }

    #[test]
    fn walk_in_place_detector_counts_hysteresis_filtered_steps() {
        let config = WalkInPlaceConfig {
            min_amplitude: 0.04,
            hysteresis: 0.01,
            min_step_interval_s: 0.2,
        };
        let mut detector = WalkInPlaceDetector::new(config);
        let dt = 0.05;
        // Small jitter around the baseline never arms a step.
        for height in [1.00, 1.02, 0.99, 1.021, 1.0, 1.03, 0.995] {
            assert!(!detector.update(height, dt), "jitter at {height}");
        }
        // A full rise above the low arms the detector; a drop below
        // min_amplitude - hysteresis counts exactly one step.
        assert!(!detector.update(1.0, dt));
        assert!(!detector.update(1.02, dt));
        assert!(!detector.update(1.041, dt));
        // Drop not big enough (only 0.02) does not count.
        assert!(!detector.update(1.021, dt));
        // A slight rebound does not reset the peak; dropping enough then counts.
        assert!(!detector.update(1.045, dt));
        assert!(detector.update(1.0, dt));
        assert_eq!(detector.step_count(), 1);
        // Noise around the low point cannot double-count without a fresh full rise.
        assert!(!detector.update(1.01, dt));
        assert!(!detector.update(0.99, dt));
        assert!(!detector.update(1.02, dt));
        assert_eq!(detector.step_count(), 1);

        // Cooldown: a rapid oscillation before the interval is not counted.
        let mut fast = WalkInPlaceDetector::new(WalkInPlaceConfig {
            min_amplitude: 0.02,
            hysteresis: 0.0,
            min_step_interval_s: 0.5,
        });
        let mut counted = 0;
        for _ in 0..4 {
            fast.update(0.0, 0.05);
            if fast.update(0.03, 0.05) {
                counted += 1;
            }
            if fast.update(0.0, 0.05) {
                counted += 1;
            }
        }
        assert_eq!(counted, 1);
        assert_eq!(fast.step_count(), counted);
        let before = fast.step_count();
        // Wait past the cooldown, then complete a full cycle.
        for _ in 0..10 {
            fast.update(0.0, 0.05);
        }
        assert!(!fast.update(0.03, 0.05));
        assert!(fast.update(0.0, 0.05));
        assert_eq!(fast.step_count(), before + 1);
        fast.reset();
        assert_eq!(fast.step_count(), 0);
        // Non-finite input is ignored.
        let mut invalid = WalkInPlaceDetector::default();
        assert!(!invalid.update(f32::NAN, 0.1));
        assert!(!invalid.update(1.0, f32::NAN));
        assert_eq!(invalid.step_count(), 0);
        // Sanitize keeps hysteresis below the amplitude.
        let mut sanitized = WalkInPlaceConfig {
            min_amplitude: -1.0,
            hysteresis: 99.0,
            min_step_interval_s: f32::NAN,
        };
        sanitized.sanitize();
        assert_eq!(sanitized.min_amplitude, 0.005);
        assert!(sanitized.hysteresis <= sanitized.min_amplitude * 0.9 + 1e-6);
        assert_eq!(sanitized.min_step_interval_s, 0.2);
    }

    #[test]
    fn comfort_mode_names_and_calibrated_height() {
        for (raw, expected) in [
            ("standing", ComfortMode::Standing),
            (" Standing ", ComfortMode::Standing),
            ("stand", ComfortMode::Standing),
            ("seated", ComfortMode::Seated),
            ("SEATED", ComfortMode::Seated),
            ("sit", ComfortMode::Seated),
            ("unknown", ComfortMode::Standing),
        ] {
            let json = serde_json::to_string(raw).expect("encode mode string");
            let parsed: ComfortMode = serde_json::from_str(&json).expect("decode mode");
            assert_eq!(parsed, expected, "raw {raw:?}");
            assert_eq!(
                parsed.as_str(),
                serde_json::to_value(parsed).unwrap().as_str().unwrap()
            );
        }
        assert!(!ComfortMode::Standing.is_seated());
        assert!(ComfortMode::Standing.allows_roomscale());
        assert!(ComfortMode::Seated.is_seated());
        assert!(!ComfortMode::Seated.allows_roomscale());
        assert_eq!(ComfortMode::Seated.to_string(), "seated");
        assert_eq!(SEATED_EYE_HEIGHT, 1.52);
        assert_close(calibrated_eye_height(1.5, 0.12), 1.62, 1e-6);
        assert_eq!(calibrated_eye_height(f32::NAN, 0.5), 0.0);
        assert_eq!(calibrated_eye_height(1.5, f32::NAN), 1.5);
    }
}
