//! Persistent VR configuration (`vr.json`) and its validation.
//!
//! Loading is total for callers: a missing file yields the defaults, malformed JSON or an
//! I/O failure returns [`ConfigError`], and no parsing path panics. Values read from disk
//! are clamped into their supported ranges by [`VrConfig::sanitize`].

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::input::InputConfig;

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
    /// Calibration offset added to the tracked eye height, in blocks/metres.
    pub floor_height_offset: f32,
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
        self.floor_height_offset = sanitize_range(self.floor_height_offset, 0.0, -2.0, 2.0);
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
        assert_eq!(config.input, InputConfig::default());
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
                    "floor_height_offset": 100.0
                },
                "input": {"deadzone": 2.0, "trigger_threshold": 0.0},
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
        assert_eq!(clamped.input.deadzone, 0.9);
        assert_eq!(clamped.input.trigger_threshold, 0.01);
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
        let config = VrConfig {
            eye_resolution_scale: 0.65,
            refresh_hz: 90,
            render_distance_chunks: 10,
            foveation_level: 2,
            comfort,
            input,
            display_mode: "vr".to_string(),
        };

        let json = config.to_json_pretty().expect("pretty JSON");
        assert!(json.contains("\"display_mode\": \"vr\""));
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
}
