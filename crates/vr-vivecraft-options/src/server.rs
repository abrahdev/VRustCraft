// SPDX-License-Identifier: LGPL-3.0-only
//
// Vivecraft reference: Copyright 2013 Mark Browning, StellaArtois and
// contributors, LGPL-3.0-only; this file is a clean-room Rust rewrite.
//
// Clean-room Rust reimplementation of Vivecraft's `VRSettings.ServerOverrides`
// and the `SETTING_OVERRIDE` packet handling in `ClientPacketListener`.
// Reference: https://github.com/jrbudda/Vivecraft_117 (commit b562f40),
// LGPL-3.0-only.

//! Server-enforced overrides for teleport limits and world scale.
//!
//! Servers send `name`/`value` string pairs; `worldScale` additionally
//! accepts `worldScale.min` and `worldScale.max`. The five supported
//! network names are `limitedTeleport`, `teleportLimitUp`,
//! `teleportLimitDown`, `teleportLimitHoriz` and `worldScale`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::options::VrOption;
use crate::settings::VrSettings;

/// Error from a malformed `SETTING_OVERRIDE` entry.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServerOverrideError {
    #[error("invalid value {value:?} for server override {key:?}")]
    InvalidValue { key: String, value: String },
    #[error("min/max is only supported for float server overrides, not {0}")]
    NotFloatOption(String),
}

/// The five options a server may override.
const SUPPORTED_OPTIONS: [VrOption; 5] = [
    VrOption::LimitTeleport,
    VrOption::TeleportUpLimit,
    VrOption::TeleportDownLimit,
    VrOption::TeleportHorizLimit,
    VrOption::WorldScale,
];

/// Active server overrides for the current connection.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerOverrides {
    pub limited_teleport: Option<bool>,
    pub teleport_limit_up: Option<i32>,
    pub teleport_limit_down: Option<i32>,
    pub teleport_limit_horiz: Option<i32>,
    pub world_scale: Option<f32>,
    pub world_scale_min: Option<f32>,
    pub world_scale_max: Option<f32>,
}

impl ServerOverrides {
    /// Network setting name for an option, if it can be overridden.
    pub const fn network_name(option: VrOption) -> Option<&'static str> {
        match option {
            VrOption::LimitTeleport => Some("limitedTeleport"),
            VrOption::TeleportUpLimit => Some("teleportLimitUp"),
            VrOption::TeleportDownLimit => Some("teleportLimitDown"),
            VrOption::TeleportHorizLimit => Some("teleportLimitHoriz"),
            VrOption::WorldScale => Some("worldScale"),
            _ => None,
        }
    }

    /// Whether a network name is a supported override.
    pub fn has_setting_name(name: &str) -> bool {
        SUPPORTED_OPTIONS
            .iter()
            .any(|option| Self::network_name(*option) == Some(name))
    }

    /// Whether an option can be overridden by a server.
    pub fn has_setting(&self, option: VrOption) -> bool {
        SUPPORTED_OPTIONS.contains(&option)
    }

    /// Whether the server supplied a value for `option` (drives disabled UI
    /// widgets in Vivecraft).
    pub fn is_value_overridden(&self, option: VrOption) -> bool {
        match option {
            VrOption::LimitTeleport => self.limited_teleport.is_some(),
            VrOption::TeleportUpLimit => self.teleport_limit_up.is_some(),
            VrOption::TeleportDownLimit => self.teleport_limit_down.is_some(),
            VrOption::TeleportHorizLimit => self.teleport_limit_horiz.is_some(),
            VrOption::WorldScale => self.world_scale.is_some(),
            _ => false,
        }
    }

    /// Clear every value and min/max override (`overrides.resetAll()`).
    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    /// Apply one `SETTING_OVERRIDE` string pair.
    ///
    /// Unknown setting names and unknown sub-keys are ignored, matching the
    /// packet handler. A known key with a malformed value is an error.
    pub fn apply_entry(&mut self, key: &str, value: &str) -> Result<(), ServerOverrideError> {
        let (name, sub_key) = match key.split_once('.') {
            Some((name, sub_key)) => (name, Some(sub_key)),
            None => (key, None),
        };

        if let Some(sub_key) = sub_key {
            if name == "worldScale" {
                match sub_key {
                    "min" => {
                        let parsed = parse_f32(key, value)?;
                        self.world_scale_min = Some(parsed);
                    }
                    "max" => {
                        let parsed = parse_f32(key, value)?;
                        self.world_scale_max = Some(parsed);
                    }
                    _ => {}
                }
                return Ok(());
            }
            if Self::has_setting_name(name) {
                return match sub_key {
                    "min" | "max" => Err(ServerOverrideError::NotFloatOption(name.to_owned())),
                    _ => Ok(()),
                };
            }
            return Ok(());
        }

        match name {
            "limitedTeleport" => {
                self.limited_teleport = Some(value == "true");
            }
            "teleportLimitUp" => {
                self.teleport_limit_up = Some(parse_i32(key, value)?);
            }
            "teleportLimitDown" => {
                self.teleport_limit_down = Some(parse_i32(key, value)?);
            }
            "teleportLimitHoriz" => {
                self.teleport_limit_horiz = Some(parse_i32(key, value)?);
            }
            "worldScale" => {
                self.world_scale = Some(parse_f32(key, value)?);
            }
            _ => {}
        }
        Ok(())
    }

    /// Effective `limitedTeleport` value.
    pub fn limited_teleport(&self, settings: &VrSettings) -> bool {
        self.limited_teleport
            .unwrap_or(settings.vr_limited_survival_teleport)
    }

    /// Effective `teleportLimitUp` value.
    pub fn teleport_up_limit(&self, settings: &VrSettings) -> i32 {
        self.teleport_limit_up
            .unwrap_or(settings.vr_teleport_up_limit)
    }

    /// Effective `teleportLimitDown` value.
    pub fn teleport_down_limit(&self, settings: &VrSettings) -> i32 {
        self.teleport_limit_down
            .unwrap_or(settings.vr_teleport_down_limit)
    }

    /// Effective `teleportLimitHoriz` value.
    pub fn teleport_horiz_limit(&self, settings: &VrSettings) -> i32 {
        self.teleport_limit_horiz
            .unwrap_or(settings.vr_teleport_horiz_limit)
    }

    /// Effective world scale, clamped to the server's optional min/max.
    ///
    /// Unset bounds match Java's `Float.MIN_VALUE` / `Float.MAX_VALUE`
    /// defaults in `ServerOverrides.Setting.getValueMin/Max`.
    pub fn world_scale(&self, settings: &VrSettings) -> f32 {
        let value = self.world_scale.unwrap_or(settings.world_scale);
        let min = self.world_scale_min.unwrap_or(f32::MIN_POSITIVE);
        let max = self.world_scale_max.unwrap_or(f32::MAX);
        clamp_java(value, min, max)
    }
}

fn clamp_java(value: f32, min: f32, max: f32) -> f32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

fn parse_i32(key: &str, value: &str) -> Result<i32, ServerOverrideError> {
    value
        .parse::<i32>()
        .map_err(|_| ServerOverrideError::InvalidValue {
            key: key.to_owned(),
            value: value.to_owned(),
        })
}

fn parse_f32(key: &str, value: &str) -> Result<f32, ServerOverrideError> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| ServerOverrideError::InvalidValue {
            key: key.to_owned(),
            value: value.to_owned(),
        })?;
    if !parsed.is_finite() {
        return Err(ServerOverrideError::InvalidValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
    Ok(parsed)
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn network_names_and_supported_options() {
        assert_eq!(
            ServerOverrides::network_name(VrOption::LimitTeleport),
            Some("limitedTeleport")
        );
        assert_eq!(
            ServerOverrides::network_name(VrOption::WorldScale),
            Some("worldScale")
        );
        assert_eq!(ServerOverrides::network_name(VrOption::HudScale), None);
        assert!(ServerOverrides::has_setting_name("teleportLimitHoriz"));
        assert!(!ServerOverrides::has_setting_name("hudScale"));
        let overrides = ServerOverrides::default();
        assert!(overrides.has_setting(VrOption::TeleportUpLimit));
        assert!(!overrides.has_setting(VrOption::HudScale));
    }

    #[test]
    fn overrides_apply_and_affect_effective_values() {
        let mut overrides = ServerOverrides::default();
        let settings = VrSettings::default();
        assert!(!overrides.is_value_overridden(VrOption::WorldScale));
        assert_eq!(overrides.world_scale(&settings), 1.0);
        assert!(overrides.limited_teleport(&settings));

        overrides.apply_entry("limitedTeleport", "false").unwrap();
        overrides.apply_entry("teleportLimitUp", "3").unwrap();
        overrides.apply_entry("teleportLimitDown", "9").unwrap();
        overrides.apply_entry("teleportLimitHoriz", "30").unwrap();
        overrides.apply_entry("worldScale", "2.5").unwrap();
        assert!(!overrides.limited_teleport(&settings));
        assert_eq!(overrides.teleport_up_limit(&settings), 3);
        assert_eq!(overrides.teleport_down_limit(&settings), 9);
        assert_eq!(overrides.teleport_horiz_limit(&settings), 30);
        assert_eq!(overrides.world_scale(&settings), 2.5);
        assert!(overrides.is_value_overridden(VrOption::WorldScale));
        assert!(overrides.is_value_overridden(VrOption::LimitTeleport));
    }

    #[test]
    fn world_scale_min_max_bounds_clamp() {
        let mut overrides = ServerOverrides::default();
        let settings = VrSettings::default();
        overrides.apply_entry("worldScale", "5.0").unwrap();
        overrides.apply_entry("worldScale.min", "0.5").unwrap();
        overrides.apply_entry("worldScale.max", "3.0").unwrap();
        assert_eq!(overrides.world_scale(&settings), 3.0);
        overrides.apply_entry("worldScale", "0.25").unwrap();
        assert_eq!(overrides.world_scale(&settings), 0.5);
        overrides.reset_all();
        assert_eq!(overrides, ServerOverrides::default());
        assert!(!overrides.is_value_overridden(VrOption::WorldScale));
    }

    #[test]
    fn unknown_keys_and_subkeys_are_ignored() {
        let mut overrides = ServerOverrides::default();
        overrides.apply_entry("notASetting", "1").unwrap();
        overrides.apply_entry("hudScale.min", "1").unwrap();
        overrides.apply_entry("worldScale.something", "1").unwrap();
        assert_eq!(overrides, ServerOverrides::default());
    }

    #[test]
    fn invalid_values_and_non_float_bounds_error() {
        let mut overrides = ServerOverrides::default();
        assert!(matches!(
            overrides.apply_entry("teleportLimitUp", "abc"),
            Err(ServerOverrideError::InvalidValue { .. })
        ));
        assert!(matches!(
            overrides.apply_entry("worldScale", "NaN"),
            Err(ServerOverrideError::InvalidValue { .. })
        ));
        assert!(matches!(
            overrides.apply_entry("limitedTeleport.min", "0"),
            Err(ServerOverrideError::NotFloatOption(_))
        ));
        assert_eq!(overrides, ServerOverrides::default());
    }

    #[test]
    fn boolean_override_uses_java_equals_true() {
        let mut overrides = ServerOverrides::default();
        overrides.apply_entry("limitedTeleport", "TRUE").unwrap();
        assert_eq!(overrides.limited_teleport, Some(false));
    }
}
