// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's `VRSettings.ServerOverrides`
// and the `SETTING_OVERRIDE` packet handling in `ClientPacketListener`.
// Reference: https://github.com/jrbudda/Vivecraft_117 (commit b562f40),
// LGPL-3.0-or-later.

//! Server-enforced overrides for teleport limits and world scale.
//!
//! Servers send `name`/`value` string pairs; the float options (`worldScale`
//! and the three teleport limits) additionally accept `.min` and `.max`
//! bounds. The five supported network names are `limitedTeleport`,
//! `teleportLimitUp`, `teleportLimitDown`, `teleportLimitHoriz` and
//! `worldScale`.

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
    pub teleport_limit_up_min: Option<f32>,
    pub teleport_limit_up_max: Option<f32>,
    pub teleport_limit_down: Option<i32>,
    pub teleport_limit_down_min: Option<f32>,
    pub teleport_limit_down_max: Option<f32>,
    pub teleport_limit_horiz: Option<i32>,
    pub teleport_limit_horiz_min: Option<f32>,
    pub teleport_limit_horiz_max: Option<f32>,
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
    /// packet handler. A known key with a malformed value is an error (the
    /// Java packet handler catches and logs this per pair); use
    /// [`ServerOverrides::apply_entries`] to process a whole packet without
    /// stopping at the first bad entry.
    pub fn apply_entry(&mut self, key: &str, value: &str) -> Result<(), ServerOverrideError> {
        let (name, sub_key) = match key.split_once('.') {
            Some((name, sub_key)) => (name, Some(sub_key)),
            None => (key, None),
        };

        if let Some(sub_key) = sub_key {
            if let Some((min, max)) = self.float_bounds_mut(name) {
                match sub_key {
                    "min" => *min = Some(parse_f32(key, value)?),
                    "max" => *max = Some(parse_f32(key, value)?),
                    _ => {}
                }
                return Ok(());
            }
            if Self::has_setting_name(name) && matches!(sub_key, "min" | "max") {
                return Err(ServerOverrideError::NotFloatOption(name.to_owned()));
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

    /// Apply every `SETTING_OVERRIDE` pair in a packet, continuing after bad
    /// entries like Java's try/catch loop in `ClientPacketListener` (which
    /// logs the exception and keeps processing later pairs). Returns the
    /// collected errors for the caller to log.
    pub fn apply_entries<'a, I>(&mut self, entries: I) -> Vec<ServerOverrideError>
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let mut errors = Vec::new();
        for (key, value) in entries {
            if let Err(error) = self.apply_entry(key, value) {
                errors.push(error);
            }
        }
        errors
    }

    /// Slice convenience wrapper around [`ServerOverrides::apply_entries`].
    pub fn apply_packet(&mut self, entries: &[(&str, &str)]) -> Vec<ServerOverrideError> {
        self.apply_entries(entries.iter().copied())
    }

    /// Effective `limitedTeleport` value.
    pub fn limited_teleport(&self, settings: &VrSettings) -> bool {
        self.limited_teleport
            .unwrap_or(settings.vr_limited_survival_teleport)
    }

    /// Effective `teleportLimitUp` value, clamped to its optional min/max
    /// as Java's `Setting.getValue()` casts the float bounds to `int`.
    pub fn teleport_up_limit(&self, settings: &VrSettings) -> i32 {
        clamp_int_override(
            self.teleport_limit_up
                .unwrap_or(settings.vr_teleport_up_limit),
            self.teleport_limit_up_min,
            self.teleport_limit_up_max,
        )
    }

    /// Effective `teleportLimitDown` value, clamped to its optional min/max.
    pub fn teleport_down_limit(&self, settings: &VrSettings) -> i32 {
        clamp_int_override(
            self.teleport_limit_down
                .unwrap_or(settings.vr_teleport_down_limit),
            self.teleport_limit_down_min,
            self.teleport_limit_down_max,
        )
    }

    /// Effective `teleportLimitHoriz` value, clamped to its optional min/max.
    pub fn teleport_horiz_limit(&self, settings: &VrSettings) -> i32 {
        clamp_int_override(
            self.teleport_limit_horiz
                .unwrap_or(settings.vr_teleport_horiz_limit),
            self.teleport_limit_horiz_min,
            self.teleport_limit_horiz_max,
        )
    }

    /// Effective world scale, clamped to the server's optional min/max.
    ///
    /// Unset bounds match Java's `Float.MIN_VALUE` / `Float.MAX_VALUE`
    /// defaults in `ServerOverrides.Setting.getValueMin/Max`.
    pub fn world_scale(&self, settings: &VrSettings) -> f32 {
        let value = self.world_scale.unwrap_or(settings.world_scale);
        let min = self.world_scale_min.unwrap_or(java_float_min_value());
        let max = self.world_scale_max.unwrap_or(f32::MAX);
        clamp_java(value, min, max)
    }

    fn float_bounds_mut(&mut self, name: &str) -> Option<(&mut Option<f32>, &mut Option<f32>)> {
        match name {
            "teleportLimitUp" => Some((
                &mut self.teleport_limit_up_min,
                &mut self.teleport_limit_up_max,
            )),
            "teleportLimitDown" => Some((
                &mut self.teleport_limit_down_min,
                &mut self.teleport_limit_down_max,
            )),
            "teleportLimitHoriz" => Some((
                &mut self.teleport_limit_horiz_min,
                &mut self.teleport_limit_horiz_max,
            )),
            "worldScale" => Some((&mut self.world_scale_min, &mut self.world_scale_max)),
            _ => None,
        }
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

fn clamp_java_i32(value: i32, min: i32, max: i32) -> i32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

/// Java `Float.MIN_VALUE`: the smallest positive subnormal `f32`
/// (`f32::from_bits(1)`), not Rust's `f32::MIN_POSITIVE` (smallest normal).
const fn java_float_min_value() -> f32 {
    f32::from_bits(1)
}

/// Java's `Setting.getValue()` clamps integer options with
/// `(int)getValueMin()` / `(int)getValueMax()`, whose defaults are
/// `(int)Float.MIN_VALUE` (0) and `(int)Float.MAX_VALUE` (`i32::MAX`).
/// Rust's `f32 as i32` matches Java's truncating, saturating cast.
fn clamp_int_override(value: i32, min: Option<f32>, max: Option<f32>) -> i32 {
    let min = min.unwrap_or(java_float_min_value()) as i32;
    let max = max.unwrap_or(f32::MAX) as i32;
    clamp_java_i32(value, min, max)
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
    fn teleport_limit_overrides_clamp_with_int_casts_like_java() {
        let mut overrides = ServerOverrides::default();
        let settings = VrSettings::default();
        overrides.apply_entry("teleportLimitUp", "-5").unwrap();
        assert!(overrides.is_value_overridden(VrOption::TeleportUpLimit));
        // Default bounds are (int)Float.MIN_VALUE == 0 and (int)Float.MAX_VALUE.
        assert_eq!(overrides.teleport_up_limit(&settings), 0);

        overrides.apply_entry("teleportLimitUp", "99").unwrap();
        overrides.apply_entry("teleportLimitUp.max", "8.9").unwrap();
        assert_eq!(overrides.teleport_up_limit(&settings), 8);
        overrides.apply_entry("teleportLimitUp", "1").unwrap();
        overrides.apply_entry("teleportLimitUp.min", "3.7").unwrap();
        assert_eq!(overrides.teleport_up_limit(&settings), 3);

        overrides.apply_entry("teleportLimitDown", "100").unwrap();
        overrides
            .apply_entry("teleportLimitDown.max", "12")
            .unwrap();
        assert_eq!(overrides.teleport_down_limit(&settings), 12);

        overrides.apply_entry("teleportLimitHoriz", "-1").unwrap();
        assert_eq!(overrides.teleport_horiz_limit(&settings), 0);

        overrides.reset_all();
        assert_eq!(overrides, ServerOverrides::default());
    }

    #[test]
    fn teleport_limit_bounds_clamp_local_settings_without_value_override() {
        let mut overrides = ServerOverrides::default();
        let settings = VrSettings::default();
        overrides
            .apply_entry("teleportLimitHoriz.max", "5")
            .unwrap();
        assert!(!overrides.is_value_overridden(VrOption::TeleportHorizLimit));
        assert_eq!(overrides.teleport_horiz_limit(&settings), 5);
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
        overrides.apply_entry("teleportLimitUp.min", "0").unwrap();
        assert_eq!(overrides.teleport_limit_up_min, Some(0.0));
        assert!(matches!(
            overrides.apply_entry("teleportLimitUp.max", "NaN"),
            Err(ServerOverrideError::InvalidValue { .. })
        ));
        assert_eq!(overrides.teleport_limit_up_max, None);
    }

    #[test]
    fn packet_continues_after_bad_entries_like_java() {
        let mut overrides = ServerOverrides::default();
        let errors = overrides.apply_packet(&[
            ("limitedTeleport.min", "0"),
            ("worldScale.max", "NaN"),
            ("teleportLimitUp", "5"),
            ("worldScale", "2.5"),
            ("worldScale.min", "Infinity"),
            ("limitedTeleport", "false"),
            ("teleportLimitUp.max", "9"),
            ("teleportLimitDown", "-1"),
        ]);
        assert_eq!(errors.len(), 3);
        assert_eq!(overrides.teleport_limit_up, Some(5));
        assert_eq!(overrides.teleport_limit_up_max, Some(9.0));
        assert_eq!(overrides.world_scale, Some(2.5));
        assert_eq!(overrides.limited_teleport, Some(false));
        assert_eq!(overrides.teleport_limit_down, Some(-1));
    }

    #[test]
    fn default_world_scale_min_uses_java_float_min_value() {
        let mut overrides = ServerOverrides::default();
        let settings = VrSettings::default();
        let tiny: f32 = "1e-40".parse().unwrap();
        assert!(tiny > f32::from_bits(1) && tiny < f32::MIN_POSITIVE);
        overrides.apply_entry("worldScale", "1e-40").unwrap();
        assert_eq!(overrides.world_scale(&settings), tiny);
    }

    #[test]
    fn boolean_override_uses_java_equals_true() {
        let mut overrides = ServerOverrides::default();
        overrides.apply_entry("limitedTeleport", "TRUE").unwrap();
        assert_eq!(overrides.limited_teleport, Some(false));
    }
}
