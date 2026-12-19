// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of the Vivecraft settings `key:value`
// reader/writer (`VRSettings.loadOptions`/`saveOptions` and `ProfileReader`/
// `ProfileWriter`). Reference: https://github.com/jrbudda/Vivecraft_117
// (commit b562f40), LGPL-3.0-or-later.

//! The `key:value` configuration format used inside VR profiles.
//!
//! This mirrors what `ProfileReader` returns and `ProfileWriter.println`
//! accepts: one `key:value` pair per entry, with arrays and quaternions
//! stored as separate keys (`QUICKCOMMAND_0`, `vrFixedCamrotW`, ...).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::enums::{
    BowMode, ChatNotifications, FreeMove, InertiaFactor, KeyboardTheme, MenuWorld, MirrorMode,
    RenderPointerElement, RightClickDelay, ViveEnum, WeaponCollision,
};
use crate::math::{Quaternion, RgbColor, Vec3, format_double, format_float};
use crate::options::VrOption;
use crate::settings::{QUICK_COMMANDS_LEN, RADIAL_ITEMS_LEN, VrSettings};

/// A single key/value pair that could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{key}: invalid value {value:?}: {message}")]
pub struct ConfigParseError {
    pub key: String,
    pub value: String,
    pub message: String,
}

/// Result of applying a VR config map to a [`VrSettings`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadReport {
    /// Keys successfully applied.
    pub applied: Vec<String>,
    /// Keys with no known config field (preserved by profile saves).
    pub unknown: Vec<String>,
    /// Known keys whose value was rejected; the current value is kept, as
    /// Vivecraft's `Skipping bad VR option` does.
    pub errors: Vec<ConfigParseError>,
}

impl LoadReport {
    fn applied(&mut self, key: &str) {
        self.applied.push(key.to_owned());
    }

    fn error(&mut self, key: &str, value: &str, message: impl Into<String>) {
        self.errors.push(ConfigParseError {
            key: key.to_owned(),
            value: value.to_owned(),
            message: message.into(),
        });
    }
}

/// Split one profile line on the first `:`; missing values become `""`.
/// This matches `ProfileManager.splitKeyValue` (`split(":", 2)`).
pub fn split_key_value(line: &str) -> (&str, &str) {
    match line.split_once(':') {
        Some((key, value)) => (key, value),
        None => (line, ""),
    }
}

/// Parse legacy `key:value` lines (one per line) into a map.
pub fn decode_config_lines(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let (key, value) = split_key_value(line);
        map.insert(key.to_owned(), value.to_owned());
    }
    map
}

/// Encode a config map as `key:value` lines (LF terminated).
pub fn encode_config_lines(map: &BTreeMap<String, String>) -> String {
    let mut output = String::new();
    for (key, value) in map {
        output.push_str(key);
        output.push(':');
        output.push_str(value);
        output.push('\n');
    }
    output
}

fn parse_string(value: &str) -> Result<String, String> {
    Ok(value.to_owned())
}

/// Java's `loadOption` treats booleans as `value.equals("true")`.
fn parse_bool(value: &str) -> Result<bool, String> {
    Ok(value == "true")
}

fn parse_i32(value: &str) -> Result<i32, String> {
    value
        .parse()
        .map_err(|_| format!("expected an integer, got {value:?}"))
}

fn parse_f32(value: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("expected a float, got {value:?}"))
}

fn parse_f64(value: &str) -> Result<f64, String> {
    value
        .parse()
        .map_err(|_| format!("expected a double, got {value:?}"))
}

fn parse_vec3(value: &str) -> Result<Vec3, String> {
    Vec3::parse_csv(value)
}

fn parse_color(value: &str) -> Result<RgbColor, String> {
    RgbColor::parse_csv(value)
}

fn parse_enum<T: ViveEnum>(value: &str) -> Result<T, String> {
    T::from_name(value).ok_or_else(|| format!("unknown enum value {value:?}"))
}

fn parse_legacy_enum<T: ViveEnum>(
    value: &str,
    legacy: impl FnOnce(i32) -> Option<T>,
) -> Result<T, String> {
    if let Ok(code) = value.parse::<i32>() {
        return legacy(code).ok_or_else(|| format!("invalid legacy option code {code}"));
    }
    parse_enum(value)
}

/// Parse an exact Java `fieldConfigMap` array key (`PREFIX_0`..`PREFIX_(len-1)`).
/// Non-canonical suffixes (`_01`, `_+1`) and out-of-range indices are not
/// config fields and must be treated as unknown keys, matching Java's
/// `fieldConfigMap.get(name) == null` check.
fn canonical_array_index(key: &str, prefix: &str, len: usize) -> Option<usize> {
    let suffix = key.strip_prefix(prefix)?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if suffix.len() > 1 && suffix.starts_with('0') {
        return None;
    }
    let index = suffix.parse::<usize>().ok()?;
    (index < len).then_some(index)
}

impl VrSettings {
    /// Apply every known pair from a VR profile set map.
    ///
    /// Unknown keys are reported but left untouched, and malformed known
    /// keys keep their previous value, matching Vivecraft's `loadOptions`.
    /// Call [`VrSettings::sanitize`](crate::validation::VrSettingsExt::sanitize)
    /// afterwards to clamp out-of-range values.
    pub fn apply_config_pairs(&mut self, pairs: &BTreeMap<String, String>) -> LoadReport {
        let mut report = LoadReport::default();

        macro_rules! set {
            ($key:expr, $raw_value:expr, $field:expr, $parser:expr) => {{
                let key = $key;
                let raw_value = $raw_value;
                match $parser(raw_value.as_str()) {
                    Ok(parsed) => {
                        $field = parsed;
                        report.applied(key);
                    }
                    Err(message) => report.error(key, raw_value, message),
                }
            }};
        }

        for (entry_key, value) in pairs {
            let key = entry_key.as_str();
            match key {
                "version" => set!(key, value, self.version, parse_i32),
                "stereoProviderPluginID" => {
                    set!(key, value, self.stereo_provider_plugin_id, parse_string)
                }
                "badStereoProviderPluginID" => {
                    set!(key, value, self.bad_stereo_provider_plugin_id, parse_string)
                }
                "smoothRunTickCount" => set!(key, value, self.smooth_run_tick_count, parse_i32),
                "smoothTick" => set!(key, value, self.smooth_tick, parse_bool),
                "reverseHands" => set!(key, value, self.reverse_hands, parse_bool),
                "worldScale" => set!(key, value, self.world_scale, parse_f32),
                "worldRotation" => set!(key, value, self.world_rotation, parse_f32),
                "vrWorldRotationIncrement" => {
                    set!(key, value, self.world_rotation_increment, parse_f32)
                }
                "xSensitivity" => set!(key, value, self.x_sensitivity, parse_f32),
                "ySensitivity" => set!(key, value, self.y_sensitivity, parse_f32),
                "keyholeX" => set!(key, value, self.keyhole_x, parse_f32),
                "headToHmdLength" => set!(key, value, self.head_to_hmd_length, parse_f64),
                "autoCalibration" => set!(key, value, self.auto_calibration, parse_f32),
                "manualCalibration" => set!(key, value, self.manual_calibration, parse_f32),
                "alwaysSimulateKeyboard" => {
                    set!(key, value, self.always_simulate_keyboard, parse_bool)
                }
                "bowMode" => set!(key, value, self.bow_mode, |v: &str| parse_legacy_enum(
                    v,
                    BowMode::from_legacy_code
                )),
                "keyboardKeys" => set!(key, value, self.keyboard_keys, parse_string),
                "keyboardKeysShift" => set!(key, value, self.keyboard_keys_shift, parse_string),
                "hrtfSelection" => set!(key, value, self.hrtf_selection, parse_i32),
                "disableFun" => set!(key, value, self.disable_fun, parse_bool),
                "firstRun" => set!(key, value, self.first_run, parse_bool),
                "rightclickDelay" => {
                    set!(key, value, self.rightclick_delay, |v: &str| parse_enum::<
                        RightClickDelay,
                    >(
                        v
                    ))
                }
                "inertiaFactor" => {
                    set!(
                        key,
                        value,
                        self.inertia_factor,
                        |v: &str| parse_legacy_enum(v, InertiaFactor::from_legacy_code)
                    )
                }
                "walkUpBlocks" => set!(key, value, self.walk_up_blocks, parse_bool),
                "simulateFalling" => set!(key, value, self.simulate_falling, parse_bool),
                "weaponCollisionNew" => set!(key, value, self.weapon_collision, |v: &str| {
                    parse_legacy_enum(v, WeaponCollision::from_legacy_code)
                }),
                "movementSpeedMultiplier" => {
                    set!(key, value, self.movement_speed_multiplier, parse_f32)
                }
                "vrFreeMoveMode" => set!(key, value, self.vr_free_move_mode, |v: &str| {
                    parse_legacy_enum(v, FreeMove::from_legacy_code)
                }),
                "limitedTeleport" => {
                    set!(key, value, self.vr_limited_survival_teleport, parse_bool)
                }
                "teleportLimitUp" => set!(key, value, self.vr_teleport_up_limit, parse_i32),
                "teleportLimitDown" => set!(key, value, self.vr_teleport_down_limit, parse_i32),
                "teleportLimitHoriz" => {
                    set!(key, value, self.vr_teleport_horiz_limit, parse_i32)
                }
                "seated" => set!(key, value, self.seated, parse_bool),
                "seatedhmd" => set!(key, value, self.seated_use_hmd, parse_bool),
                "jumpThreshold" => set!(key, value, self.jump_threshold, parse_f32),
                "sneakThreshold" => set!(key, value, self.sneak_threshold, parse_f32),
                "crawlThreshold" => set!(key, value, self.crawl_threshold, parse_f32),
                "realisticJumpEnabled" => set!(key, value, self.realistic_jump_enabled, parse_bool),
                "realisticSneakEnabled" => {
                    set!(key, value, self.realistic_sneak_enabled, parse_bool)
                }
                "realisticClimbEnabled" => {
                    set!(key, value, self.realistic_climb_enabled, parse_bool)
                }
                "realisticSwimEnabled" => set!(key, value, self.realistic_swim_enabled, parse_bool),
                "realisticRowEnabled" => set!(key, value, self.realistic_row_enabled, parse_bool),
                "backpackSwitching" => set!(key, value, self.backpack_switching, parse_bool),
                // VrOptions.PHYSICAL_GUI.loadOption always returns false,
                // ignoring the stored value.
                "physicalGuiEnabled" => {
                    self.physical_gui_enabled = false;
                    report.applied(key);
                }
                "walkMultiplier" => set!(key, value, self.walk_multiplier, parse_f32),
                "allowCrawling" => set!(key, value, self.allow_crawling, parse_bool),
                "bcbOn" => set!(key, value, self.vr_show_blue_circle_buddy, parse_bool),
                "vehicleRotation" => set!(key, value, self.vehicle_rotation, parse_bool),
                "analogMovement" => set!(key, value, self.analog_movement, parse_bool),
                "autoSprint" => set!(key, value, self.auto_sprint, parse_bool),
                "autoSprintThreshold" => set!(key, value, self.auto_sprint_threshold, parse_f32),
                "originOffset" => set!(key, value, self.origin_offset, parse_vec3),
                "allowStandingOriginOffset" => {
                    set!(key, value, self.allow_standing_origin_offset, parse_bool)
                }
                "seatedFreeMove" => set!(key, value, self.seated_free_move, parse_bool),
                "forceStandingFreeMove" => {
                    set!(key, value, self.force_standing_free_move, parse_bool)
                }
                "useFsaa" => set!(key, value, self.use_fsaa, parse_bool),
                "fovReduction" => set!(key, value, self.use_fov_reduction, parse_bool),
                "fovRedutioncOffset" => set!(key, value, self.fov_reduction_offset, parse_f32),
                "fovReductionMin" => set!(key, value, self.fov_reduction_min, parse_f32),
                "stencilOn" => set!(key, value, self.vr_use_stencil, parse_bool),
                "insideBlockSolidColor" => {
                    set!(key, value, self.inside_block_solid_color, parse_bool)
                }
                "renderScaleFactor" => set!(key, value, self.render_scale_factor, parse_f32),
                "displayMirrorMode" => set!(key, value, self.display_mirror_mode, |v: &str| {
                    parse_legacy_enum(v, MirrorMode::from_legacy_code)
                }),
                "displayMirrorLeftEye" => {
                    set!(key, value, self.display_mirror_left_eye, parse_bool)
                }
                "menuWorldSelection" => set!(key, value, self.menu_world_selection, |v: &str| {
                    parse_legacy_enum(v, MenuWorld::from_legacy_code)
                }),
                "mixedRealityKeyColor" => {
                    set!(key, value, self.mixed_reality_key_color, parse_color)
                }
                "mixedRealityRenderHands" => {
                    set!(key, value, self.mixed_reality_render_hands, parse_bool)
                }
                "mixedRealityUnityLike" => {
                    set!(key, value, self.mixed_reality_unity_like, parse_bool)
                }
                "mixedRealityUndistorted" => {
                    set!(key, value, self.mixed_reality_undistorted, parse_bool)
                }
                "mixedRealityAlphaMask" => {
                    set!(key, value, self.mixed_reality_alpha_mask, parse_bool)
                }
                "mixedRealityFov" => set!(key, value, self.mixed_reality_fov, parse_f32),
                "vrFixedCamposX" => set!(key, value, self.vr_fixed_campos_x, parse_f32),
                "vrFixedCamposY" => set!(key, value, self.vr_fixed_campos_y, parse_f32),
                "vrFixedCamposZ" => set!(key, value, self.vr_fixed_campos_z, parse_f32),
                "vrFixedCamrotW" => set!(key, value, self.vr_fixed_camrot_quat.w, parse_f32),
                "vrFixedCamrotX" => set!(key, value, self.vr_fixed_camrot_quat.x, parse_f32),
                "vrFixedCamrotY" => set!(key, value, self.vr_fixed_camrot_quat.y, parse_f32),
                "vrFixedCamrotZ" => set!(key, value, self.vr_fixed_camrot_quat.z, parse_f32),
                "mrMovingCamOffsetX" => set!(key, value, self.mr_moving_cam_offset_x, parse_f32),
                "mrMovingCamOffsetY" => set!(key, value, self.mr_moving_cam_offset_y, parse_f32),
                "mrMovingCamOffsetZ" => set!(key, value, self.mr_moving_cam_offset_z, parse_f32),
                "mrMovingCamOffsetRotW" => {
                    set!(key, value, self.mr_moving_cam_offset_rot_quat.w, parse_f32)
                }
                "mrMovingCamOffsetRotX" => {
                    set!(key, value, self.mr_moving_cam_offset_rot_quat.x, parse_f32)
                }
                "mrMovingCamOffsetRotY" => {
                    set!(key, value, self.mr_moving_cam_offset_rot_quat.y, parse_f32)
                }
                "mrMovingCamOffsetRotZ" => {
                    set!(key, value, self.mr_moving_cam_offset_rot_quat.z, parse_f32)
                }
                "externalCameraAngleOrder" => {
                    set!(key, value, self.external_camera_angle_order, parse_enum)
                }
                "handCameraFov" => set!(key, value, self.hand_camera_fov, parse_f32),
                "handCameraResScale" => set!(key, value, self.hand_camera_res_scale, parse_f32),
                "mixedRealityRenderCameraModel" => {
                    set!(
                        key,
                        value,
                        self.mixed_reality_render_camera_model,
                        parse_bool
                    )
                }
                "vrTouchHotbar" => set!(key, value, self.vr_touch_hotbar, parse_bool),
                "headHudScale" => set!(key, value, self.hud_scale, parse_f32),
                "hudDistance" => set!(key, value, self.hud_distance, parse_f32),
                "hudPitchOffset" => set!(key, value, self.hud_pitch_offset, parse_f32),
                "hudYawOffset" => set!(key, value, self.hud_yaw_offset, parse_f32),
                "menuAlwaysFollowFace" => {
                    set!(key, value, self.menu_always_follow_face, parse_bool)
                }
                "vrHudLockMode" => set!(key, value, self.vr_hud_lock_mode, |v: &str| {
                    parse_legacy_enum(v, crate::enums::hud_lock_from_legacy_code)
                }),
                "hudOcclusion" => set!(key, value, self.hud_occlusion, parse_bool),
                "crosshairScale" => set!(key, value, self.crosshair_scale, parse_f32),
                "crosshairScalesWithDistance" => {
                    set!(key, value, self.crosshair_scales_with_distance, parse_bool)
                }
                "renderInGameCrosshairMode" => {
                    set!(key, value, self.render_in_game_crosshair_mode, |v: &str| {
                        parse_legacy_enum(v, RenderPointerElement::from_legacy_code)
                    })
                }
                "renderBlockOutlineMode" => {
                    set!(key, value, self.render_block_outline_mode, |v: &str| {
                        parse_legacy_enum(v, RenderPointerElement::from_legacy_code)
                    })
                }
                "hudOpacity" => set!(key, value, self.hud_opacity, parse_f32),
                "menuBackground" => set!(key, value, self.menu_background, parse_bool),
                "menuCrosshairScale" => set!(key, value, self.menu_crosshair_scale, parse_f32),
                "useCrosshairOcclusion" => {
                    set!(key, value, self.use_crosshair_occlusion, parse_bool)
                }
                "seatedHudAltMode" => set!(key, value, self.seated_hud_alt_mode, parse_bool),
                "autoOpenKeyboard" => set!(key, value, self.auto_open_keyboard, parse_bool),
                "forceHardwareDetection" => {
                    set!(key, value, self.force_hardware_detection, parse_i32)
                }
                "radialModeHold" => set!(key, value, self.radial_mode_hold, parse_bool),
                "physicalKeyboard" => set!(key, value, self.physical_keyboard, parse_bool),
                "physicalKeyboardScale" => {
                    set!(key, value, self.physical_keyboard_scale, parse_f32)
                }
                "physicalKeyboardTheme" => {
                    set!(key, value, self.physical_keyboard_theme, |v: &str| {
                        parse_enum::<KeyboardTheme>(v)
                    })
                }
                "allowAdvancedBindings" => {
                    set!(key, value, self.allow_advanced_bindings, parse_bool)
                }
                "chatNotifications" => set!(key, value, self.chat_notifications, |v: &str| {
                    parse_legacy_enum(v, ChatNotifications::from_legacy_code)
                }),
                "chatNotificationSound" => {
                    set!(key, value, self.chat_notification_sound, parse_string)
                }
                "guiAppearOverBlock" => set!(key, value, self.gui_appear_over_block, parse_bool),
                "hideGUI" => set!(key, value, self.hide_gui, parse_bool),
                "monoFOV" => set!(key, value, self.mono_fov, parse_f32),
                _ if key.starts_with("QUICKCOMMAND_") => {
                    if let Some(index) =
                        canonical_array_index(key, "QUICKCOMMAND_", QUICK_COMMANDS_LEN)
                    {
                        set!(key, value, self.vr_quick_commands[index], parse_string)
                    } else {
                        report.unknown.push(key.to_owned());
                    }
                }
                _ if key.starts_with("RADIAL_") => {
                    if let Some(index) = canonical_array_index(key, "RADIAL_", RADIAL_ITEMS_LEN) {
                        set!(key, value, self.vr_radial_items[index], parse_string)
                    } else {
                        report.unknown.push(key.to_owned());
                    }
                }
                _ if key.starts_with("RADIALALT_") => {
                    if let Some(index) = canonical_array_index(key, "RADIALALT_", RADIAL_ITEMS_LEN)
                    {
                        set!(key, value, self.vr_radial_items_alt[index], parse_string)
                    } else {
                        report.unknown.push(key.to_owned());
                    }
                }
                _ => report.unknown.push(key.to_owned()),
            }
        }

        report
    }

    /// Build settings from defaults and a VR profile map.
    pub fn from_config_pairs(pairs: &BTreeMap<String, String>) -> (Self, LoadReport) {
        let mut settings = Self::default();
        let report = settings.apply_config_pairs(pairs);
        (settings, report)
    }

    /// Serialize all known fields to the split-key VR config map.
    pub fn to_config_pairs(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        let mut put = |key: &str, value: String| {
            map.insert(key.to_owned(), value);
        };

        put("version", self.version.to_string());
        put(
            "stereoProviderPluginID",
            self.stereo_provider_plugin_id.clone(),
        );
        put(
            "badStereoProviderPluginID",
            self.bad_stereo_provider_plugin_id.clone(),
        );
        put("smoothRunTickCount", self.smooth_run_tick_count.to_string());
        put("smoothTick", self.smooth_tick.to_string());
        for (index, command) in self.vr_quick_commands.iter().enumerate() {
            put(&format!("QUICKCOMMAND_{index}"), command.clone());
        }
        for (index, item) in self.vr_radial_items.iter().enumerate() {
            put(&format!("RADIAL_{index}"), item.clone());
        }
        for (index, item) in self.vr_radial_items_alt.iter().enumerate() {
            put(&format!("RADIALALT_{index}"), item.clone());
        }
        put("reverseHands", self.reverse_hands.to_string());
        put("worldScale", format_float(self.world_scale));
        put("worldRotation", format_float(self.world_rotation));
        put(
            "vrWorldRotationIncrement",
            format_float(self.world_rotation_increment),
        );
        put("xSensitivity", format_float(self.x_sensitivity));
        put("ySensitivity", format_float(self.y_sensitivity));
        put("keyholeX", format_float(self.keyhole_x));
        put("headToHmdLength", format_double(self.head_to_hmd_length));
        put("autoCalibration", format_float(self.auto_calibration));
        put("manualCalibration", format_float(self.manual_calibration));
        put(
            "alwaysSimulateKeyboard",
            self.always_simulate_keyboard.to_string(),
        );
        put("bowMode", self.bow_mode.name().to_owned());
        put("keyboardKeys", self.keyboard_keys.clone());
        put("keyboardKeysShift", self.keyboard_keys_shift.clone());
        put("hrtfSelection", self.hrtf_selection.to_string());
        put("disableFun", self.disable_fun.to_string());
        put("firstRun", self.first_run.to_string());
        put("rightclickDelay", self.rightclick_delay.name().to_owned());
        put("inertiaFactor", self.inertia_factor.name().to_owned());
        put("walkUpBlocks", self.walk_up_blocks.to_string());
        put("simulateFalling", self.simulate_falling.to_string());
        put(
            "weaponCollisionNew",
            self.weapon_collision.name().to_owned(),
        );
        put(
            "movementSpeedMultiplier",
            format_float(self.movement_speed_multiplier),
        );
        put("vrFreeMoveMode", self.vr_free_move_mode.name().to_owned());
        put(
            "limitedTeleport",
            self.vr_limited_survival_teleport.to_string(),
        );
        put("teleportLimitUp", self.vr_teleport_up_limit.to_string());
        put("teleportLimitDown", self.vr_teleport_down_limit.to_string());
        put(
            "teleportLimitHoriz",
            self.vr_teleport_horiz_limit.to_string(),
        );
        put("seated", self.seated.to_string());
        put("seatedhmd", self.seated_use_hmd.to_string());
        put("jumpThreshold", format_float(self.jump_threshold));
        put("sneakThreshold", format_float(self.sneak_threshold));
        put("crawlThreshold", format_float(self.crawl_threshold));
        put(
            "realisticJumpEnabled",
            self.realistic_jump_enabled.to_string(),
        );
        put(
            "realisticSneakEnabled",
            self.realistic_sneak_enabled.to_string(),
        );
        put(
            "realisticClimbEnabled",
            self.realistic_climb_enabled.to_string(),
        );
        put(
            "realisticSwimEnabled",
            self.realistic_swim_enabled.to_string(),
        );
        put(
            "realisticRowEnabled",
            self.realistic_row_enabled.to_string(),
        );
        put("backpackSwitching", self.backpack_switching.to_string());
        put("physicalGuiEnabled", self.physical_gui_enabled.to_string());
        put("walkMultiplier", format_float(self.walk_multiplier));
        put("allowCrawling", self.allow_crawling.to_string());
        put("bcbOn", self.vr_show_blue_circle_buddy.to_string());
        put("vehicleRotation", self.vehicle_rotation.to_string());
        put("analogMovement", self.analog_movement.to_string());
        put("autoSprint", self.auto_sprint.to_string());
        put(
            "autoSprintThreshold",
            format_float(self.auto_sprint_threshold),
        );
        put("originOffset", self.origin_offset.to_csv());
        put(
            "allowStandingOriginOffset",
            self.allow_standing_origin_offset.to_string(),
        );
        put("seatedFreeMove", self.seated_free_move.to_string());
        put(
            "forceStandingFreeMove",
            self.force_standing_free_move.to_string(),
        );
        put("useFsaa", self.use_fsaa.to_string());
        put("fovReduction", self.use_fov_reduction.to_string());
        put(
            "fovRedutioncOffset",
            format_float(self.fov_reduction_offset),
        );
        put("fovReductionMin", format_float(self.fov_reduction_min));
        put("stencilOn", self.vr_use_stencil.to_string());
        put(
            "insideBlockSolidColor",
            self.inside_block_solid_color.to_string(),
        );
        put("renderScaleFactor", format_float(self.render_scale_factor));
        put(
            "displayMirrorMode",
            self.display_mirror_mode.name().to_owned(),
        );
        put(
            "displayMirrorLeftEye",
            self.display_mirror_left_eye.to_string(),
        );
        put(
            "menuWorldSelection",
            self.menu_world_selection.name().to_owned(),
        );
        put(
            "mixedRealityKeyColor",
            self.mixed_reality_key_color.to_csv(),
        );
        put(
            "mixedRealityRenderHands",
            self.mixed_reality_render_hands.to_string(),
        );
        put(
            "mixedRealityUnityLike",
            self.mixed_reality_unity_like.to_string(),
        );
        put(
            "mixedRealityUndistorted",
            self.mixed_reality_undistorted.to_string(),
        );
        put(
            "mixedRealityAlphaMask",
            self.mixed_reality_alpha_mask.to_string(),
        );
        put("mixedRealityFov", format_float(self.mixed_reality_fov));
        put("vrFixedCamposX", format_float(self.vr_fixed_campos_x));
        put("vrFixedCamposY", format_float(self.vr_fixed_campos_y));
        put("vrFixedCamposZ", format_float(self.vr_fixed_campos_z));
        write_quaternion(&mut put, "vrFixedCamrot", self.vr_fixed_camrot_quat);
        put(
            "mrMovingCamOffsetX",
            format_float(self.mr_moving_cam_offset_x),
        );
        put(
            "mrMovingCamOffsetY",
            format_float(self.mr_moving_cam_offset_y),
        );
        put(
            "mrMovingCamOffsetZ",
            format_float(self.mr_moving_cam_offset_z),
        );
        write_quaternion(
            &mut put,
            "mrMovingCamOffsetRot",
            self.mr_moving_cam_offset_rot_quat,
        );
        put(
            "externalCameraAngleOrder",
            self.external_camera_angle_order.name().to_owned(),
        );
        put("handCameraFov", format_float(self.hand_camera_fov));
        put(
            "handCameraResScale",
            format_float(self.hand_camera_res_scale),
        );
        put(
            "mixedRealityRenderCameraModel",
            self.mixed_reality_render_camera_model.to_string(),
        );
        put("vrTouchHotbar", self.vr_touch_hotbar.to_string());
        put("headHudScale", format_float(self.hud_scale));
        put("hudDistance", format_float(self.hud_distance));
        put("hudPitchOffset", format_float(self.hud_pitch_offset));
        put("hudYawOffset", format_float(self.hud_yaw_offset));
        put(
            "menuAlwaysFollowFace",
            self.menu_always_follow_face.to_string(),
        );
        put("vrHudLockMode", self.vr_hud_lock_mode.name().to_owned());
        put("hudOcclusion", self.hud_occlusion.to_string());
        put("crosshairScale", format_float(self.crosshair_scale));
        put(
            "crosshairScalesWithDistance",
            self.crosshair_scales_with_distance.to_string(),
        );
        put(
            "renderInGameCrosshairMode",
            self.render_in_game_crosshair_mode.name().to_owned(),
        );
        put(
            "renderBlockOutlineMode",
            self.render_block_outline_mode.name().to_owned(),
        );
        put("hudOpacity", format_float(self.hud_opacity));
        put("menuBackground", self.menu_background.to_string());
        put(
            "menuCrosshairScale",
            format_float(self.menu_crosshair_scale),
        );
        put(
            "useCrosshairOcclusion",
            self.use_crosshair_occlusion.to_string(),
        );
        put("seatedHudAltMode", self.seated_hud_alt_mode.to_string());
        put("autoOpenKeyboard", self.auto_open_keyboard.to_string());
        put(
            "forceHardwareDetection",
            self.force_hardware_detection.to_string(),
        );
        put("radialModeHold", self.radial_mode_hold.to_string());
        put("physicalKeyboard", self.physical_keyboard.to_string());
        put(
            "physicalKeyboardScale",
            format_float(self.physical_keyboard_scale),
        );
        put(
            "physicalKeyboardTheme",
            self.physical_keyboard_theme.name().to_owned(),
        );
        put(
            "allowAdvancedBindings",
            self.allow_advanced_bindings.to_string(),
        );
        put(
            "chatNotifications",
            self.chat_notifications.name().to_owned(),
        );
        put(
            "chatNotificationSound",
            self.chat_notification_sound.clone(),
        );
        put("guiAppearOverBlock", self.gui_appear_over_block.to_string());
        put("hideGUI", self.hide_gui.to_string());
        put("monoFOV", format_float(self.mono_fov));
        map
    }

    /// Overwrite all known keys in `target`, keeping any unknown keys that
    /// were preserved from a previous load (matching `ProfileWriter`).
    pub fn write_into_config_map(&self, target: &mut BTreeMap<String, String>) {
        target.extend(self.to_config_pairs());
    }

    /// Encode the VR config map as `key:value` lines.
    pub fn to_config_lines(&self) -> String {
        encode_config_lines(&self.to_config_pairs())
    }

    /// Serialize the struct with serde JSON.
    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Deserialize the struct from serde JSON (missing fields use defaults).
    /// `physicalGuiEnabled` is forced to `false`, matching
    /// `VrOptions.PHYSICAL_GUI.loadOption`.
    pub fn from_json_str(json: &str) -> Result<Self, serde_json::Error> {
        let mut settings: Self = serde_json::from_str(json)?;
        settings.physical_gui_enabled = false;
        Ok(settings)
    }
}

fn write_quaternion(put: &mut impl FnMut(&str, String), base: &str, quat: Quaternion) {
    put(&format!("{base}W"), format_float(quat.w));
    put(&format!("{base}X"), format_float(quat.x));
    put(&format!("{base}Y"), format_float(quat.y));
    put(&format!("{base}Z"), format_float(quat.z));
}

/// The `VrOption` associated with a config key, if the key is directly
/// backed by an option cell. Array and quaternion split keys return `None`.
pub fn option_for_config_key(key: &str) -> Option<VrOption> {
    VrOption::ALL
        .iter()
        .copied()
        .find(|option| option.field_key() == Some(key))
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::enums::HudLock;

    #[test]
    fn default_roundtrip_has_no_unknown_or_error_keys() {
        let settings = VrSettings::default();
        let pairs = settings.to_config_pairs();
        let (mut reloaded, report) = VrSettings::from_config_pairs(&pairs);
        assert_eq!(pairs.len(), 147);
        assert!(report.unknown.is_empty(), "unknown: {:?}", report.unknown);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(report.applied.len(), pairs.len());
        assert_eq!(reloaded.version, 0);
        assert_eq!(reloaded.stereo_provider_plugin_id, "openvr");
        assert_eq!(reloaded.vr_quick_commands, settings.vr_quick_commands);
        assert_eq!(reloaded.vr_radial_items, settings.vr_radial_items);
        assert_eq!(reloaded.vr_fixed_camrot_quat, settings.vr_fixed_camrot_quat);
        assert_eq!(reloaded.origin_offset, settings.origin_offset);
        assert_eq!(
            reloaded.mixed_reality_key_color,
            settings.mixed_reality_key_color
        );
        // Floats written with Java-style trailing .0 parse back as equal.
        reloaded.sanitize();
        assert_eq!(reloaded, settings);
    }

    #[test]
    fn config_keys_match_expected_split_layout() {
        let pairs = VrSettings::default().to_config_pairs();
        assert_eq!(pairs.get("QUICKCOMMAND_0").unwrap(), "/gamemode survival");
        assert_eq!(pairs.get("QUICKCOMMAND_11").unwrap(), "praise the sun!");
        assert_eq!(pairs.get("RADIAL_7").unwrap(), "vivecraft.key.quickTorch");
        assert_eq!(pairs.get("RADIALALT_0").unwrap(), "");
        assert_eq!(pairs.get("vrFixedCamrotW").unwrap(), "0.962");
        assert_eq!(pairs.get("vrFixedCamrotX").unwrap(), "0.125");
        assert_eq!(pairs.get("mrMovingCamOffsetRotW").unwrap(), "1.0");
        assert_eq!(pairs.get("originOffset").unwrap(), "0.0,0.0,0.0");
        assert_eq!(pairs.get("mixedRealityKeyColor").unwrap(), "0,0,0");
        assert_eq!(pairs.get("smoothRunTickCount").unwrap(), "21");
        assert_eq!(pairs.get("headHudScale").unwrap(), "1.0");
        assert_eq!(pairs.get("weaponCollisionNew").unwrap(), "AUTO");
        assert_eq!(pairs.get("fovRedutioncOffset").unwrap(), "0.1");
        assert!(pairs.contains_key("hideGUI"));
        assert!(pairs.contains_key("monoFOV"));
        assert!(!pairs.keys().any(|key| key == "QUICKCOMMAND"));
    }

    #[test]
    fn legacy_numeric_enum_values_are_accepted() {
        let mut pairs = BTreeMap::new();
        pairs.insert("displayMirrorMode".to_owned(), "12".to_owned());
        pairs.insert("vrFreeMoveMode".to_owned(), "5".to_owned());
        pairs.insert("inertiaFactor".to_owned(), "3".to_owned());
        pairs.insert("vrHudLockMode".to_owned(), "1".to_owned());
        pairs.insert("bowMode".to_owned(), "0".to_owned());
        pairs.insert("chatNotifications".to_owned(), "2".to_owned());
        pairs.insert("menuWorldSelection".to_owned(), "1".to_owned());
        pairs.insert("weaponCollisionNew".to_owned(), "1".to_owned());
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(settings.display_mirror_mode, MirrorMode::Single);
        assert_eq!(settings.vr_free_move_mode, FreeMove::Room);
        assert_eq!(settings.inertia_factor, InertiaFactor::Massive);
        assert_eq!(settings.vr_hud_lock_mode, HudLock::Head);
        assert_eq!(settings.bow_mode, BowMode::Off);
        assert_eq!(settings.chat_notifications, ChatNotifications::Sound);
        assert_eq!(settings.menu_world_selection, MenuWorld::Custom);
        assert_eq!(settings.weapon_collision, WeaponCollision::On);
    }

    #[test]
    fn invalid_legacy_codes_and_names_are_reported_and_skipped() {
        let mut pairs = BTreeMap::new();
        pairs.insert("vrHudLockMode".to_owned(), "0".to_owned());
        pairs.insert("displayMirrorMode".to_owned(), "99".to_owned());
        pairs.insert("inertiaFactor".to_owned(), "HUGE".to_owned());
        pairs.insert("worldScale".to_owned(), "not-a-number".to_owned());
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert_eq!(report.errors.len(), 4);
        assert_eq!(settings.vr_hud_lock_mode, HudLock::Wrist);
        assert_eq!(settings.display_mirror_mode, MirrorMode::Cropped);
        assert_eq!(settings.inertia_factor, InertiaFactor::Normal);
        assert_eq!(settings.world_scale, 1.0);
    }

    #[test]
    fn unknown_keys_are_reported_and_preserved() {
        let mut pairs = BTreeMap::new();
        pairs.insert("worldScale".to_owned(), "2.0".to_owned());
        pairs.insert("futureSetting".to_owned(), "hello".to_owned());
        pairs.insert("QUICKCOMMAND_nope".to_owned(), "x".to_owned());
        let (mut settings, report) = VrSettings::from_config_pairs(&pairs);
        assert_eq!(settings.world_scale, 2.0);
        assert_eq!(report.applied, vec!["worldScale"]);
        assert_eq!(
            report.unknown,
            vec!["QUICKCOMMAND_nope".to_owned(), "futureSetting".to_owned()]
        );
        let mut saved = pairs.clone();
        settings.world_scale = 3.0;
        settings.write_into_config_map(&mut saved);
        assert_eq!(saved.get("worldScale").unwrap(), "3.0");
        assert_eq!(saved.get("futureSetting").unwrap(), "hello");
    }

    #[test]
    fn split_key_arrays_and_quaternions_load() {
        let mut pairs = BTreeMap::new();
        pairs.insert("QUICKCOMMAND_0".to_owned(), "/spawn".to_owned());
        pairs.insert("QUICKCOMMAND_11".to_owned(), "gg".to_owned());
        pairs.insert("RADIAL_3".to_owned(), "key.jump".to_owned());
        pairs.insert("RADIALALT_7".to_owned(), "key.sneak".to_owned());
        pairs.insert("vrFixedCamrotW".to_owned(), "1.0".to_owned());
        pairs.insert("vrFixedCamrotX".to_owned(), "0.0".to_owned());
        pairs.insert("mrMovingCamOffsetRotY".to_owned(), "0.5".to_owned());
        pairs.insert("originOffset".to_owned(), "1.0,-2.5,3.25".to_owned());
        pairs.insert("mixedRealityKeyColor".to_owned(), "255,128,0".to_owned());
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(settings.vr_quick_commands[0], "/spawn");
        assert_eq!(settings.vr_quick_commands[11], "gg");
        assert_eq!(settings.vr_radial_items[3], "key.jump");
        assert_eq!(settings.vr_radial_items_alt[7], "key.sneak");
        assert_eq!(
            settings.vr_fixed_camrot_quat,
            Quaternion::new(1.0, 0.0, 0.239, 0.041)
        );
        assert_eq!(settings.mr_moving_cam_offset_rot_quat.y, 0.5);
        assert_eq!(settings.origin_offset, Vec3::new(1.0, -2.5, 3.25));
        assert_eq!(settings.mixed_reality_key_color, RgbColor::new(255, 128, 0));
    }

    #[test]
    fn noncanonical_and_out_of_range_array_keys_are_unknown() {
        let mut pairs = BTreeMap::new();
        for key in [
            "QUICKCOMMAND_01",
            "QUICKCOMMAND_+1",
            "QUICKCOMMAND_12",
            "RADIAL_00",
            "RADIAL_+2",
            "RADIAL_8",
            "RADIALALT_01",
            "RADIALALT_8",
        ] {
            pairs.insert(key.to_owned(), "nope".to_owned());
        }
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(report.applied.is_empty(), "applied: {:?}", report.applied);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(report.unknown.len(), pairs.len());
        assert_eq!(settings, VrSettings::default());
    }

    #[test]
    fn physical_gui_loader_always_forces_false_and_reports_applied() {
        let pairs = BTreeMap::from([("physicalGuiEnabled".to_owned(), "true".to_owned())]);
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(!settings.physical_gui_enabled);
        assert_eq!(report.applied, vec!["physicalGuiEnabled".to_owned()]);
        assert!(report.unknown.is_empty());
        assert!(report.errors.is_empty());

        let mut settings = VrSettings::default();
        settings.physical_gui_enabled = true;
        let report = settings.apply_config_pairs(&BTreeMap::from([(
            "physicalGuiEnabled".to_owned(),
            "not-a-bool".to_owned(),
        )]));
        assert!(!settings.physical_gui_enabled);
        assert_eq!(report.applied, vec!["physicalGuiEnabled".to_owned()]);
        assert!(report.unknown.is_empty());
        assert!(report.errors.is_empty());
    }

    #[test]
    fn from_json_str_forces_physical_gui_false() {
        let settings = VrSettings::from_json_str(r#"{"physicalGuiEnabled":true}"#).unwrap();
        assert!(!settings.physical_gui_enabled);
        let settings = VrSettings::from_json_str(r#"{"physicalGuiEnabled":false}"#).unwrap();
        assert!(!settings.physical_gui_enabled);
    }

    #[test]
    fn csv_config_values_ignore_trailing_empty_and_extra_fields() {
        let mut pairs = BTreeMap::new();
        pairs.insert("originOffset".to_owned(), "1.0,-2.5,3.25,".to_owned());
        pairs.insert("mixedRealityKeyColor".to_owned(), "255,128,0,9".to_owned());
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
        assert_eq!(settings.origin_offset, Vec3::new(1.0, -2.5, 3.25));
        assert_eq!(settings.mixed_reality_key_color, RgbColor::new(255, 128, 0));
    }

    #[test]
    fn default_head_to_hmd_length_serializes_as_java_double() {
        let pairs = VrSettings::default().to_config_pairs();
        assert_eq!(pairs.get("headToHmdLength").unwrap(), "0.10000000149011612");
    }

    #[test]
    fn non_finite_values_serialize_with_java_spellings() {
        let mut settings = VrSettings::default();
        settings.world_scale = f32::INFINITY;
        settings.hud_scale = f32::NEG_INFINITY;
        settings.head_to_hmd_length = f64::NAN;
        let pairs = settings.to_config_pairs();
        assert_eq!(pairs.get("worldScale").unwrap(), "Infinity");
        assert_eq!(pairs.get("headHudScale").unwrap(), "-Infinity");
        assert_eq!(pairs.get("headToHmdLength").unwrap(), "NaN");
    }

    #[test]
    fn lines_roundtrip_value_with_colons() {
        let mut map = BTreeMap::new();
        map.insert("chatNotificationSound".to_owned(), "a:b".to_owned());
        map.insert("empty".to_owned(), String::new());
        let encoded = encode_config_lines(&map);
        let decoded = decode_config_lines(&encoded);
        assert_eq!(decoded, map);
        assert_eq!(split_key_value("key"), ("key", ""));
        assert_eq!(split_key_value("a:b:c"), ("a", "b:c"));
    }

    #[test]
    fn boolean_parsing_matches_java_equals_true() {
        let mut pairs = BTreeMap::new();
        pairs.insert("walkUpBlocks".to_owned(), "TRUE".to_owned());
        pairs.insert("autoSprint".to_owned(), "true".to_owned());
        let (settings, report) = VrSettings::from_config_pairs(&pairs);
        assert!(report.errors.is_empty());
        assert!(!settings.walk_up_blocks);
        assert!(settings.auto_sprint);
    }

    #[test]
    fn option_for_config_key_finds_option_cells() {
        assert_eq!(
            option_for_config_key("headHudScale"),
            Some(VrOption::HudScale)
        );
        assert_eq!(
            option_for_config_key("limitedTeleport"),
            Some(VrOption::LimitTeleport)
        );
        assert_eq!(option_for_config_key("QUICKCOMMAND_0"), None);
    }
}
