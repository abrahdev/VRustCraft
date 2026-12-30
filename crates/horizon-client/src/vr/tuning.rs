//! Live-editable VR calibration values (`vr-tuning.json`).
//!
//! Visual offsets that are quicker to tune in the headset than by rebuilding (wrist hotbar
//! placement, menu panel distance/height, eye-height bias and optional world-scale override)
//! live here. On Android the file sits next to the import inbox in the app's external files
//! folder (`/sdcard/Android/data/<package>/files/vr-tuning.json`) so it can be pulled and
//! pushed with `adb`; the VR loop re-reads it while the game is running and applies changes
//! on the next frame.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::vr::frame::VR_UI_QUAD_OFFSET;

/// Default wrist-HUD anchor in left-controller local space (metres).
pub const WRIST_OFFSET_DEFAULT: [f32; 3] = [-0.025, 0.07, 0.11];

/// Live-tunable VR visual values. Missing JSON fields keep their defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrTuning {
    /// Left-controller-local anchor of the wrist HUD / forearm menu (metres).
    pub wrist_offset: [f32; 3],
    /// Extra wrist-HUD rotation in degrees: `[pitch_x, yaw_y, roll_z]` in controller space.
    pub wrist_rotation_deg: [f32; 3],
    /// Head-local menu panel centre offset in metres: `[x, y, z]` (`z` negative is forward).
    pub ui_offset_m: [f32; 3],
    /// Override the standing "Player Height" input (metres) without editing `vr.json`.
    pub standing_eye_height: Option<f32>,
    /// Override the seated eye-height preset (metres).
    pub seated_eye_height: Option<f32>,
    /// Extra additive camera-height bias (metres) for quick tuning.
    pub eye_offset_m: f32,
    /// Extra additive bias while in Seated mode (metres).
    pub seated_eye_offset_m: f32,
    /// Optional world-scale override (`0.1..=20`); `null` uses `vr.json`.
    pub world_scale_override: Option<f32>,
}

impl Default for VrTuning {
    fn default() -> Self {
        Self {
            wrist_offset: WRIST_OFFSET_DEFAULT,
            wrist_rotation_deg: [0.0; 3],
            ui_offset_m: VR_UI_QUAD_OFFSET,
            standing_eye_height: None,
            seated_eye_height: None,
            eye_offset_m: 0.0,
            seated_eye_offset_m: 0.0,
            world_scale_override: None,
        }
    }
}

fn finite_array(value: [f32; 3], default: [f32; 3]) -> [f32; 3] {
    if value.iter().all(|v| v.is_finite()) {
        value
    } else {
        default
    }
}

impl VrTuning {
    /// Clamp values into sane headset ranges and repair non-finite fields.
    pub fn sanitize(&mut self) {
        self.wrist_offset = finite_array(self.wrist_offset, WRIST_OFFSET_DEFAULT);
        for v in &mut self.wrist_offset {
            *v = v.clamp(-0.5, 0.5);
        }
        self.wrist_rotation_deg = finite_array(self.wrist_rotation_deg, [0.0; 3]);
        for v in &mut self.wrist_rotation_deg {
            *v = v.clamp(-180.0, 180.0);
        }
        self.ui_offset_m = finite_array(self.ui_offset_m, VR_UI_QUAD_OFFSET);
        self.ui_offset_m[0] = self.ui_offset_m[0].clamp(-1.0, 1.0);
        self.ui_offset_m[1] = self.ui_offset_m[1].clamp(-1.0, 1.0);
        self.ui_offset_m[2] = self.ui_offset_m[2].clamp(-4.0, -0.35);
        self.standing_eye_height = self
            .standing_eye_height
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(1.0, 2.5));
        self.seated_eye_height = self
            .seated_eye_height
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.5, 2.5));
        self.eye_offset_m = if self.eye_offset_m.is_finite() {
            self.eye_offset_m.clamp(-0.8, 0.8)
        } else {
            0.0
        };
        self.seated_eye_offset_m = if self.seated_eye_offset_m.is_finite() {
            self.seated_eye_offset_m.clamp(-0.8, 0.8)
        } else {
            0.0
        };
        self.world_scale_override = self
            .world_scale_override
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.1, 20.0));
    }

    /// Parse and sanitize one tuning file.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut tuning: Self =
            serde_json::from_str(text).map_err(|error| format!("invalid JSON: {error}"))?;
        tuning.sanitize();
        Ok(tuning)
    }

    /// Pretty JSON for the default file.
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Read `path`, or write the defaults there when the file does not exist yet. A malformed
    /// file logs a warning and keeps the defaults.
    pub fn load_or_create(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => match Self::parse(&text) {
                Ok(tuning) => tuning,
                Err(error) => {
                    log::warn!("VR tuning {}: {error}; using defaults", path.display());
                    Self::default()
                }
            },
            Err(error) => {
                let tuning = Self::default();
                if error.kind() == std::io::ErrorKind::NotFound {
                    if let Some(parent) = path.parent()
                        && let Err(write) = std::fs::create_dir_all(parent)
                    {
                        log::warn!("VR tuning {}: {write}", parent.display());
                    }
                    if let Err(write) = std::fs::write(path, tuning.to_json_pretty()) {
                        log::warn!("VR tuning could not create {}: {write}", path.display());
                    } else {
                        log::info!("VR tuning created {}", path.display());
                    }
                } else {
                    log::warn!("VR tuning {}: {error}; using defaults", path.display());
                }
                tuning
            }
        }
    }

    /// Head-local menu panel offset in metres.
    pub fn ui_offset(&self) -> [f32; 3] {
        self.ui_offset_m
    }
}

/// Where the live tuning file lives. On Android it is beside the external import inbox
/// (`/sdcard/Android/data/<package>/files/vr-tuning.json`), otherwise in the game home.
pub fn tuning_path() -> PathBuf {
    for dir in crate::import::inbox_dirs() {
        if dir.file_name().is_some_and(|name| name == "import")
            && let Some(parent) = dir.parent()
        {
            return parent.join("vr-tuning.json");
        }
    }
    crate::logging::game_home().join("vr-tuning.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juicy_values_are_clamped_and_missing_fields_keep_defaults() {
        let mut tuning = VrTuning::parse(
            r#"{"wrist_offset": [9.0, -9.0, 0.2], "ui_offset_m": [0.0, -0.1, 5.0], "eye_offset_m": 3.0, "world_scale_override": 100.0}"#,
        )
        .expect("valid tuning");
        assert_eq!(tuning.wrist_offset, [0.5, -0.5, 0.2]);
        assert_eq!(tuning.ui_offset_m, [0.0, -0.1, -0.35]);
        assert_eq!(tuning.eye_offset_m, 0.8);
        assert_eq!(tuning.world_scale_override, Some(20.0));
        assert_eq!(tuning.wrist_rotation_deg, [0.0; 3]);
    }

    #[test]
    fn defaults_are_valid_and_round_trip() {
        let tuning = VrTuning::default();
        assert_eq!(VrTuning::parse(&tuning.to_json_pretty()).unwrap(), tuning);
    }
}
