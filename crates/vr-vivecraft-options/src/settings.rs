// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's persisted VR settings
// (`org.vivecraft.settings.VRSettings`). Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! All persisted Vivecraft VR settings with their default values.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::enums::{
    AngleOrder, BowMode, ChatNotifications, FreeMove, HudLock, InertiaFactor, KeyboardTheme,
    MenuWorld, MirrorMode, RenderPointerElement, RightClickDelay, WeaponCollision,
};
use crate::math::{DEFAULT_PLAYER_HEIGHT, Quaternion, RgbColor, Vec3};

/// `VRSettings.VERSION`: current settings schema version.
pub const VR_SETTINGS_VERSION: i32 = 2;
/// `VRSettings.UNKNOWN_VERSION`: default for a fresh settings object.
pub const UNKNOWN_VERSION: i32 = 0;
/// Number of quick-command slots.
pub const QUICK_COMMANDS_LEN: usize = 12;
/// Number of radial-menu slots (main and alternate sets).
pub const RADIAL_ITEMS_LEN: usize = 8;

/// Default quick commands (`VRSettings.getQuickCommandsDefaults`).
pub fn default_quick_commands() -> [String; QUICK_COMMANDS_LEN] {
    [
        "/gamemode survival",
        "/gamemode creative",
        "/help",
        "/home",
        "/sethome",
        "/spawn",
        "hi!",
        "bye!",
        "follow me!",
        "take this!",
        "thank you!",
        "praise the sun!",
    ]
    .map(str::to_owned)
}

/// Default main radial menu bindings (`getRadialItemsDefault`).
pub fn default_radial_items() -> [String; RADIAL_ITEMS_LEN] {
    [
        "key.drop",
        "key.chat",
        "vivecraft.key.rotateRight",
        "key.pickItem",
        "vivecraft.key.toggleHandheldCam",
        "vivecraft.key.togglePlayerList",
        "vivecraft.key.rotateLeft",
        "vivecraft.key.quickTorch",
    ]
    .map(str::to_owned)
}

/// Default alternate radial menu bindings (`getRadialItemsAltDefault`).
pub fn default_radial_items_alt() -> [String; RADIAL_ITEMS_LEN] {
    std::array::from_fn(|_| String::new())
}

/// Default physical-keyboard character rows.
pub const DEFAULT_KEYBOARD_KEYS: &str = r#"`1234567890-=qwertyuiop[]\asdfghjkl;':"zxcvbnm,./?<>"#;
/// Default shifted physical-keyboard character rows.
pub const DEFAULT_KEYBOARD_KEYS_SHIFT: &str =
    r#"~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL;':"ZXCVBNM,./?<>"#;

fn default_quick_commands_serde() -> [String; QUICK_COMMANDS_LEN] {
    default_quick_commands()
}

fn default_radial_items_serde() -> [String; RADIAL_ITEMS_LEN] {
    default_radial_items()
}

fn default_radial_items_alt_serde() -> [String; RADIAL_ITEMS_LEN] {
    default_radial_items_alt()
}

fn default_string() -> String {
    String::new()
}

/// The persisted fields of `org.vivecraft.settings.VRSettings`.
///
/// Field names are idiomatic Rust; serde renames use the Vivecraft config
/// keys (the `@SettingField` field name or explicit `config` override).
/// Arrays and quaternions use a single serde key here; the exact
/// `QUICKCOMMAND_0` / `vrFixedCamrotW` split-key form lives in
/// [`crate::codec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrSettings {
    /// Settings schema version (`version`).
    #[serde(rename = "version")]
    pub version: i32,
    /// Stereo provider plugin id (`stereoProviderPluginID`).
    #[serde(rename = "stereoProviderPluginID")]
    pub stereo_provider_plugin_id: String,
    /// Provider id that failed to initialize; swapped in on next start
    /// (`badStereoProviderPluginID`).
    #[serde(rename = "badStereoProviderPluginID", default = "default_string")]
    pub bad_stereo_provider_plugin_id: String,
    /// Smooth tick-time sample count (`smoothRunTickCount`).
    #[serde(rename = "smoothRunTickCount")]
    pub smooth_run_tick_count: i32,
    /// Enable smooth tick timing (`smoothTick`).
    #[serde(rename = "smoothTick")]
    pub smooth_tick: bool,

    // JRBUDDA / quick commands and radial menu
    /// Quick command strings (`QUICKCOMMAND_0..11`).
    #[serde(rename = "QUICKCOMMAND", default = "default_quick_commands_serde")]
    pub vr_quick_commands: [String; QUICK_COMMANDS_LEN],
    /// Main radial menu bindings (`RADIAL_0..7`).
    #[serde(rename = "RADIAL", default = "default_radial_items_serde")]
    pub vr_radial_items: [String; RADIAL_ITEMS_LEN],
    /// Alternate radial menu bindings (`RADIALALT_0..7`).
    #[serde(rename = "RADIALALT", default = "default_radial_items_alt_serde")]
    pub vr_radial_items_alt: [String; RADIAL_ITEMS_LEN],

    // Control
    #[serde(rename = "reverseHands")]
    pub reverse_hands: bool,
    #[serde(rename = "worldScale")]
    pub world_scale: f32,
    #[serde(rename = "worldRotation")]
    pub world_rotation: f32,
    #[serde(rename = "vrWorldRotationIncrement")]
    pub world_rotation_increment: f32,
    #[serde(rename = "xSensitivity")]
    pub x_sensitivity: f32,
    #[serde(rename = "ySensitivity")]
    pub y_sensitivity: f32,
    #[serde(rename = "keyholeX")]
    pub keyhole_x: f32,
    #[serde(rename = "headToHmdLength")]
    pub head_to_hmd_length: f64,
    #[serde(rename = "autoCalibration")]
    pub auto_calibration: f32,
    #[serde(rename = "manualCalibration")]
    pub manual_calibration: f32,
    #[serde(rename = "alwaysSimulateKeyboard")]
    pub always_simulate_keyboard: bool,
    #[serde(rename = "bowMode")]
    pub bow_mode: BowMode,
    #[serde(rename = "keyboardKeys")]
    pub keyboard_keys: String,
    #[serde(rename = "keyboardKeysShift")]
    pub keyboard_keys_shift: String,
    #[serde(rename = "hrtfSelection")]
    pub hrtf_selection: i32,
    #[serde(rename = "disableFun")]
    pub disable_fun: bool,
    #[serde(rename = "firstRun")]
    pub first_run: bool,
    #[serde(rename = "rightclickDelay")]
    pub rightclick_delay: RightClickDelay,

    // Locomotion
    #[serde(rename = "inertiaFactor")]
    pub inertia_factor: InertiaFactor,
    #[serde(rename = "walkUpBlocks")]
    pub walk_up_blocks: bool,
    #[serde(rename = "simulateFalling")]
    pub simulate_falling: bool,
    #[serde(rename = "weaponCollisionNew")]
    pub weapon_collision: WeaponCollision,
    #[serde(rename = "movementSpeedMultiplier")]
    pub movement_speed_multiplier: f32,
    #[serde(rename = "vrFreeMoveMode")]
    pub vr_free_move_mode: FreeMove,
    #[serde(rename = "limitedTeleport")]
    pub vr_limited_survival_teleport: bool,
    #[serde(rename = "teleportLimitUp")]
    pub vr_teleport_up_limit: i32,
    #[serde(rename = "teleportLimitDown")]
    pub vr_teleport_down_limit: i32,
    #[serde(rename = "teleportLimitHoriz")]
    pub vr_teleport_horiz_limit: i32,
    #[serde(rename = "seated")]
    pub seated: bool,
    #[serde(rename = "seatedhmd")]
    pub seated_use_hmd: bool,
    #[serde(rename = "jumpThreshold")]
    pub jump_threshold: f32,
    #[serde(rename = "sneakThreshold")]
    pub sneak_threshold: f32,
    #[serde(rename = "crawlThreshold")]
    pub crawl_threshold: f32,
    #[serde(rename = "realisticJumpEnabled")]
    pub realistic_jump_enabled: bool,
    #[serde(rename = "realisticSneakEnabled")]
    pub realistic_sneak_enabled: bool,
    #[serde(rename = "realisticClimbEnabled")]
    pub realistic_climb_enabled: bool,
    #[serde(rename = "realisticSwimEnabled")]
    pub realistic_swim_enabled: bool,
    #[serde(rename = "realisticRowEnabled")]
    pub realistic_row_enabled: bool,
    #[serde(rename = "backpackSwitching")]
    pub backpack_switching: bool,
    #[serde(rename = "physicalGuiEnabled")]
    pub physical_gui_enabled: bool,
    #[serde(rename = "walkMultiplier")]
    pub walk_multiplier: f32,
    #[serde(rename = "allowCrawling")]
    pub allow_crawling: bool,
    #[serde(rename = "bcbOn")]
    pub vr_show_blue_circle_buddy: bool,
    #[serde(rename = "vehicleRotation")]
    pub vehicle_rotation: bool,
    #[serde(rename = "analogMovement")]
    pub analog_movement: bool,
    #[serde(rename = "autoSprint")]
    pub auto_sprint: bool,
    #[serde(rename = "autoSprintThreshold")]
    pub auto_sprint_threshold: f32,
    #[serde(rename = "originOffset")]
    pub origin_offset: Vec3,
    #[serde(rename = "allowStandingOriginOffset")]
    pub allow_standing_origin_offset: bool,
    #[serde(rename = "seatedFreeMove")]
    pub seated_free_move: bool,
    #[serde(rename = "forceStandingFreeMove")]
    pub force_standing_free_move: bool,

    // Rendering
    #[serde(rename = "useFsaa")]
    pub use_fsaa: bool,
    #[serde(rename = "fovReduction")]
    pub use_fov_reduction: bool,
    /// Config keeps Vivecraft's original spelling (`fovRedutioncOffset`).
    #[serde(rename = "fovRedutioncOffset")]
    pub fov_reduction_offset: f32,
    #[serde(rename = "fovReductionMin")]
    pub fov_reduction_min: f32,
    #[serde(rename = "stencilOn")]
    pub vr_use_stencil: bool,
    #[serde(rename = "insideBlockSolidColor")]
    pub inside_block_solid_color: bool,
    #[serde(rename = "renderScaleFactor")]
    pub render_scale_factor: f32,
    #[serde(rename = "displayMirrorMode")]
    pub display_mirror_mode: MirrorMode,
    #[serde(rename = "displayMirrorLeftEye")]
    pub display_mirror_left_eye: bool,
    #[serde(rename = "menuWorldSelection")]
    pub menu_world_selection: MenuWorld,

    // Mixed Reality
    #[serde(rename = "mixedRealityKeyColor")]
    pub mixed_reality_key_color: RgbColor,
    #[serde(rename = "mixedRealityRenderHands")]
    pub mixed_reality_render_hands: bool,
    #[serde(rename = "mixedRealityUnityLike")]
    pub mixed_reality_unity_like: bool,
    #[serde(rename = "mixedRealityUndistorted")]
    pub mixed_reality_undistorted: bool,
    #[serde(rename = "mixedRealityAlphaMask")]
    pub mixed_reality_alpha_mask: bool,
    #[serde(rename = "mixedRealityFov")]
    pub mixed_reality_fov: f32,
    #[serde(rename = "vrFixedCamposX")]
    pub vr_fixed_campos_x: f32,
    #[serde(rename = "vrFixedCamposY")]
    pub vr_fixed_campos_y: f32,
    #[serde(rename = "vrFixedCamposZ")]
    pub vr_fixed_campos_z: f32,
    /// `vrFixedCamrotW/X/Y/Z` as one quaternion.
    #[serde(rename = "vrFixedCamrot")]
    pub vr_fixed_camrot_quat: Quaternion,
    #[serde(rename = "mrMovingCamOffsetX")]
    pub mr_moving_cam_offset_x: f32,
    #[serde(rename = "mrMovingCamOffsetY")]
    pub mr_moving_cam_offset_y: f32,
    #[serde(rename = "mrMovingCamOffsetZ")]
    pub mr_moving_cam_offset_z: f32,
    /// `mrMovingCamOffsetRotW/X/Y/Z` as one quaternion.
    #[serde(rename = "mrMovingCamOffsetRot")]
    pub mr_moving_cam_offset_rot_quat: Quaternion,
    #[serde(rename = "externalCameraAngleOrder")]
    pub external_camera_angle_order: AngleOrder,
    #[serde(rename = "handCameraFov")]
    pub hand_camera_fov: f32,
    #[serde(rename = "handCameraResScale")]
    pub hand_camera_res_scale: f32,
    #[serde(rename = "mixedRealityRenderCameraModel")]
    pub mixed_reality_render_camera_model: bool,

    // HUD / GUI
    #[serde(rename = "vrTouchHotbar")]
    pub vr_touch_hotbar: bool,
    #[serde(rename = "headHudScale")]
    pub hud_scale: f32,
    #[serde(rename = "hudDistance")]
    pub hud_distance: f32,
    #[serde(rename = "hudPitchOffset")]
    pub hud_pitch_offset: f32,
    #[serde(rename = "hudYawOffset")]
    pub hud_yaw_offset: f32,
    #[serde(rename = "menuAlwaysFollowFace")]
    pub menu_always_follow_face: bool,
    #[serde(rename = "vrHudLockMode")]
    pub vr_hud_lock_mode: HudLock,
    #[serde(rename = "hudOcclusion")]
    pub hud_occlusion: bool,
    #[serde(rename = "crosshairScale")]
    pub crosshair_scale: f32,
    #[serde(rename = "crosshairScalesWithDistance")]
    pub crosshair_scales_with_distance: bool,
    #[serde(rename = "renderInGameCrosshairMode")]
    pub render_in_game_crosshair_mode: RenderPointerElement,
    #[serde(rename = "renderBlockOutlineMode")]
    pub render_block_outline_mode: RenderPointerElement,
    #[serde(rename = "hudOpacity")]
    pub hud_opacity: f32,
    #[serde(rename = "menuBackground")]
    pub menu_background: bool,
    #[serde(rename = "menuCrosshairScale")]
    pub menu_crosshair_scale: f32,
    #[serde(rename = "useCrosshairOcclusion")]
    pub use_crosshair_occlusion: bool,
    #[serde(rename = "seatedHudAltMode")]
    pub seated_hud_alt_mode: bool,
    #[serde(rename = "autoOpenKeyboard")]
    pub auto_open_keyboard: bool,
    #[serde(rename = "forceHardwareDetection")]
    pub force_hardware_detection: i32,
    #[serde(rename = "radialModeHold")]
    pub radial_mode_hold: bool,
    #[serde(rename = "physicalKeyboard")]
    pub physical_keyboard: bool,
    #[serde(rename = "physicalKeyboardScale")]
    pub physical_keyboard_scale: f32,
    #[serde(rename = "physicalKeyboardTheme")]
    pub physical_keyboard_theme: KeyboardTheme,
    #[serde(rename = "allowAdvancedBindings")]
    pub allow_advanced_bindings: bool,
    #[serde(rename = "chatNotifications")]
    pub chat_notifications: ChatNotifications,
    #[serde(rename = "chatNotificationSound")]
    pub chat_notification_sound: String,
    #[serde(rename = "guiAppearOverBlock")]
    pub gui_appear_over_block: bool,

    /// Deprecated mirror of vanilla `options.hideGui` (`hideGUI`).
    #[serde(rename = "hideGUI")]
    pub hide_gui: bool,
    /// Deprecated dummy field for vanilla FOV (`monoFOV`).
    #[serde(rename = "monoFOV")]
    pub mono_fov: f32,
}

impl Default for VrSettings {
    fn default() -> Self {
        Self {
            version: UNKNOWN_VERSION,
            stereo_provider_plugin_id: "openvr".to_owned(),
            bad_stereo_provider_plugin_id: String::new(),
            smooth_run_tick_count: 21,
            smooth_tick: false,
            vr_quick_commands: default_quick_commands(),
            vr_radial_items: default_radial_items(),
            vr_radial_items_alt: default_radial_items_alt(),
            reverse_hands: false,
            world_scale: 1.0,
            world_rotation: 0.0,
            world_rotation_increment: 45.0,
            x_sensitivity: 1.0,
            y_sensitivity: 1.0,
            keyhole_x: 15.0,
            head_to_hmd_length: 0.10_f32 as f64,
            auto_calibration: -1.0,
            manual_calibration: -1.0,
            always_simulate_keyboard: false,
            bow_mode: BowMode::On,
            keyboard_keys: DEFAULT_KEYBOARD_KEYS.to_owned(),
            keyboard_keys_shift: DEFAULT_KEYBOARD_KEYS_SHIFT.to_owned(),
            hrtf_selection: 0,
            disable_fun: false,
            first_run: true,
            rightclick_delay: RightClickDelay::Vanilla,
            inertia_factor: InertiaFactor::Normal,
            walk_up_blocks: true,
            simulate_falling: true,
            weapon_collision: WeaponCollision::Auto,
            movement_speed_multiplier: 1.0,
            vr_free_move_mode: FreeMove::Controller,
            vr_limited_survival_teleport: true,
            vr_teleport_up_limit: 1,
            vr_teleport_down_limit: 4,
            vr_teleport_horiz_limit: 16,
            seated: false,
            seated_use_hmd: false,
            jump_threshold: 0.05,
            sneak_threshold: 0.4,
            crawl_threshold: 0.82,
            realistic_jump_enabled: true,
            realistic_sneak_enabled: true,
            realistic_climb_enabled: true,
            realistic_swim_enabled: true,
            realistic_row_enabled: true,
            backpack_switching: true,
            physical_gui_enabled: false,
            walk_multiplier: 1.0,
            allow_crawling: true,
            vr_show_blue_circle_buddy: true,
            vehicle_rotation: true,
            analog_movement: true,
            auto_sprint: true,
            auto_sprint_threshold: 0.9,
            origin_offset: Vec3::ZERO,
            allow_standing_origin_offset: false,
            seated_free_move: false,
            force_standing_free_move: false,
            use_fsaa: true,
            use_fov_reduction: false,
            fov_reduction_offset: 0.1,
            fov_reduction_min: 0.25,
            vr_use_stencil: true,
            inside_block_solid_color: false,
            render_scale_factor: 1.0,
            display_mirror_mode: MirrorMode::Cropped,
            display_mirror_left_eye: false,
            menu_world_selection: MenuWorld::Both,
            mixed_reality_key_color: RgbColor::BLACK,
            mixed_reality_render_hands: false,
            mixed_reality_unity_like: true,
            mixed_reality_undistorted: true,
            mixed_reality_alpha_mask: false,
            mixed_reality_fov: 40.0,
            vr_fixed_campos_x: -1.0,
            vr_fixed_campos_y: 2.4,
            vr_fixed_campos_z: 2.7,
            vr_fixed_camrot_quat: Quaternion::new(0.962, 0.125, 0.239, 0.041),
            mr_moving_cam_offset_x: 0.0,
            mr_moving_cam_offset_y: 0.0,
            mr_moving_cam_offset_z: 0.0,
            mr_moving_cam_offset_rot_quat: Quaternion::IDENTITY,
            external_camera_angle_order: AngleOrder::Xzy,
            hand_camera_fov: 70.0,
            hand_camera_res_scale: 1.0,
            mixed_reality_render_camera_model: true,
            vr_touch_hotbar: true,
            hud_scale: 1.0,
            hud_distance: 1.25,
            hud_pitch_offset: -2.0,
            hud_yaw_offset: 0.0,
            menu_always_follow_face: false,
            vr_hud_lock_mode: HudLock::Wrist,
            hud_occlusion: true,
            crosshair_scale: 1.0,
            crosshair_scales_with_distance: false,
            render_in_game_crosshair_mode: RenderPointerElement::Always,
            render_block_outline_mode: RenderPointerElement::Always,
            hud_opacity: 1.0,
            menu_background: false,
            menu_crosshair_scale: 1.0,
            use_crosshair_occlusion: true,
            seated_hud_alt_mode: true,
            auto_open_keyboard: false,
            force_hardware_detection: 0,
            radial_mode_hold: true,
            physical_keyboard: true,
            physical_keyboard_scale: 1.0,
            physical_keyboard_theme: KeyboardTheme::Default,
            allow_advanced_bindings: false,
            chat_notifications: ChatNotifications::None,
            chat_notification_sound: "block.note_block.bell".to_owned(),
            gui_appear_over_block: true,
            hide_gui: false,
            mono_fov: 0.0,
        }
    }
}

impl VrSettings {
    /// Fresh settings with Vivecraft's defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// `VRSettings.loadDefaults()`: reload the built-in Vivecraft defaults.
    ///
    /// Java stores a `defaults` JSON snapshot captured at construction and
    /// reloads it here; the isolated Rust model has no mutable defaults
    /// snapshot, so it resets to [`VrSettings::default`].
    pub fn load_defaults(&mut self) {
        *self = Self::default();
    }

    /// `VRSettings.resetSettings()`: reload defaults (`loadDefaults()`).
    pub fn reset_settings(&mut self) {
        self.load_defaults();
    }

    /// `AutoCalibration.getPlayerHeight()`: seated mode always reports the
    /// default eye height (1.52 m); otherwise a manual calibration value
    /// other than -1 is used, falling back to 1.52 m.
    pub fn player_height(&self) -> f32 {
        if self.seated {
            DEFAULT_PLAYER_HEIGHT
        } else if self.manual_calibration != -1.0 {
            self.manual_calibration
        } else {
            DEFAULT_PLAYER_HEIGHT
        }
    }

    /// `Minecraft` startup fallback: if `badStereoProviderPluginID` is set,
    /// promote it to `stereoProviderPluginID` and clear it.
    pub fn apply_provider_fallback(&mut self) -> bool {
        if self.bad_stereo_provider_plugin_id.is_empty() {
            return false;
        }
        self.stereo_provider_plugin_id = std::mem::take(&mut self.bad_stereo_provider_plugin_id);
        true
    }

    /// Wrap `worldRotation` into `[0, 360)`.
    pub fn normalize_world_rotation(&mut self) {
        if self.world_rotation.is_finite() {
            self.world_rotation = self.world_rotation.rem_euclid(360.0);
            if self.world_rotation == 360.0 {
                self.world_rotation = 0.0;
            }
        } else {
            self.world_rotation = 0.0;
        }
    }
}

/// Pure model of `org.vivecraft.settings.AutoCalibration`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoCalibration;

impl AutoCalibration {
    /// `AutoCalibration.defaultHeight`.
    pub const DEFAULT_HEIGHT: f32 = DEFAULT_PLAYER_HEIGHT;

    /// `AutoCalibration.calibrateManual()`: store the average HMD pivot
    /// height (the 0.5 s history sample supplied by the caller) in
    /// `manualCalibration` and return the rounded height percentage used by
    /// Vivecraft's `heightset` chat message.
    pub fn calibrate_manual(settings: &mut VrSettings, average_hmd_pivot_y: f32) -> i32 {
        settings.manual_calibration = average_hmd_pivot_y;
        (100.0 * f64::from(settings.player_height()) / f64::from(DEFAULT_PLAYER_HEIGHT)).round()
            as i32
    }
}

/// Parse `keyboardtheme.txt` entries (`id=r,g,b`, `#` comments ignored) into
/// key id -> RGB colors, following `PhysicalKeyboard`'s CUSTOM-theme reader.
/// Malformed lines are skipped like Java's per-line catch.
///
/// Deliberate hardening: Java's `RGBAColor(int, int, int, int)` stores
/// unbounded floats (`r / 255.0`, so out-of-range/negative channels are
/// accepted as float colors); this crate's bounded `RgbColor` (`u8`) clamps
/// channels to `0..=255` instead.
pub fn parse_keyboard_theme(text: &str) -> BTreeMap<i32, RgbColor> {
    let mut theme = BTreeMap::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((id_part, color_part)) = line.split_once('=') else {
            continue;
        };
        let Ok(id) = id_part.parse::<i32>() else {
            continue;
        };
        let mut channels = color_part.split(',');
        let (Some(r), Some(g), Some(b)) = (channels.next(), channels.next(), channels.next())
        else {
            continue;
        };
        let (Ok(r), Ok(g), Ok(b)) = (r.parse::<i32>(), g.parse::<i32>(), b.parse::<i32>()) else {
            continue;
        };
        theme.insert(
            id,
            RgbColor::new(
                r.clamp(0, 255) as u8,
                g.clamp(0, 255) as u8,
                b.clamp(0, 255) as u8,
            ),
        );
    }
    theme
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_vivecraft() {
        let settings = VrSettings::default();
        assert_eq!(settings.version, 0);
        assert_eq!(settings.stereo_provider_plugin_id, "openvr");
        assert_eq!(settings.smooth_run_tick_count, 21);
        assert_eq!(settings.world_scale, 1.0);
        assert_eq!(settings.world_rotation_increment, 45.0);
        assert_eq!(settings.keyhole_x, 15.0);
        assert_eq!(settings.head_to_hmd_length, 0.10_f32 as f64);
        assert_eq!(settings.auto_calibration, -1.0);
        assert_eq!(settings.manual_calibration, -1.0);
        assert_eq!(settings.bow_mode, BowMode::On);
        assert_eq!(settings.rightclick_delay, RightClickDelay::Vanilla);
        assert_eq!(settings.inertia_factor, InertiaFactor::Normal);
        assert_eq!(settings.weapon_collision, WeaponCollision::Auto);
        assert_eq!(settings.vr_free_move_mode, FreeMove::Controller);
        assert_eq!(settings.vr_teleport_up_limit, 1);
        assert_eq!(settings.vr_teleport_down_limit, 4);
        assert_eq!(settings.vr_teleport_horiz_limit, 16);
        assert_eq!(settings.jump_threshold, 0.05);
        assert_eq!(settings.sneak_threshold, 0.4);
        assert_eq!(settings.crawl_threshold, 0.82);
        assert_eq!(settings.auto_sprint_threshold, 0.9);
        assert_eq!(settings.fov_reduction_offset, 0.1);
        assert_eq!(settings.fov_reduction_min, 0.25);
        assert!(!settings.use_fov_reduction);
        assert_eq!(settings.display_mirror_mode, MirrorMode::Cropped);
        assert_eq!(settings.menu_world_selection, MenuWorld::Both);
        assert_eq!(settings.mixed_reality_key_color, RgbColor::BLACK);
        assert_eq!(settings.mixed_reality_fov, 40.0);
        assert_eq!(settings.vr_fixed_campos_x, -1.0);
        assert_eq!(settings.vr_fixed_campos_y, 2.4);
        assert_eq!(settings.vr_fixed_campos_z, 2.7);
        assert_eq!(
            settings.vr_fixed_camrot_quat,
            Quaternion::new(0.962, 0.125, 0.239, 0.041)
        );
        assert_eq!(settings.mr_moving_cam_offset_rot_quat, Quaternion::IDENTITY);
        assert_eq!(settings.external_camera_angle_order, AngleOrder::Xzy);
        assert_eq!(settings.hand_camera_fov, 70.0);
        assert_eq!(settings.hud_scale, 1.0);
        assert_eq!(settings.hud_distance, 1.25);
        assert_eq!(settings.hud_pitch_offset, -2.0);
        assert_eq!(settings.vr_hud_lock_mode, HudLock::Wrist);
        assert_eq!(
            settings.render_in_game_crosshair_mode,
            RenderPointerElement::Always
        );
        assert_eq!(settings.force_hardware_detection, 0);
        assert_eq!(settings.physical_keyboard_theme, KeyboardTheme::Default);
        assert_eq!(settings.chat_notifications, ChatNotifications::None);
        assert_eq!(settings.chat_notification_sound, "block.note_block.bell");
        assert!(!settings.hide_gui);
        assert_eq!(settings.mono_fov, 0.0);
        assert!(settings.first_run);
        assert!(!settings.seated);
        assert!(!settings.physical_gui_enabled);
    }

    #[test]
    fn load_defaults_and_reset_settings_restore_defaults() {
        let mut settings = VrSettings::default();
        settings.world_scale = 3.0;
        settings.hide_gui = true;
        settings.vr_quick_commands[0] = "/changed".to_owned();
        settings.load_defaults();
        assert_eq!(settings, VrSettings::default());

        settings.seated = true;
        settings.hud_scale = 2.0;
        settings.reset_settings();
        assert_eq!(settings, VrSettings::default());
    }

    #[test]
    fn auto_calibration_manual_sets_height_and_percent() {
        let mut settings = VrSettings::default();
        assert_eq!(AutoCalibration::DEFAULT_HEIGHT, 1.52);
        let percent = AutoCalibration::calibrate_manual(&mut settings, 1.9);
        assert_eq!(settings.manual_calibration, 1.9);
        assert_eq!(settings.player_height(), 1.9);
        assert_eq!(percent, 125);
        settings.seated = true;
        assert_eq!(settings.player_height(), 1.52);
    }

    #[test]
    fn keyboard_theme_parser_skips_bad_lines_and_clamps_channels() {
        let theme = parse_keyboard_theme(
            "# comment\n\n0=255,0,128\n500=0,255,0\n700=300,-5,10,9\nbad line\nx=1,2,3\n701=1,2\n702=1,2,z\n",
        );
        assert_eq!(theme.len(), 3);
        assert_eq!(theme.get(&0), Some(&RgbColor::new(255, 0, 128)));
        assert_eq!(theme.get(&500), Some(&RgbColor::new(0, 255, 0)));
        assert_eq!(theme.get(&700), Some(&RgbColor::new(255, 0, 10)));
        assert!(!theme.contains_key(&701));
        assert!(!theme.contains_key(&702));
    }

    #[test]
    fn default_arrays_match_vivecraft() {
        let settings = VrSettings::default();
        assert_eq!(settings.vr_quick_commands[0], "/gamemode survival");
        assert_eq!(settings.vr_quick_commands[11], "praise the sun!");
        assert_eq!(settings.vr_radial_items[0], "key.drop");
        assert_eq!(settings.vr_radial_items[7], "vivecraft.key.quickTorch");
        assert!(settings.vr_radial_items_alt.iter().all(String::is_empty));
        assert_eq!(
            settings.keyboard_keys,
            "`1234567890-=qwertyuiop[]\\asdfghjkl;':\"zxcvbnm,./?<>"
        );
        assert_eq!(
            settings.keyboard_keys_shift,
            "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL;':\"ZXCVBNM,./?<>"
        );
    }

    #[test]
    fn player_height_matches_auto_calibration() {
        let mut settings = VrSettings::default();
        assert_eq!(settings.player_height(), 1.52);
        settings.manual_calibration = 1.8;
        assert_eq!(settings.player_height(), 1.8);
        settings.seated = true;
        assert_eq!(settings.player_height(), 1.52);
    }

    #[test]
    fn provider_fallback_swaps_ids_once() {
        let mut settings = VrSettings::default();
        settings.stereo_provider_plugin_id = "bad".to_owned();
        assert!(!settings.apply_provider_fallback());
        assert_eq!(settings.stereo_provider_plugin_id, "bad");
        settings.bad_stereo_provider_plugin_id = "openvr".to_owned();
        assert!(settings.apply_provider_fallback());
        assert_eq!(settings.stereo_provider_plugin_id, "openvr");
        assert!(settings.bad_stereo_provider_plugin_id.is_empty());
        assert!(!settings.apply_provider_fallback());
    }

    #[test]
    fn world_rotation_normalizes_into_positive_range() {
        let mut settings = VrSettings::default();
        settings.world_rotation = -45.0;
        settings.normalize_world_rotation();
        assert_eq!(settings.world_rotation, 315.0);
        settings.world_rotation = 720.0;
        settings.normalize_world_rotation();
        assert_eq!(settings.world_rotation, 0.0);
        settings.world_rotation = f32::NAN;
        settings.normalize_world_rotation();
        assert_eq!(settings.world_rotation, 0.0);
    }

    #[test]
    fn serde_json_roundtrip() {
        let mut settings = VrSettings::default();
        settings.world_scale = 2.0;
        settings.display_mirror_mode = MirrorMode::Single;
        settings.vr_quick_commands[0] = "/time set day".to_owned();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"headHudScale\":1.0"));
        assert!(json.contains("\"QUICKCOMMAND\":["));
        let parsed: VrSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, settings);
    }

    #[test]
    fn serde_json_defaults_missing_fields() {
        let parsed: VrSettings = serde_json::from_str("{\"worldScale\":2.5}").unwrap();
        assert_eq!(parsed.world_scale, 2.5);
        assert_eq!(parsed.world_rotation_increment, 45.0);
        assert_eq!(parsed.stereo_provider_plugin_id, "openvr");
    }
}
