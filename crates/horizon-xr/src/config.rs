//! Persistent VR configuration (`vr.json`) and its validation.
//!
//! Loading is total for callers: a missing file yields the defaults, malformed JSON or an
//! I/O failure returns [`ConfigError`], and no parsing path panics. Values read from disk
//! are clamped into their supported ranges by [`VrConfig::sanitize`].

use std::fs;
use std::path::Path;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::comfort::{
    ComfortMode, SEATED_EYE_HEIGHT, WalkInPlaceConfig, WalkInPlaceDetector, calibrate_floor,
    calibrated_eye_height, fov_reduction_with, vignette_intensity,
};
use crate::input::InputConfig;
use crate::locomotion::{
    LocomotionConfig, TeleportDestination, TeleportError, TeleportHit, plan_flat_teleport,
    plan_teleport,
};
use crate::math::EYE_HEIGHT;

/// Inclusive limit for stored per-mode floor calibration offsets.
const FLOOR_HEIGHT_OFFSET_MIN: f32 = -2.0;
const FLOOR_HEIGHT_OFFSET_MAX: f32 = 2.0;

/// Comfort options, matching the fields of the comfort helpers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComfortConfig {
    /// Snap-turn step in degrees.
    pub snap_turn_degrees: f32,
    /// Stick magnitude that triggers a snap turn.
    pub snap_turn_threshold: f32,
    /// Stick magnitude at or below which the snap detector re-arms.
    pub snap_turn_release: f32,
    /// Use smooth turn instead of snap turn on the right stick.
    pub smooth_turn: bool,
    /// Smooth-turn speed in degrees per second.
    pub smooth_turn_speed_deg_s: f32,
    /// Draw the comfort vignette while turning artificially.
    pub vignette: bool,
    /// Maximum vignette strength (0..=1).
    pub vignette_strength: f32,
    /// Use arc teleport locomotion.
    pub teleport: bool,
    /// Standing-mode calibration offset added to the tracked eye height, in blocks/metres.
    pub floor_height_offset: f32,
    /// Seated-mode calibration offset added to the tracked eye height, in blocks/metres.
    pub seated_floor_height_offset: f32,
    /// Standing roomscale or seated/desktop-style setup.
    pub mode: ComfortMode,
    /// Allow the floor/origin height to be offset and reset.
    pub allow_origin_offset: bool,
    /// Target eye height for standing mode calibration, in blocks/metres.
    pub standing_eye_height: f32,
    /// Target eye height for seated mode calibration, in blocks/metres.
    pub seated_eye_height: f32,
    /// Shrink the FOV dynamically while moving artificially.
    pub fov_reduction: bool,
    /// Maximum fraction of the FOV removed at full speed (`0..=0.75`).
    pub fov_reduction_strength: f32,
    /// Speed at which FOV reduction saturates, in blocks/s.
    pub fov_reduction_full_speed: f32,
    /// Maximum arc teleport distance, in blocks.
    pub teleport_max_distance: f32,
    /// Follow the arc's vertical movement when teleporting.
    pub simulate_falling: bool,
    /// Walk-in-place head-bob detector tuning.
    pub walk_in_place: WalkInPlaceConfig,
}

impl Default for ComfortConfig {
    fn default() -> Self {
        Self {
            snap_turn_degrees: 30.0,
            snap_turn_threshold: 0.6,
            snap_turn_release: 0.25,
            smooth_turn: false,
            smooth_turn_speed_deg_s: 120.0,
            vignette: true,
            vignette_strength: 0.75,
            teleport: false,
            floor_height_offset: 0.0,
            seated_floor_height_offset: 0.0,
            mode: ComfortMode::Standing,
            allow_origin_offset: true,
            standing_eye_height: EYE_HEIGHT,
            seated_eye_height: SEATED_EYE_HEIGHT,
            fov_reduction: true,
            fov_reduction_strength: 0.25,
            fov_reduction_full_speed: 5.612,
            teleport_max_distance: 20.0,
            simulate_falling: true,
            walk_in_place: WalkInPlaceConfig::default(),
        }
    }
}

impl ComfortConfig {
    pub fn sanitize(&mut self) {
        self.snap_turn_degrees = sanitize_range(self.snap_turn_degrees, 30.0, 5.0, 90.0);
        self.snap_turn_threshold = sanitize_range(self.snap_turn_threshold, 0.6, 0.1, 1.0);
        self.snap_turn_release = sanitize_range(
            self.snap_turn_release,
            0.25,
            0.0,
            (self.snap_turn_threshold - 0.05).max(0.0),
        );
        self.smooth_turn_speed_deg_s =
            sanitize_range(self.smooth_turn_speed_deg_s, 120.0, 10.0, 720.0);
        self.vignette_strength = sanitize_range(self.vignette_strength, 0.75, 0.0, 1.0);
        self.floor_height_offset = sanitize_range(
            self.floor_height_offset,
            0.0,
            FLOOR_HEIGHT_OFFSET_MIN,
            FLOOR_HEIGHT_OFFSET_MAX,
        );
        self.seated_floor_height_offset = sanitize_range(
            self.seated_floor_height_offset,
            0.0,
            FLOOR_HEIGHT_OFFSET_MIN,
            FLOOR_HEIGHT_OFFSET_MAX,
        );
        self.standing_eye_height = sanitize_range(self.standing_eye_height, EYE_HEIGHT, 1.0, 2.5);
        self.seated_eye_height =
            sanitize_range(self.seated_eye_height, SEATED_EYE_HEIGHT, 0.5, 2.5);
        self.fov_reduction_strength = sanitize_range(self.fov_reduction_strength, 0.25, 0.0, 0.75);
        self.fov_reduction_full_speed =
            sanitize_range(self.fov_reduction_full_speed, 5.612, 0.5, 20.0);
        self.teleport_max_distance = sanitize_range(self.teleport_max_distance, 20.0, 1.0, 64.0);
        self.walk_in_place.sanitize();
    }

    /// Comfort vignette strength for a turn rate, honoring `vignette`/`vignette_strength`.
    pub fn vignette_for_turn(&self, turn_rate_dps: f32) -> f32 {
        vignette_intensity(turn_rate_dps, self.vignette, self.vignette_strength)
    }

    /// Applies the configured FOV reduction to a base FOV angle in degrees.
    pub fn fov_angle(&self, base_angle_deg: f32, speed: f32, moving: bool) -> f32 {
        if !base_angle_deg.is_finite() || base_angle_deg <= 0.0 {
            return 0.0;
        }
        if !self.fov_reduction {
            return base_angle_deg;
        }
        fov_reduction_with(
            base_angle_deg,
            speed,
            moving,
            self.fov_reduction_strength,
            self.fov_reduction_full_speed,
        )
    }

    /// Target eye height for the active [`ComfortMode`].
    pub fn target_eye_height(&self) -> f32 {
        match self.mode {
            ComfortMode::Standing => self.standing_eye_height,
            ComfortMode::Seated => self.seated_eye_height,
        }
    }

    /// Calibrated in-game eye height for a measured tracked eye height.
    ///
    /// Standing mode uses `floor_height_offset`; seated mode uses
    /// `seated_floor_height_offset`, so calibrating one mode does not leak into the other.
    pub fn calibrated_eye_height(&self, measured_eye_height: f32) -> f32 {
        let offset = match self.mode {
            ComfortMode::Standing => self.floor_height_offset,
            ComfortMode::Seated => self.seated_floor_height_offset,
        };
        calibrated_eye_height(measured_eye_height, offset)
    }

    /// Resets the origin height so a measured tracked eye height reaches
    /// [`Self::target_eye_height`] for the active mode, storing the offset in
    /// `floor_height_offset` (standing) or `seated_floor_height_offset` (seated).
    ///
    /// Returns the new offset, or `None` when `allow_origin_offset` is off, the measurement is
    /// invalid, or the required offset lies outside the supported `-2..=2` range (the stored
    /// offsets are left unchanged rather than accepting an offset that cannot reach the target).
    pub fn reset_origin(&mut self, measured_eye_height: f32) -> Option<f32> {
        if !self.allow_origin_offset || !measured_eye_height.is_finite() {
            return None;
        }
        let target = self.target_eye_height();
        if !target.is_finite() {
            return None;
        }
        let offset = calibrate_floor(measured_eye_height, target);
        if !offset.is_finite()
            || !(FLOOR_HEIGHT_OFFSET_MIN..=FLOOR_HEIGHT_OFFSET_MAX).contains(&offset)
        {
            return None;
        }
        if (calibrated_eye_height(measured_eye_height, offset) - target).abs() > 1e-4 {
            return None;
        }
        match self.mode {
            ComfortMode::Standing => self.floor_height_offset = offset,
            ComfortMode::Seated => self.seated_floor_height_offset = offset,
        }
        Some(offset)
    }

    /// Creates a walk-in-place detector configured from this profile.
    pub fn walk_in_place_detector(&self) -> WalkInPlaceDetector {
        WalkInPlaceDetector::new(self.walk_in_place)
    }

    /// Traces a teleport arc under this profile's `teleport`, distance and falling options.
    ///
    /// Returns [`TeleportError::Disabled`] when `teleport` is off. With `simulate_falling` on
    /// this is a gravity-bent arc resolved by [`plan_teleport`]. With `simulate_falling` off it
    /// traces a flat horizontal ray (direction projected onto the XZ plane) without gravity or
    /// an implicit floor impact, keeping the vertical coordinate at `origin.y`; in open air the
    /// ray lands at `teleport_max_distance`.
    pub fn teleport_plan<F>(
        &self,
        origin: Vec3,
        direction: Vec3,
        gravity: f32,
        dt: f32,
        collide: F,
    ) -> Result<TeleportDestination, TeleportError>
    where
        F: FnMut(Vec3, Vec3) -> Option<TeleportHit>,
    {
        if !self.teleport {
            return Err(TeleportError::Disabled);
        }
        if self.simulate_falling {
            plan_teleport(
                origin,
                direction,
                self.teleport_max_distance,
                gravity,
                dt,
                collide,
            )
        } else {
            plan_flat_teleport(origin, direction, self.teleport_max_distance, dt, collide)
        }
    }
}

/// The complete persistent VR configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrConfig {
    /// Per-eye render target scale, `0.5..=1.0` (default `0.8`).
    pub eye_resolution_scale: f32,
    /// Headset refresh rate in Hz; supports `72` (default) and `90`.
    pub refresh_hz: u32,
    /// Chunk render distance for VR, `2..=32` (default `6`).
    pub render_distance_chunks: u32,
    pub comfort: ComfortConfig,
    /// Foveation level, `0..=3` (default `0`, off).
    pub foveation_level: u8,
    pub input: InputConfig,
    /// Locomotion speeds, acceleration and auto-sprint tuning.
    pub locomotion: LocomotionConfig,
    /// Display mode: `"vr"` (default), `"flat"` or `"2d"`; unknown or empty values sanitize
    /// to `"vr"`.
    pub display_mode: String,
}

impl Default for VrConfig {
    fn default() -> Self {
        Self {
            eye_resolution_scale: 0.8,
            refresh_hz: 72,
            render_distance_chunks: 6,
            comfort: ComfortConfig::default(),
            foveation_level: 0,
            input: InputConfig::default(),
            locomotion: LocomotionConfig::default(),
            display_mode: "vr".to_string(),
        }
    }
}

impl VrConfig {
    /// Clamps every numeric field into its supported range and repairs non-finite values.
    pub fn sanitize(&mut self) {
        self.eye_resolution_scale = sanitize_range(self.eye_resolution_scale, 0.8, 0.5, 1.0);
        // Only 72 and 90 Hz are offered; snap anything else to the nearest supported mode.
        self.refresh_hz = if self.refresh_hz >= 81 { 90 } else { 72 };
        self.render_distance_chunks = self.render_distance_chunks.clamp(2, 32);
        self.comfort.sanitize();
        self.foveation_level = self.foveation_level.min(3);
        self.input.sanitize();
        self.locomotion.sanitize();
        let mode = self.display_mode.trim().to_ascii_lowercase();
        self.display_mode = match mode.as_str() {
            "vr" => "vr".to_string(),
            "flat" => "flat".to_string(),
            "2d" => "2d".to_string(),
            _ => "vr".to_string(),
        };
    }

    /// Parses JSON, filling missing fields from the defaults and sanitizing the result.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut config: Self = serde_json::from_str(text)?;
        config.sanitize();
        Ok(config)
    }

    /// Pretty-prints the configuration as JSON.
    pub fn to_json_pretty(&self) -> Result<String, ConfigError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Loads and sanitizes `path`, returning the defaults when the file does not exist.
    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    /// Writes pretty JSON to `path`, creating its parent directories when needed.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let json = self.to_json_pretty()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        fs::write(path, json).map_err(|source| ConfigError::Io {
            path: path.display().to_string(),
            source,
        })
    }
}

fn sanitize_range(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// Errors from loading, parsing or saving [`VrConfig`].
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to access config file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid config JSON: {0}")]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        path.push(format!(
            "horizon-xr-{}-{}-{}",
            std::process::id(),
            name,
            stamp
        ));
        path.push("vr.json");
        path
    }

    #[test]
    fn defaults_match_the_vr_profile() {
        let config = VrConfig::default();
        assert_eq!(config.eye_resolution_scale, 0.8);
        assert_eq!(config.refresh_hz, 72);
        assert_eq!(config.render_distance_chunks, 6);
        assert_eq!(config.foveation_level, 0);
        assert_eq!(config.display_mode, "vr");
        let comfort = &config.comfort;
        assert_eq!(comfort.snap_turn_degrees, 30.0);
        assert_eq!(comfort.snap_turn_threshold, 0.6);
        assert_eq!(comfort.snap_turn_release, 0.25);
        assert!(!comfort.smooth_turn);
        assert_eq!(comfort.smooth_turn_speed_deg_s, 120.0);
        assert!(comfort.vignette);
        assert_eq!(comfort.vignette_strength, 0.75);
        assert!(!comfort.teleport);
        assert_eq!(comfort.floor_height_offset, 0.0);
        assert_eq!(comfort.seated_floor_height_offset, 0.0);
        assert_eq!(comfort.mode, ComfortMode::Standing);
        assert!(comfort.allow_origin_offset);
        assert_eq!(comfort.standing_eye_height, 1.62);
        assert_eq!(comfort.seated_eye_height, 1.52);
        assert!(comfort.fov_reduction);
        assert_eq!(comfort.fov_reduction_strength, 0.25);
        assert_eq!(comfort.fov_reduction_full_speed, 5.612);
        assert_eq!(comfort.teleport_max_distance, 20.0);
        assert!(comfort.simulate_falling);
        assert_eq!(comfort.walk_in_place, WalkInPlaceConfig::default());
        assert_eq!(config.input, InputConfig::default());
        assert_eq!(config.locomotion, LocomotionConfig::default());
    }

    #[test]
    fn parse_fills_defaults_and_clamps_out_of_range_values() {
        let partial = VrConfig::parse(r#"{"refresh_hz": 90, "comfort": {"smooth_turn": true}}"#)
            .expect("valid partial config");
        assert_eq!(partial.refresh_hz, 90);
        assert!(partial.comfort.smooth_turn);
        assert_eq!(partial.comfort.snap_turn_degrees, 30.0);
        assert_eq!(partial.eye_resolution_scale, 0.8);
        assert_eq!(partial.display_mode, "vr");

        let clamped = VrConfig::parse(
            r#"{
                "eye_resolution_scale": 2.0,
                "refresh_hz": 60,
                "render_distance_chunks": 0,
                "foveation_level": 9,
                "comfort": {
                    "snap_turn_degrees": 1000.0,
                    "snap_turn_threshold": 2.0,
                    "snap_turn_release": 2.0,
                    "smooth_turn_speed_deg_s": 0.0,
                    "vignette_strength": -1.0,
                    "floor_height_offset": 100.0,
                    "mode": "seated",
                    "standing_eye_height": 10.0,
                    "seated_eye_height": 0.1,
                    "fov_reduction_strength": 2.0,
                    "fov_reduction_full_speed": 0.0,
                    "teleport_max_distance": 1000.0,
                    "walk_in_place": {
                        "min_amplitude": 5.0,
                        "hysteresis": 4.0,
                        "min_step_interval_s": 100.0
                    }
                },
                "input": {"deadzone": 2.0, "trigger_threshold": 0.0},
                "locomotion": {
                    "walk_speed": 100.0,
                    "sprint_speed": -5.0,
                    "acceleration": 0.0,
                    "deceleration": 1000.0,
                    "sprint_threshold": 0.0
                },
                "display_mode": "  "
            }"#,
        )
        .expect("valid clamped config");
        assert_eq!(clamped.eye_resolution_scale, 1.0);
        assert_eq!(clamped.refresh_hz, 72);
        assert_eq!(clamped.render_distance_chunks, 2);
        assert_eq!(clamped.foveation_level, 3);
        assert_eq!(clamped.comfort.snap_turn_degrees, 90.0);
        assert_eq!(clamped.comfort.snap_turn_threshold, 1.0);
        assert_eq!(clamped.comfort.snap_turn_release, 0.95);
        assert_eq!(clamped.comfort.smooth_turn_speed_deg_s, 10.0);
        assert_eq!(clamped.comfort.vignette_strength, 0.0);
        assert_eq!(clamped.comfort.floor_height_offset, 2.0);
        assert_eq!(clamped.comfort.mode, ComfortMode::Seated);
        assert_eq!(clamped.comfort.standing_eye_height, 2.5);
        assert_eq!(clamped.comfort.seated_eye_height, 0.5);
        assert_eq!(clamped.comfort.fov_reduction_strength, 0.75);
        assert_eq!(clamped.comfort.fov_reduction_full_speed, 0.5);
        assert_eq!(clamped.comfort.teleport_max_distance, 64.0);
        assert_eq!(clamped.comfort.walk_in_place.min_amplitude, 0.5);
        assert_eq!(clamped.comfort.walk_in_place.hysteresis, 0.45);
        assert_eq!(clamped.comfort.walk_in_place.min_step_interval_s, 2.0);
        assert_eq!(clamped.input.deadzone, 0.9);
        assert_eq!(clamped.input.trigger_threshold, 0.01);
        assert_eq!(clamped.locomotion.walk_speed, 10.0);
        assert_eq!(clamped.locomotion.sprint_speed, 10.0);
        assert_eq!(clamped.locomotion.acceleration, 0.5);
        assert_eq!(clamped.locomotion.deceleration, 200.0);
        assert_eq!(clamped.locomotion.sprint_threshold, 0.5);
        assert_eq!(clamped.display_mode, "vr");

        let low = VrConfig::parse(
            r#"{"eye_resolution_scale": 0.1, "refresh_hz": 120, "render_distance_chunks": 1000, "foveation_level": 0, "comfort": {"snap_turn_release": 0.8}}"#,
        )
        .expect("valid low config");
        assert_eq!(low.eye_resolution_scale, 0.5);
        assert_eq!(low.refresh_hz, 90);
        assert_eq!(low.render_distance_chunks, 32);
        // Release stays strictly below the 0.6 default threshold so hysteresis cannot chatter.
        assert!((low.comfort.snap_turn_release - 0.55).abs() < 1e-6);
        assert!(VrConfig::parse("{ not json").is_err());
    }

    #[test]
    fn config_overrides_reach_input_bindings() {
        let config = VrConfig::parse(
            r#"{
                "input": {
                    "bindings": {
                        "a": "use",
                        "right_trigger": "jump"
                    }
                }
            }"#,
        )
        .expect("valid nested config");
        assert_eq!(config.input.bindings.a, Some(crate::input::GameAction::Use));
        assert_eq!(
            config.input.bindings.right_trigger,
            Some(crate::input::GameAction::Jump)
        );
        assert_eq!(
            config.input.bindings.b,
            Some(crate::input::GameAction::Sneak)
        );
        assert_eq!(
            config.input.action_bits(
                &crate::input::VrInputFrame::default()
                    .with_pressed(crate::input::VrHand::Right, crate::input::VrButton::A)
            ),
            crate::input::GameAction::Use.bit()
        );
    }

    #[test]
    fn display_mode_accepts_only_known_modes_and_falls_back_to_vr() {
        for (raw, expected) in [
            ("vr", "vr"),
            (" VR ", "vr"),
            ("flat", "flat"),
            ("Flat", "flat"),
            ("2d", "2d"),
            ("2D", "2d"),
            ("", "vr"),
            ("   ", "vr"),
            ("sideways", "vr"),
            ("stereo", "vr"),
        ] {
            let json = format!(
                r#"{{"display_mode": {}}}"#,
                serde_json::to_string(raw).expect("encode raw mode")
            );
            let config = VrConfig::parse(&json).expect("valid display mode config");
            assert_eq!(config.display_mode, expected, "raw {raw:?}");
        }
        let mut config = VrConfig {
            display_mode: "unknown".to_string(),
            ..VrConfig::default()
        };
        config.sanitize();
        assert_eq!(config.display_mode, "vr");
    }

    #[test]
    fn json_round_trip_and_files() {
        let comfort = crate::config::ComfortConfig {
            smooth_turn: true,
            vignette_strength: 0.5,
            floor_height_offset: -0.1,
            seated_floor_height_offset: 0.05,
            mode: ComfortMode::Seated,
            teleport: true,
            teleport_max_distance: 12.0,
            fov_reduction_strength: 0.35,
            simulate_falling: false,
            ..crate::config::ComfortConfig::default()
        };
        let bindings = crate::input::ActionBindings {
            a: Some(crate::input::GameAction::Radial),
            oculus: None,
            ..crate::input::ActionBindings::default()
        };
        let input = crate::input::InputConfig {
            bindings,
            ..crate::input::InputConfig::default()
        };
        let locomotion = LocomotionConfig {
            walk_speed: 4.5,
            auto_sprint: false,
            ..LocomotionConfig::default()
        };
        let config = VrConfig {
            eye_resolution_scale: 0.65,
            refresh_hz: 90,
            render_distance_chunks: 10,
            foveation_level: 2,
            comfort,
            input,
            locomotion,
            display_mode: "vr".to_string(),
        };

        let json = config.to_json_pretty().expect("pretty JSON");
        assert!(json.contains("\"display_mode\": \"vr\""));
        assert!(json.contains("\"mode\": \"seated\""));
        let parsed = VrConfig::parse(&json).expect("re-parse JSON");
        assert_eq!(parsed, config);

        let path = temp_path("roundtrip");
        let loaded = VrConfig::load_or_default(&path).expect("missing file uses defaults");
        assert_eq!(loaded, VrConfig::default());
        config.save(&path).expect("save config");
        let reloaded = VrConfig::load_or_default(&path).expect("load saved config");
        assert_eq!(reloaded, config);
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn comfort_helpers_apply_profile_settings() {
        let mut comfort = ComfortConfig::default();
        assert_eq!(comfort.target_eye_height(), 1.62);
        comfort.mode = ComfortMode::Seated;
        assert_eq!(comfort.target_eye_height(), 1.52);
        // Reset Origin computes and stores the offset for the active mode.
        let offset = comfort.reset_origin(1.3).expect("origin allowed");
        assert!((offset - 0.22).abs() < 1e-6, "offset {offset}");
        assert_eq!(comfort.seated_floor_height_offset, offset);
        assert_eq!(comfort.floor_height_offset, 0.0);
        assert!((comfort.calibrated_eye_height(1.3) - 1.52).abs() < 1e-5);
        assert_eq!(comfort.reset_origin(f32::NAN), None);
        comfort.seated_floor_height_offset = 0.0;
        comfort.allow_origin_offset = false;
        assert_eq!(comfort.reset_origin(1.3), None);
        assert_eq!(comfort.seated_floor_height_offset, 0.0);
        comfort.allow_origin_offset = true;
        comfort.mode = ComfortMode::Standing;
        comfort.standing_eye_height = 1.7;
        let offset = comfort.reset_origin(1.6).expect("standing origin reset");
        assert!((offset - 0.1).abs() < 1e-5, "offset {offset}");
        assert_eq!(comfort.floor_height_offset, offset);

        // FOV reduction integrates the profile settings and disabled switch.
        assert_eq!(comfort.fov_angle(100.0, 0.0, true), 100.0);
        assert!(comfort.fov_angle(100.0, 5.612, true) < 100.0);
        assert!((comfort.fov_angle(100.0, f32::INFINITY, true) - 75.0).abs() < 1e-4);
        comfort.fov_reduction = false;
        assert_eq!(comfort.fov_angle(100.0, 5.612, true), 100.0);
        assert_eq!(comfort.fov_angle(f32::NAN, 5.612, true), 0.0);
        assert_eq!(comfort.vignette_for_turn(0.0), 0.0);
        assert!(comfort.vignette_for_turn(120.0) > 0.0);
        let mut detector = comfort.walk_in_place_detector();
        assert_eq!(detector.step_count(), 0);
        detector.update(1.0, 0.1);
        assert_eq!(detector.step_count(), 0);
    }

    #[test]
    fn calibration_offsets_are_per_mode_and_reject_unreachable_targets() {
        let mut comfort = ComfortConfig {
            mode: ComfortMode::Standing,
            ..ComfortConfig::default()
        };
        let standing = comfort.reset_origin(1.52).expect("standing calibration");
        assert!((standing - 0.1).abs() < 1e-5, "standing offset {standing}");
        assert!((comfort.calibrated_eye_height(1.52) - 1.62).abs() < 1e-5);
        // Switching to Seated must not keep applying the standing offset.
        comfort.mode = ComfortMode::Seated;
        assert!((comfort.calibrated_eye_height(1.52) - 1.52).abs() < 1e-5);
        let seated = comfort.reset_origin(1.3).expect("seated calibration");
        assert!((seated - 0.22).abs() < 1e-5, "seated offset {seated}");
        assert!((comfort.calibrated_eye_height(1.3) - 1.52).abs() < 1e-5);
        assert_eq!(comfort.floor_height_offset, standing);
        // Switching back restores the standing calibration.
        comfort.mode = ComfortMode::Standing;
        assert!((comfort.calibrated_eye_height(1.52) - 1.62).abs() < 1e-5);

        // Required offsets outside [-2, 2] fail without mutating stored state.
        let standing_before = comfort.floor_height_offset;
        assert_eq!(comfort.reset_origin(-0.5), None);
        assert_eq!(comfort.floor_height_offset, standing_before);
        comfort.mode = ComfortMode::Seated;
        let seated_before = comfort.seated_floor_height_offset;
        assert_eq!(comfort.reset_origin(4.0), None);
        assert_eq!(comfort.seated_floor_height_offset, seated_before);
        assert!((comfort.calibrated_eye_height(1.3) - 1.52).abs() < 1e-5);
    }

    #[test]
    fn teleport_plan_respects_profile_switch_distance_and_falling() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let direction = Vec3::Z;
        let collide = |_prev: Vec3, next: Vec3| {
            (next.z >= 2.0).then_some(TeleportHit::new(Vec3::new(next.x, 1.45, next.z), true))
        };
        let mut comfort = ComfortConfig::default();
        assert_eq!(
            comfort.teleport_plan(origin, direction, 9.8, 1.0 / 60.0, collide),
            Err(TeleportError::Disabled)
        );
        comfort.teleport = true;
        let plan = comfort
            .teleport_plan(origin, direction, 9.8, 1.0 / 60.0, collide)
            .expect("teleport plan");
        // The reported hit surface height is preserved instead of ceil-snapped.
        assert_eq!(plan.position.y, 1.45);
        assert!(plan.position.z >= 2.0);
        // simulate_falling off keeps the origin's vertical level.
        comfort.simulate_falling = false;
        let flat = comfort
            .teleport_plan(origin, direction, 9.8, 1.0 / 60.0, collide)
            .expect("flat teleport");
        assert_eq!(flat.position.y, origin.y);
        // A short max distance rejects a landing whose true 3D distance is too far.
        comfort.teleport_max_distance = 1.0;
        comfort.simulate_falling = true;
        let rejected = comfort.teleport_plan(origin, direction, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 5.0, next.z), true))
        });
        assert!(
            matches!(rejected, Err(TeleportError::TooFar { .. })),
            "{rejected:?}"
        );
    }

    #[test]
    fn teleport_plan_without_falling_traces_flat_ray_in_open_air_and_upward() {
        let mut comfort = ComfortConfig {
            teleport: true,
            simulate_falling: false,
            teleport_max_distance: 12.0,
            ..ComfortConfig::default()
        };
        let origin = Vec3::new(1.0, 8.0, 2.0);
        let collide = |_prev: Vec3, _next: Vec3| None;
        // Open air far above the old y = 0 floor: no gravity, no floor requirement.
        let flat = comfort
            .teleport_plan(origin, Vec3::Z, 9.8, 1.0 / 60.0, collide)
            .expect("open-air flat teleport");
        assert_eq!(flat.position.y, origin.y);
        assert!((flat.position.x - origin.x).abs() < 1e-4);
        assert!((flat.position.z - (origin.z + 12.0)).abs() < 1e-4);
        assert!((flat.distance - 12.0).abs() < 1e-4);
        // Looking upward (angled) still traces the horizontal projection to max distance.
        let upward = Vec3::new(0.0, 1.0, 1.0);
        let plan = comfort
            .teleport_plan(origin, upward, 9.8, 1.0 / 60.0, collide)
            .expect("upward flat teleport");
        assert_eq!(plan.position.y, origin.y);
        assert!((plan.position.x - origin.x).abs() < 1e-4);
        assert!((plan.position.z - (origin.z + 12.0)).abs() < 1e-3);
        // Negative origin is valid in flat mode too.
        let low_origin = Vec3::new(0.0, -20.0, 0.0);
        let low = comfort
            .teleport_plan(low_origin, Vec3::Z, 9.8, 1.0 / 60.0, collide)
            .expect("negative-y flat teleport");
        assert_eq!(low.position.y, -20.0);
        assert!((low.position.z - 12.0).abs() < 1e-4);
        // A straight-up aim has no horizontal projection.
        assert_eq!(
            comfort.teleport_plan(origin, Vec3::Y, 9.8, 1.0 / 60.0, collide),
            Err(TeleportError::InvalidInput)
        );
        // Collisions still apply along the flat ray; the vertical level stays origin.y.
        let hit = comfort
            .teleport_plan(origin, Vec3::Z, 9.8, 1.0 / 60.0, |_prev, next| {
                (next.z >= origin.z + 3.0)
                    .then_some(TeleportHit::new(Vec3::new(next.x, 0.5, next.z), true))
            })
            .expect("flat ray hit");
        assert_eq!(hit.position.y, origin.y);
        assert!(hit.position.z >= origin.z + 3.0);
        let rejected = comfort.teleport_plan(origin, Vec3::Z, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z >= origin.z + 3.0).then_some(TeleportHit::new(next, false))
        });
        assert_eq!(rejected, Err(TeleportError::NotLandable));
        // Non-finite hit data is rejected as invalid input.
        let invalid = comfort.teleport_plan(origin, Vec3::Z, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z >= origin.z + 3.0)
                .then_some(TeleportHit::new(Vec3::new(f32::NAN, 0.0, next.z), true))
        });
        assert_eq!(invalid, Err(TeleportError::InvalidInput));
        // Disabled still wins over the flat path.
        comfort.teleport = false;
        assert_eq!(
            comfort.teleport_plan(origin, Vec3::Z, 9.8, 1.0 / 60.0, collide),
            Err(TeleportError::Disabled)
        );
    }

    #[test]
    fn previous_version_json_without_locomotion_or_new_fields_keeps_defaults() {
        let old_json = r#"{
            "eye_resolution_scale": 0.75,
            "refresh_hz": 90,
            "render_distance_chunks": 8,
            "comfort": {
                "snap_turn_degrees": 45.0,
                "snap_turn_threshold": 0.7,
                "snap_turn_release": 0.3,
                "smooth_turn": true,
                "smooth_turn_speed_deg_s": 180.0,
                "vignette": true,
                "vignette_strength": 0.5,
                "teleport": true,
                "floor_height_offset": 0.12
            },
            "foveation_level": 1,
            "input": {
                "deadzone": 0.2,
                "trigger_threshold": 0.6,
                "sneak_toggle": false,
                "bindings": {
                    "left_stick": "move",
                    "right_stick": "turn",
                    "right_trigger": "attack",
                    "left_trigger": "use",
                    "right_grip": "use",
                    "left_grip": "sprint",
                    "a": "jump",
                    "b": "sneak",
                    "x": "drop",
                    "y": "inventory",
                    "menu": "pause",
                    "oculus": "back",
                    "right_stick_click": "sneak"
                }
            },
            "display_mode": "vr"
        }"#;
        let config = VrConfig::parse(old_json).expect("legacy vr.json parses");
        assert_eq!(config.eye_resolution_scale, 0.75);
        assert_eq!(config.refresh_hz, 90);
        assert_eq!(config.render_distance_chunks, 8);
        assert_eq!(config.foveation_level, 1);
        assert_eq!(config.display_mode, "vr");
        assert!(config.comfort.smooth_turn);
        assert_eq!(config.comfort.snap_turn_degrees, 45.0);
        assert!(config.comfort.teleport);
        assert_eq!(config.comfort.floor_height_offset, 0.12);
        // New comfort fields fall back to their defaults.
        assert_eq!(config.comfort.seated_floor_height_offset, 0.0);
        assert_eq!(config.comfort.mode, ComfortMode::Standing);
        assert!(config.comfort.allow_origin_offset);
        assert_eq!(config.comfort.standing_eye_height, 1.62);
        assert_eq!(config.comfort.seated_eye_height, 1.52);
        assert!(config.comfort.fov_reduction);
        assert_eq!(config.comfort.fov_reduction_strength, 0.25);
        assert_eq!(config.comfort.teleport_max_distance, 20.0);
        assert!(config.comfort.simulate_falling);
        assert_eq!(config.comfort.walk_in_place, WalkInPlaceConfig::default());
        // New locomotion section falls back to defaults.
        assert_eq!(config.locomotion, LocomotionConfig::default());
        // Existing input overrides survive and newly added bindings use defaults.
        assert_eq!(config.input.deadzone, 0.2);
        assert_eq!(config.input.trigger_threshold, 0.6);
        assert!(!config.input.sneak_toggle);
        assert_eq!(
            config.input.bindings.right_stick_click,
            Some(crate::input::GameAction::Sneak)
        );
        assert_eq!(
            config.input.bindings.left_stick_click,
            Some(crate::input::GameAction::Teleport)
        );
        assert_eq!(
            config.input.bindings.both_stick_clicks,
            Some(crate::input::GameAction::Radial)
        );
        // A legacy config without any new sections at all still loads.
        let sparse = VrConfig::parse(
            r#"{"comfort": {"snap_turn_degrees": 60.0}, "input": {"deadzone": 0.1}}"#,
        )
        .expect("sparse legacy config parses");
        assert_eq!(sparse.comfort.snap_turn_degrees, 60.0);
        assert_eq!(sparse.input.deadzone, 0.1);
        assert_eq!(sparse.locomotion, LocomotionConfig::default());
        assert_eq!(
            sparse.input.bindings,
            crate::input::ActionBindings::default()
        );
    }
}
