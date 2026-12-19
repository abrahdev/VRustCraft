// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of the value ranges and load-time
// normalization implied by Vivecraft's `VrOptions`, `VRSettings` and
// `Minecraft` patches. Reference: https://github.com/jrbudda/Vivecraft_117
// (commit b562f40), LGPL-3.0-or-later.

//! Validation and sanitization of loaded VR settings.
//!
//! Values are clamped to the ranges declared by `VrOptions` sliders or by
//! the consuming code, non-finite floats fall back to defaults, provider
//! fallback ids are promoted, and `PHYSICAL_GUI` is forced off (matching
//! Vivecraft's loader).

use serde::{Deserialize, Serialize};

use crate::math::{Quaternion, Vec3};
use crate::settings::{
    DEFAULT_KEYBOARD_KEYS, DEFAULT_KEYBOARD_KEYS_SHIFT, VR_SETTINGS_VERSION, VrSettings,
};

/// One change made (or proposed) by [`VrSettings::sanitize`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizeChange {
    /// Config key / field name that changed.
    pub field: String,
    /// Value before sanitization, formatted for diagnostics.
    pub previous: String,
    /// Value after sanitization, formatted for diagnostics.
    pub sanitized: String,
    /// Why the value was changed.
    pub reason: String,
}

impl SanitizeChange {
    fn new(
        field: &str,
        previous: impl Into<String>,
        sanitized: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            field: field.to_owned(),
            previous: previous.into(),
            sanitized: sanitized.into(),
            reason: reason.into(),
        }
    }
}

fn sanitize_f32(
    field: &str,
    value: f32,
    min: f32,
    max: f32,
    fallback: f32,
    changes: &mut Vec<SanitizeChange>,
) -> f32 {
    let sanitized = if !value.is_finite() {
        fallback
    } else if value < min {
        min
    } else if value > max {
        max
    } else {
        return value;
    };
    changes.push(SanitizeChange::new(
        field,
        format!("{value:?}"),
        format!("{sanitized:?}"),
        format!("clamped to range {min}..={max} (non-finite values use {fallback})"),
    ));
    sanitized
}

fn sanitize_f32_finite(
    field: &str,
    value: f32,
    fallback: f32,
    changes: &mut Vec<SanitizeChange>,
) -> f32 {
    if value.is_finite() {
        value
    } else {
        changes.push(SanitizeChange::new(
            field,
            format!("{value:?}"),
            format!("{fallback:?}"),
            "non-finite float replaced with default",
        ));
        fallback
    }
}

fn sanitize_f64_finite(
    field: &str,
    value: f64,
    fallback: f64,
    changes: &mut Vec<SanitizeChange>,
) -> f64 {
    if value.is_finite() {
        value
    } else {
        changes.push(SanitizeChange::new(
            field,
            format!("{value:?}"),
            format!("{fallback:?}"),
            "non-finite double replaced with default",
        ));
        fallback
    }
}

fn sanitize_i32(
    field: &str,
    value: i32,
    min: i32,
    max: i32,
    changes: &mut Vec<SanitizeChange>,
) -> i32 {
    let sanitized = value.clamp(min, max);
    if sanitized != value {
        changes.push(SanitizeChange::new(
            field,
            value.to_string(),
            sanitized.to_string(),
            format!("clamped to range {min}..={max}"),
        ));
    }
    sanitized
}

/// Minecraft's `addRunTickTimeNanos` patch clamps `smoothRunTickCount` to at
/// least 1 and increments even values (`% 2 == 0 -> ++`), so the effective
/// count is always positive and odd (the Java default 20 becomes 21).
fn sanitize_smooth_run_tick_count(value: i32, changes: &mut Vec<SanitizeChange>) -> i32 {
    let mut sanitized = value.max(1);
    if sanitized % 2 == 0 {
        sanitized += 1;
    }
    if sanitized != value {
        changes.push(SanitizeChange::new(
            "smoothRunTickCount",
            value.to_string(),
            sanitized.to_string(),
            "must be a positive odd count (minimum 1, even values increment)",
        ));
    }
    sanitized
}

fn sanitize_angle_360(field: &str, value: f32, changes: &mut Vec<SanitizeChange>) -> f32 {
    let sanitized = if !value.is_finite() {
        0.0
    } else {
        let wrapped = value.rem_euclid(360.0);
        if wrapped == 360.0 { 0.0 } else { wrapped }
    };
    if sanitized != value {
        changes.push(SanitizeChange::new(
            field,
            format!("{value:?}"),
            format!("{sanitized:?}"),
            "normalized into [0, 360)",
        ));
    }
    sanitized
}

fn sanitize_rotation_increment(value: f32, changes: &mut Vec<SanitizeChange>) -> f32 {
    const ALLOWED: [f32; 6] = [0.0, 10.0, 36.0, 45.0, 90.0, 180.0];
    if value.is_finite() && ALLOWED.contains(&value) {
        value
    } else {
        changes.push(SanitizeChange::new(
            "vrWorldRotationIncrement",
            format!("{value:?}"),
            "45.0",
            "rotation increment must be one of smooth(0), 10, 36, 45, 90 or 180 degrees",
        ));
        45.0
    }
}

fn sanitize_quaternion(
    field: &str,
    value: Quaternion,
    changes: &mut Vec<SanitizeChange>,
) -> Quaternion {
    let valid = value.is_finite() && {
        let length_squared = value.length_squared();
        length_squared.is_finite() && length_squared > 1.0e-8
    };
    if valid {
        value
    } else {
        changes.push(SanitizeChange::new(
            field,
            format!("{value:?}"),
            format!("{:?}", Quaternion::IDENTITY),
            "quaternion must be finite and non-zero; using identity",
        ));
        Quaternion::IDENTITY
    }
}

fn sanitize_vec3(field: &str, value: Vec3, changes: &mut Vec<SanitizeChange>) -> Vec3 {
    if value.is_finite() {
        value
    } else {
        let sanitized = Vec3::new(
            if value.x.is_finite() { value.x } else { 0.0 },
            if value.y.is_finite() { value.y } else { 0.0 },
            if value.z.is_finite() { value.z } else { 0.0 },
        );
        changes.push(SanitizeChange::new(
            field,
            format!("{value:?}"),
            format!("{sanitized:?}"),
            "non-finite vector component replaced with 0",
        ));
        sanitized
    }
}

fn sanitize_non_empty(
    field: &str,
    value: &mut String,
    fallback: &str,
    changes: &mut Vec<SanitizeChange>,
) {
    if value.is_empty() {
        changes.push(SanitizeChange::new(
            field,
            String::new(),
            fallback.to_owned(),
            "empty string replaced with default",
        ));
        *value = fallback.to_owned();
    }
}

impl VrSettings {
    /// Validate the settings by checking whether [`sanitize`] would change
    /// anything. Returns every proposed change on failure.
    ///
    /// [`sanitize`]: VrSettings::sanitize
    pub fn validate(&self) -> Result<(), Vec<SanitizeChange>> {
        let changes = self.clone().sanitize();
        if changes.is_empty() {
            Ok(())
        } else {
            Err(changes)
        }
    }

    /// Whether the settings need no sanitization.
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Clamp and normalize loaded values, returning what was changed.
    ///
    /// The operation is idempotent: sanitizing twice produces no further
    /// changes.
    pub fn sanitize(&mut self) -> Vec<SanitizeChange> {
        let mut changes = Vec::new();

        self.version = sanitize_i32(
            "version",
            self.version,
            0,
            VR_SETTINGS_VERSION,
            &mut changes,
        );

        // Minecraft startup promotes a failed provider id and clears it.
        if !self.bad_stereo_provider_plugin_id.is_empty() {
            let promoted = std::mem::take(&mut self.bad_stereo_provider_plugin_id);
            changes.push(SanitizeChange::new(
                "badStereoProviderPluginID",
                promoted.clone(),
                String::new(),
                "failed stereo provider id promoted to stereoProviderPluginID",
            ));
            if self.stereo_provider_plugin_id != promoted {
                let previous =
                    std::mem::replace(&mut self.stereo_provider_plugin_id, promoted.clone());
                changes.push(SanitizeChange::new(
                    "stereoProviderPluginID",
                    previous,
                    promoted,
                    "using the failed-provider fallback id",
                ));
            }
        }
        sanitize_non_empty(
            "stereoProviderPluginID",
            &mut self.stereo_provider_plugin_id,
            "openvr",
            &mut changes,
        );

        self.smooth_run_tick_count =
            sanitize_smooth_run_tick_count(self.smooth_run_tick_count, &mut changes);

        self.world_scale = sanitize_f32(
            "worldScale",
            self.world_scale,
            0.1,
            100.0,
            1.0,
            &mut changes,
        );
        self.world_rotation =
            sanitize_angle_360("worldRotation", self.world_rotation, &mut changes);
        self.world_rotation_increment =
            sanitize_rotation_increment(self.world_rotation_increment, &mut changes);
        self.x_sensitivity = sanitize_f32(
            "xSensitivity",
            self.x_sensitivity,
            0.1,
            5.0,
            1.0,
            &mut changes,
        );
        self.y_sensitivity = sanitize_f32(
            "ySensitivity",
            self.y_sensitivity,
            0.1,
            5.0,
            1.0,
            &mut changes,
        );
        self.keyhole_x = sanitize_f32("keyholeX", self.keyhole_x, 0.0, 40.0, 15.0, &mut changes);
        self.head_to_hmd_length = sanitize_f64_finite(
            "headToHmdLength",
            self.head_to_hmd_length,
            0.10_f32 as f64,
            &mut changes,
        );
        self.auto_calibration = sanitize_f32(
            "autoCalibration",
            self.auto_calibration,
            -1.0,
            f32::MAX,
            -1.0,
            &mut changes,
        );
        self.manual_calibration = sanitize_f32(
            "manualCalibration",
            self.manual_calibration,
            -1.0,
            f32::MAX,
            -1.0,
            &mut changes,
        );
        self.hrtf_selection = sanitize_i32(
            "hrtfSelection",
            self.hrtf_selection,
            -1,
            i32::MAX,
            &mut changes,
        );
        sanitize_non_empty(
            "keyboardKeys",
            &mut self.keyboard_keys,
            DEFAULT_KEYBOARD_KEYS,
            &mut changes,
        );
        sanitize_non_empty(
            "keyboardKeysShift",
            &mut self.keyboard_keys_shift,
            DEFAULT_KEYBOARD_KEYS_SHIFT,
            &mut changes,
        );

        self.movement_speed_multiplier = sanitize_f32(
            "movementSpeedMultiplier",
            self.movement_speed_multiplier,
            0.15,
            1.3,
            1.0,
            &mut changes,
        );
        self.vr_teleport_up_limit = sanitize_i32(
            "teleportLimitUp",
            self.vr_teleport_up_limit,
            0,
            4,
            &mut changes,
        );
        self.vr_teleport_down_limit = sanitize_i32(
            "teleportLimitDown",
            self.vr_teleport_down_limit,
            0,
            16,
            &mut changes,
        );
        self.vr_teleport_horiz_limit = sanitize_i32(
            "teleportLimitHoriz",
            self.vr_teleport_horiz_limit,
            0,
            32,
            &mut changes,
        );
        self.jump_threshold = sanitize_f32(
            "jumpThreshold",
            self.jump_threshold,
            0.0,
            1.0,
            0.05,
            &mut changes,
        );
        self.sneak_threshold = sanitize_f32(
            "sneakThreshold",
            self.sneak_threshold,
            0.0,
            1.0,
            0.4,
            &mut changes,
        );
        self.crawl_threshold = sanitize_f32(
            "crawlThreshold",
            self.crawl_threshold,
            0.0,
            1.0,
            0.82,
            &mut changes,
        );
        // VrOptions.PHYSICAL_GUI.loadOption always returns false: the feature
        // is disabled (the codec already enforces this on load).
        if self.physical_gui_enabled {
            changes.push(SanitizeChange::new(
                "physicalGuiEnabled",
                "true",
                "false",
                "physical GUIs are force-disabled by VrOptions.PHYSICAL_GUI.loadOption",
            ));
            self.physical_gui_enabled = false;
        }
        self.walk_multiplier = sanitize_f32(
            "walkMultiplier",
            self.walk_multiplier,
            1.0,
            10.0,
            1.0,
            &mut changes,
        );
        self.auto_sprint_threshold = sanitize_f32(
            "autoSprintThreshold",
            self.auto_sprint_threshold,
            0.5,
            1.0,
            0.9,
            &mut changes,
        );
        self.origin_offset = sanitize_vec3("originOffset", self.origin_offset, &mut changes);

        self.fov_reduction_offset = sanitize_f32(
            "fovRedutioncOffset",
            self.fov_reduction_offset,
            0.0,
            0.3,
            0.1,
            &mut changes,
        );
        self.fov_reduction_min = sanitize_f32(
            "fovReductionMin",
            self.fov_reduction_min,
            0.1,
            0.7,
            0.25,
            &mut changes,
        );
        self.render_scale_factor = sanitize_f32(
            "renderScaleFactor",
            self.render_scale_factor,
            0.1,
            9.0,
            1.0,
            &mut changes,
        );

        self.mixed_reality_fov = sanitize_f32(
            "mixedRealityFov",
            self.mixed_reality_fov,
            0.0,
            179.0,
            40.0,
            &mut changes,
        );
        self.vr_fixed_campos_x =
            sanitize_f32_finite("vrFixedCamposX", self.vr_fixed_campos_x, -1.0, &mut changes);
        self.vr_fixed_campos_y =
            sanitize_f32_finite("vrFixedCamposY", self.vr_fixed_campos_y, 2.4, &mut changes);
        self.vr_fixed_campos_z =
            sanitize_f32_finite("vrFixedCamposZ", self.vr_fixed_campos_z, 2.7, &mut changes);
        self.vr_fixed_camrot_quat =
            sanitize_quaternion("vrFixedCamrot", self.vr_fixed_camrot_quat, &mut changes);
        self.mr_moving_cam_offset_x = sanitize_f32_finite(
            "mrMovingCamOffsetX",
            self.mr_moving_cam_offset_x,
            0.0,
            &mut changes,
        );
        self.mr_moving_cam_offset_y = sanitize_f32_finite(
            "mrMovingCamOffsetY",
            self.mr_moving_cam_offset_y,
            0.0,
            &mut changes,
        );
        self.mr_moving_cam_offset_z = sanitize_f32_finite(
            "mrMovingCamOffsetZ",
            self.mr_moving_cam_offset_z,
            0.0,
            &mut changes,
        );
        self.mr_moving_cam_offset_rot_quat = sanitize_quaternion(
            "mrMovingCamOffsetRot",
            self.mr_moving_cam_offset_rot_quat,
            &mut changes,
        );
        self.hand_camera_fov = sanitize_f32(
            "handCameraFov",
            self.hand_camera_fov,
            0.0,
            179.0,
            70.0,
            &mut changes,
        );
        self.hand_camera_res_scale = sanitize_f32(
            "handCameraResScale",
            self.hand_camera_res_scale,
            0.5,
            3.0,
            1.0,
            &mut changes,
        );

        self.hud_scale = sanitize_f32("headHudScale", self.hud_scale, 0.35, 2.5, 1.0, &mut changes);
        self.hud_distance = sanitize_f32(
            "hudDistance",
            self.hud_distance,
            0.25,
            5.0,
            1.25,
            &mut changes,
        );
        self.hud_pitch_offset =
            sanitize_f32_finite("hudPitchOffset", self.hud_pitch_offset, -2.0, &mut changes);
        self.hud_yaw_offset =
            sanitize_f32_finite("hudYawOffset", self.hud_yaw_offset, 0.0, &mut changes);
        self.hud_opacity =
            sanitize_f32("hudOpacity", self.hud_opacity, 0.15, 1.0, 1.0, &mut changes);
        self.crosshair_scale = sanitize_f32(
            "crosshairScale",
            self.crosshair_scale,
            0.25,
            1.0,
            1.0,
            &mut changes,
        );
        self.menu_crosshair_scale = sanitize_f32(
            "menuCrosshairScale",
            self.menu_crosshair_scale,
            0.25,
            2.5,
            1.0,
            &mut changes,
        );
        self.force_hardware_detection = sanitize_i32(
            "forceHardwareDetection",
            self.force_hardware_detection,
            0,
            3,
            &mut changes,
        );
        self.physical_keyboard_scale = sanitize_f32(
            "physicalKeyboardScale",
            self.physical_keyboard_scale,
            0.75,
            1.5,
            1.0,
            &mut changes,
        );
        sanitize_non_empty(
            "chatNotificationSound",
            &mut self.chat_notification_sound,
            "block.note_block.bell",
            &mut changes,
        );
        self.mono_fov = sanitize_f32("monoFOV", self.mono_fov, 0.0, 179.0, 0.0, &mut changes);

        changes
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::enums::{AngleOrder, KeyboardTheme, MirrorMode};
    use crate::math::RgbColor;

    #[test]
    fn default_settings_are_valid_and_already_sanitized() {
        let settings = VrSettings::default();
        assert!(settings.validate().is_ok());
        assert!(settings.clone().sanitize().is_empty());
        let mut copy = settings.clone();
        copy.sanitize();
        assert_eq!(copy, settings);
    }

    #[test]
    fn sanitize_clamps_float_and_int_ranges() {
        let mut settings = VrSettings::default();
        settings.world_scale = 1000.0;
        settings.x_sensitivity = 0.0;
        settings.keyhole_x = -5.0;
        settings.movement_speed_multiplier = 9.0;
        settings.vr_teleport_up_limit = 9;
        settings.vr_teleport_down_limit = -2;
        settings.vr_teleport_horiz_limit = 100;
        settings.hud_opacity = 0.0;
        settings.render_scale_factor = 12.0;
        settings.hand_camera_fov = 200.0;
        settings.force_hardware_detection = 7;
        settings.hrtf_selection = -5;
        settings.version = 99;
        let changes = settings.sanitize();
        assert!(!changes.is_empty());
        assert_eq!(settings.world_scale, 100.0);
        assert_eq!(settings.x_sensitivity, 0.1);
        assert_eq!(settings.keyhole_x, 0.0);
        assert_eq!(settings.movement_speed_multiplier, 1.3);
        assert_eq!(settings.vr_teleport_up_limit, 4);
        assert_eq!(settings.vr_teleport_down_limit, 0);
        assert_eq!(settings.vr_teleport_horiz_limit, 32);
        assert_eq!(settings.hud_opacity, 0.15);
        assert_eq!(settings.render_scale_factor, 9.0);
        assert_eq!(settings.hand_camera_fov, 179.0);
        assert_eq!(settings.force_hardware_detection, 3);
        assert_eq!(settings.hrtf_selection, -1);
        assert_eq!(settings.version, 2);
        assert!(changes.iter().any(|c| c.field == "worldScale"));
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn non_finite_values_fall_back_to_defaults() {
        let mut settings = VrSettings::default();
        settings.world_scale = f32::NAN;
        settings.hud_scale = f32::INFINITY;
        settings.head_to_hmd_length = f64::NAN;
        settings.jump_threshold = f32::NEG_INFINITY;
        settings.origin_offset = Vec3::new(f32::NAN, 2.0, f32::INFINITY);
        settings.vr_fixed_camrot_quat = Quaternion::new(f32::NAN, 0.0, 0.0, 0.0);
        let changes = settings.sanitize();
        assert!(!changes.is_empty());
        assert_eq!(settings.world_scale, 1.0);
        assert_eq!(settings.hud_scale, 1.0);
        assert_eq!(settings.head_to_hmd_length, 0.10_f32 as f64);
        assert_eq!(settings.jump_threshold, 0.05);
        assert_eq!(settings.origin_offset, Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(settings.vr_fixed_camrot_quat, Quaternion::IDENTITY);
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn rotation_sanitization_normalizes_and_restricts_increment() {
        let mut settings = VrSettings::default();
        settings.world_rotation = -45.0;
        settings.world_rotation_increment = 30.0;
        let changes = settings.sanitize();
        assert_eq!(settings.world_rotation, 315.0);
        assert_eq!(settings.world_rotation_increment, 45.0);
        assert!(changes.iter().any(|c| c.field == "worldRotation"));
        assert!(
            changes
                .iter()
                .any(|c| c.field == "vrWorldRotationIncrement")
        );
        for allowed in [0.0, 10.0, 36.0, 45.0, 90.0, 180.0] {
            let mut settings = VrSettings::default();
            settings.world_rotation_increment = allowed;
            assert!(settings.sanitize().is_empty());
        }
    }

    #[test]
    fn provider_fallback_and_empty_strings_are_sanitized() {
        let mut settings = VrSettings::default();
        settings.bad_stereo_provider_plugin_id = "opencomposite".to_owned();
        settings.keyboard_keys.clear();
        settings.keyboard_keys_shift.clear();
        settings.chat_notification_sound.clear();
        let changes = settings.sanitize();
        assert_eq!(settings.stereo_provider_plugin_id, "opencomposite");
        assert!(settings.bad_stereo_provider_plugin_id.is_empty());
        assert_eq!(settings.keyboard_keys, DEFAULT_KEYBOARD_KEYS);
        assert_eq!(settings.keyboard_keys_shift, DEFAULT_KEYBOARD_KEYS_SHIFT);
        assert_eq!(settings.chat_notification_sound, "block.note_block.bell");
        assert!(changes.iter().any(|c| c.field == "stereoProviderPluginID"));
        assert!(changes.iter().any(|c| c.field == "keyboardKeys"));

        let mut settings = VrSettings::default();
        settings.stereo_provider_plugin_id.clear();
        settings.sanitize();
        assert_eq!(settings.stereo_provider_plugin_id, "openvr");
    }

    #[test]
    fn physical_gui_is_forced_off() {
        let mut settings = VrSettings::default();
        settings.physical_gui_enabled = true;
        let changes = settings.sanitize();
        assert!(!settings.physical_gui_enabled);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].field, "physicalGuiEnabled");
    }

    #[test]
    fn smooth_tick_count_must_be_positive_and_odd() {
        let mut settings = VrSettings::default();
        assert_eq!(settings.smooth_run_tick_count, 21);
        assert!(settings.sanitize().is_empty());

        settings.smooth_run_tick_count = 0;
        settings.sanitize();
        assert_eq!(settings.smooth_run_tick_count, 1);

        settings.smooth_run_tick_count = -4;
        settings.sanitize();
        assert_eq!(settings.smooth_run_tick_count, 1);

        settings.smooth_run_tick_count = 20;
        let changes = settings.sanitize();
        assert_eq!(settings.smooth_run_tick_count, 21);
        assert_eq!(changes[0].field, "smoothRunTickCount");
        assert!(settings.sanitize().is_empty());
    }

    #[test]
    fn sanitize_is_idempotent() {
        let mut settings = VrSettings::default();
        settings.world_scale = -10.0;
        settings.world_rotation = -721.0;
        settings.world_rotation_increment = 33.0;
        settings.display_mirror_mode = MirrorMode::MixedReality;
        settings.physical_keyboard_theme = KeyboardTheme::Custom;
        settings.external_camera_angle_order = AngleOrder::Yxz;
        settings.mixed_reality_key_color = RgbColor::new(1, 2, 3);
        settings.bad_stereo_provider_plugin_id = "x".to_owned();
        settings.mono_fov = 999.0;
        settings.sanitize();
        assert!(settings.validate().is_ok());
        assert!(settings.sanitize().is_empty());
    }

    #[test]
    fn validate_reports_the_same_changes_as_sanitize() {
        let mut settings = VrSettings::default();
        settings.world_scale = 500.0;
        settings.keyboard_keys.clear();
        let issues = settings.validate().unwrap_err();
        let mut copy = settings.clone();
        let sanitized = copy.sanitize();
        assert_eq!(issues, sanitized);
        assert_eq!(issues.len(), 2);
    }

    #[test]
    fn calibration_rejects_values_below_minus_one() {
        let mut settings = VrSettings::default();
        settings.auto_calibration = -2.0;
        settings.manual_calibration = f32::NAN;
        settings.sanitize();
        assert_eq!(settings.auto_calibration, -1.0);
        assert_eq!(settings.manual_calibration, -1.0);
    }
}
