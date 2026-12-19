// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of `VRHotkeys.loadExternalCameraConfig`
// (`ExternalCamera.cfg`). Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! `ExternalCamera.cfg`: fixed/moving camera offsets, rotation and FOV.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::math::{Quaternion, format_float};
use crate::settings::VrSettings;

/// Error parsing an `ExternalCamera.cfg` document.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExternalCameraError {
    #[error("line {line}: key {key:?} has no '=' assignment")]
    MissingAssignment { line: usize, key: String },
    #[error("line {line}: invalid value {value:?} for {key:?}")]
    InvalidValue {
        line: usize,
        key: String,
        value: String,
    },
    #[error("line {line}: non-finite value {value:?} for {key:?}")]
    NonFiniteValue {
        line: usize,
        key: String,
        value: String,
    },
}

/// Parsed contents of `ExternalCamera.cfg`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalCameraConfig {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub rx: f32,
    pub ry: f32,
    pub rz: f32,
    pub fov: f32,
}

impl Default for ExternalCameraConfig {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
            fov: 40.0,
        }
    }
}

impl ExternalCameraConfig {
    /// Parse `ExternalCamera.cfg` text: one `key=value` line per setting,
    /// with keys `x`, `y`, `z`, `rx`, `ry`, `rz`, `fov`. Unknown keys are
    /// ignored; missing keys retain their defaults.
    ///
    /// Deliberate hardening relative to Java's `loadExternalCameraConfig`
    /// (which splits raw lines on `=`, does not trim whitespace, and accepts
    /// non-finite `Float.parseFloat` values): this parser trims key/value
    /// whitespace, rejects a known key without `=`, and rejects non-finite
    /// values with an error instead of silently poisoning camera state.
    pub fn parse_cfg(text: &str) -> Result<Self, ExternalCameraError> {
        let mut config = Self::default();
        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((raw_key, raw_value)) = line.split_once('=') else {
                if matches!(line, "x" | "y" | "z" | "rx" | "ry" | "rz" | "fov") {
                    return Err(ExternalCameraError::MissingAssignment {
                        line: line_number,
                        key: line.to_owned(),
                    });
                }
                continue;
            };
            let key = raw_key.trim();
            let value = raw_value.trim();
            let target = match key {
                "x" => &mut config.x,
                "y" => &mut config.y,
                "z" => &mut config.z,
                "rx" => &mut config.rx,
                "ry" => &mut config.ry,
                "rz" => &mut config.rz,
                "fov" => &mut config.fov,
                _ => continue,
            };
            let parsed = value
                .parse::<f32>()
                .map_err(|_| ExternalCameraError::InvalidValue {
                    line: line_number,
                    key: key.to_owned(),
                    value: value.to_owned(),
                })?;
            if !parsed.is_finite() {
                return Err(ExternalCameraError::NonFiniteValue {
                    line: line_number,
                    key: key.to_owned(),
                    value: value.to_owned(),
                });
            }
            *target = parsed;
        }
        Ok(config)
    }

    /// Serialize back to the `key=value` line format.
    pub fn to_cfg_string(&self) -> String {
        format!(
            "x={}\ny={}\nz={}\nrx={}\nry={}\nrz={}\nfov={}\n",
            format_float(self.x),
            format_float(self.y),
            format_float(self.z),
            format_float(self.rx),
            format_float(self.ry),
            format_float(self.rz),
            format_float(self.fov),
        )
    }

    /// Apply the config to settings the way `loadExternalCameraConfig` does:
    /// both fixed and moving camera offsets receive the position, both
    /// rotation quaternions receive the Euler rotation converted with
    /// `settings.external_camera_angle_order`, and `mixedRealityFov` gets
    /// `fov`.
    pub fn apply_to(&self, settings: &mut VrSettings) {
        let rotation = Quaternion::from_euler(
            self.rx,
            self.ry,
            self.rz,
            settings.external_camera_angle_order,
        );
        settings.mr_moving_cam_offset_x = self.x;
        settings.mr_moving_cam_offset_y = self.y;
        settings.mr_moving_cam_offset_z = self.z;
        settings.mr_moving_cam_offset_rot_quat = rotation;
        settings.vr_fixed_campos_x = self.x;
        settings.vr_fixed_campos_y = self.y;
        settings.vr_fixed_campos_z = self.z;
        settings.vr_fixed_camrot_quat = rotation;
        settings.mixed_reality_fov = self.fov;
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::enums::AngleOrder;

    #[test]
    fn defaults_match_java_locals() {
        let config = ExternalCameraConfig::default();
        assert_eq!(config.x, 0.0);
        assert_eq!(config.y, 0.0);
        assert_eq!(config.z, 0.0);
        assert_eq!(config.rx, 0.0);
        assert_eq!(config.ry, 0.0);
        assert_eq!(config.rz, 0.0);
        assert_eq!(config.fov, 40.0);
    }

    #[test]
    fn parse_cfg_reads_known_keys_and_ignores_unknown() {
        let text = "\
x=1.5
y=-2.0
z=3.25
rx=10
ry=20
rz=30
fov=75
unknown=value
";
        let config = ExternalCameraConfig::parse_cfg(text).unwrap();
        assert_eq!(config.x, 1.5);
        assert_eq!(config.y, -2.0);
        assert_eq!(config.z, 3.25);
        assert_eq!(config.rx, 10.0);
        assert_eq!(config.ry, 20.0);
        assert_eq!(config.rz, 30.0);
        assert_eq!(config.fov, 75.0);
    }

    #[test]
    fn parse_cfg_trims_whitespace_and_ignores_unknown_lines_without_assignment() {
        let config =
            ExternalCameraConfig::parse_cfg(" x = 1.5 \nunknown line\nfov = 60 \n").unwrap();
        assert_eq!(config.x, 1.5);
        assert_eq!(config.fov, 60.0);
    }

    #[test]
    fn parse_cfg_errors_on_bad_values() {
        assert_eq!(
            ExternalCameraConfig::parse_cfg("x=2\nfov=abc").unwrap_err(),
            ExternalCameraError::InvalidValue {
                line: 2,
                key: "fov".to_owned(),
                value: "abc".to_owned(),
            }
        );
        assert_eq!(
            ExternalCameraConfig::parse_cfg("x").unwrap_err(),
            ExternalCameraError::MissingAssignment {
                line: 1,
                key: "x".to_owned(),
            }
        );
        assert_eq!(
            ExternalCameraConfig::parse_cfg("y=inf").unwrap_err(),
            ExternalCameraError::NonFiniteValue {
                line: 1,
                key: "y".to_owned(),
                value: "inf".to_owned(),
            }
        );
    }

    #[test]
    fn cfg_serializes_non_finite_values_with_java_spellings() {
        let config = ExternalCameraConfig {
            x: f32::INFINITY,
            y: f32::NEG_INFINITY,
            z: f32::NAN,
            ..ExternalCameraConfig::default()
        };
        let text = config.to_cfg_string();
        assert!(text.contains("x=Infinity\n"), "{text}");
        assert!(text.contains("y=-Infinity\n"), "{text}");
        assert!(text.contains("z=NaN\n"), "{text}");
    }

    #[test]
    fn cfg_roundtrip() {
        let config = ExternalCameraConfig {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            rx: 4.15,
            ry: 562.0,
            rz: -6.0,
            fov: 63.0,
        };
        let parsed = ExternalCameraConfig::parse_cfg(&config.to_cfg_string()).unwrap();
        assert_eq!(parsed, config);
    }

    #[test]
    fn apply_updates_fixed_and_moving_cameras() {
        let mut settings = VrSettings::default();
        settings.external_camera_angle_order = AngleOrder::Yxz;
        let config = ExternalCameraConfig {
            x: 1.0,
            y: 2.0,
            z: -3.0,
            rx: 10.0,
            ry: 20.0,
            rz: 30.0,
            fov: 75.0,
        };
        config.apply_to(&mut settings);
        let expected = Quaternion::from_euler(10.0, 20.0, 30.0, AngleOrder::Yxz);
        assert_eq!(settings.vr_fixed_campos_x, 1.0);
        assert_eq!(settings.vr_fixed_campos_y, 2.0);
        assert_eq!(settings.vr_fixed_campos_z, -3.0);
        assert_eq!(settings.mr_moving_cam_offset_x, 1.0);
        assert_eq!(settings.mr_moving_cam_offset_y, 2.0);
        assert_eq!(settings.mr_moving_cam_offset_z, -3.0);
        assert_eq!(settings.vr_fixed_camrot_quat, expected);
        assert_eq!(settings.mr_moving_cam_offset_rot_quat, expected);
        assert_eq!(settings.mixed_reality_fov, 75.0);
    }

    #[test]
    fn zero_rotation_yields_identity() {
        let mut settings = VrSettings::default();
        ExternalCameraConfig::default().apply_to(&mut settings);
        assert_eq!(settings.vr_fixed_camrot_quat, Quaternion::IDENTITY);
        assert_eq!(settings.mr_moving_cam_offset_rot_quat, Quaternion::IDENTITY);
    }
}
