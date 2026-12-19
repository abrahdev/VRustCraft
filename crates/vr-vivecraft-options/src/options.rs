// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's `VRSettings.VrOptions`
// metadata, slider conversions and key-color cycling. Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! The `VrOptions` enum: option names, UI metadata, slider ranges and the
//! special world-scale / rotation-increment conversions.

use serde::{Deserialize, Serialize};

use crate::enums::ViveEnum;
use crate::math::RgbColor;
use crate::settings::VrSettings;

macro_rules! define_vr_options {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        /// `VRSettings.VrOptions`, in Java ordinal order.
        #[repr(usize)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum VrOption {
            $(
                #[serde(rename = $name)]
                $variant,
            )+
        }

        impl VrOption {
            /// Every option in Java ordinal order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The Java enum constant name.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }

            /// Look up an option by its exact Java enum constant name.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Java enum ordinal.
            pub const fn ordinal(self) -> usize {
                self as usize
            }
        }
    };
}

define_vr_options! {
    Dummy => "DUMMY",
    HudScale => "HUD_SCALE",
    HudDistance => "HUD_DISTANCE",
    HudLockTo => "HUD_LOCK_TO",
    HudOpacity => "HUD_OPACITY",
    HudHide => "HUD_HIDE",
    RenderMenuBackground => "RENDER_MENU_BACKGROUND",
    HudOcclusion => "HUD_OCCLUSION",
    MenuAlwaysFollowFace => "MENU_ALWAYS_FOLLOW_FACE",
    CrosshairOcclusion => "CROSSHAIR_OCCLUSION",
    CrosshairScale => "CROSSHAIR_SCALE",
    MenuCrosshairScale => "MENU_CROSSHAIR_SCALE",
    RenderCrosshairMode => "RENDER_CROSSHAIR_MODE",
    ChatNotifications => "CHAT_NOTIFICATIONS",
    ChatNotificationSound => "CHAT_NOTIFICATION_SOUND",
    CrosshairScalesWithDistance => "CROSSHAIR_SCALES_WITH_DISTANCE",
    RenderBlockOutlineMode => "RENDER_BLOCK_OUTLINE_MODE",
    AutoOpenKeyboard => "AUTO_OPEN_KEYBOARD",
    RadialModeHold => "RADIAL_MODE_HOLD",
    PhysicalKeyboard => "PHYSICAL_KEYBOARD",
    PhysicalKeyboardScale => "PHYSICAL_KEYBOARD_SCALE",
    PhysicalKeyboardTheme => "PHYSICAL_KEYBOARD_THEME",
    GuiAppearOverBlock => "GUI_APPEAR_OVER_BLOCK",
    Fsaa => "FSAA",
    MirrorDisplay => "MIRROR_DISPLAY",
    MirrorEye => "MIRROR_EYE",
    MixedRealityKeyColor => "MIXED_REALITY_KEY_COLOR",
    MixedRealityRenderHands => "MIXED_REALITY_RENDER_HANDS",
    MixedRealityUnityLike => "MIXED_REALITY_UNITY_LIKE",
    MixedRealityUndistorted => "MIXED_REALITY_UNDISTORTED",
    MixedRealityAlphaMask => "MIXED_REALITY_ALPHA_MASK",
    MixedRealityFov => "MIXED_REALITY_FOV",
    WalkUpBlocks => "WALK_UP_BLOCKS",
    MovementMultiplier => "MOVEMENT_MULTIPLIER",
    InertiaFactor => "INERTIA_FACTOR",
    SimulateFalling => "SIMULATE_FALLING",
    WeaponCollision => "WEAPON_COLLISION",
    AllowCrawling => "ALLOW_CRAWLING",
    LimitTeleport => "LIMIT_TELEPORT",
    ReverseHands => "REVERSE_HANDS",
    StencilOn => "STENCIL_ON",
    BcbOn => "BCB_ON",
    WorldScale => "WORLD_SCALE",
    WorldRotation => "WORLD_ROTATION",
    WorldRotationIncrement => "WORLD_ROTATION_INCREMENT",
    TouchHotbar => "TOUCH_HOTBAR",
    PlayModeSeated => "PLAY_MODE_SEATED",
    RenderScalefactor => "RENDER_SCALEFACTOR",
    MonoFov => "MONO_FOV",
    HandheldCameraFov => "HANDHELD_CAMERA_FOV",
    HandheldCameraRenderScale => "HANDHELD_CAMERA_RENDER_SCALE",
    MixedRealityRenderCameraModel => "MIXED_REALITY_RENDER_CAMERA_MODEL",
    RealisticJump => "REALISTIC_JUMP",
    RealisticSneak => "REALISTIC_SNEAK",
    PhysicalGui => "PHYSICAL_GUI",
    RealisticClimb => "REALISTIC_CLIMB",
    RealisticSwim => "REALISTIC_SWIM",
    RealisticRow => "REALISTIC_ROW",
    WalkMultiplier => "WALK_MULTIPLIER",
    FreemoveMode => "FREEMOVE_MODE",
    VehicleRotation => "VEHICLE_ROTATION",
    ResetOrigin => "RESET_ORIGIN",
    XSensitivity => "X_SENSITIVITY",
    YSensitivity => "Y_SENSITIVITY",
    Keyhole => "KEYHOLE",
    FovReduction => "FOV_REDUCTION",
    FovReductionMin => "FOV_REDUCTION_MIN",
    FovReductionOffset => "FOV_REDUCTION_OFFSET",
    SeatedHmd => "SEATED_HMD",
    SeatedHudXhair => "SEATED_HUD_XHAIR",
    BackpackSwitch => "BACKPACK_SWITCH",
    AnalogMovement => "ANALOG_MOVEMENT",
    AutoSprint => "AUTO_SPRINT",
    AutoSprintThreshold => "AUTO_SPRINT_THRESHOLD",
    BowMode => "BOW_MODE",
    TeleportDownLimit => "TELEPORT_DOWN_LIMIT",
    TeleportUpLimit => "TELEPORT_UP_LIMIT",
    TeleportHorizLimit => "TELEPORT_HORIZ_LIMIT",
    AllowStandingOriginOffset => "ALLOW_STANDING_ORIGIN_OFFSET",
    SeatedFreeMove => "SEATED_FREE_MOVE",
    ForceStandingFreeMove => "FORCE_STANDING_FREE_MOVE",
    AllowAdvancedBindings => "ALLOW_ADVANCED_BINDINGS",
    MenuWorldSelection => "MENU_WORLD_SELECTION",
    HrtfSelection => "HRTF_SELECTION",
    ReloadExternalCamera => "RELOAD_EXTERNAL_CAMERA",
    RightClickDelay => "RIGHT_CLICK_DELAY",
}

/// Slider metadata for a float option.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptionSlider {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    /// Number of decimals shown; negative means display as a percentage.
    pub decimal_places: i32,
}

impl VrOption {
    /// Whether the option is driven by a float slider.
    pub const fn is_float(self) -> bool {
        matches!(
            self,
            Self::HudScale
                | Self::HudDistance
                | Self::HudOpacity
                | Self::CrosshairScale
                | Self::MenuCrosshairScale
                | Self::PhysicalKeyboardScale
                | Self::MixedRealityFov
                | Self::MovementMultiplier
                | Self::WorldScale
                | Self::WorldRotation
                | Self::WorldRotationIncrement
                | Self::RenderScalefactor
                | Self::MonoFov
                | Self::HandheldCameraFov
                | Self::HandheldCameraRenderScale
                | Self::WalkMultiplier
                | Self::XSensitivity
                | Self::YSensitivity
                | Self::Keyhole
                | Self::FovReductionMin
                | Self::FovReductionOffset
                | Self::AutoSprintThreshold
                | Self::TeleportDownLimit
                | Self::TeleportUpLimit
                | Self::TeleportHorizLimit
        )
    }

    /// The Java `enumBoolean` flag: true for toggle/cycle buttons.
    pub const fn enum_boolean(self) -> bool {
        !self.is_float()
            && !matches!(
                self,
                Self::PhysicalKeyboardTheme
                    | Self::MixedRealityKeyColor
                    | Self::MenuWorldSelection
                    | Self::HrtfSelection
                    | Self::ReloadExternalCamera
                    | Self::RightClickDelay
            )
    }

    /// Slider metadata; non-float options report the Java no-arg constructor
    /// defaults `(0, 1, 0, 0)`.
    pub const fn slider(self) -> OptionSlider {
        let (min, max, step, decimal_places) = match self {
            Self::HudScale => (0.35, 2.5, 0.01, -1),
            Self::HudDistance => (0.25, 5.0, 0.01, 2),
            Self::HudOpacity => (0.15, 1.0, 0.05, -1),
            Self::CrosshairScale => (0.25, 1.0, 0.01, -1),
            Self::MenuCrosshairScale => (0.25, 2.5, 0.05, -1),
            Self::PhysicalKeyboardScale => (0.75, 1.5, 0.01, -1),
            Self::MixedRealityFov => (0.0, 179.0, 1.0, 0),
            Self::MovementMultiplier => (0.15, 1.3, 0.01, 2),
            Self::WorldScale => (0.0, 29.0, 1.0, 2),
            Self::WorldRotation => (0.0, 360.0, 30.0, 0),
            Self::WorldRotationIncrement => (-1.0, 4.0, 1.0, 0),
            Self::RenderScalefactor => (0.1, 9.0, 0.1, 0),
            Self::MonoFov => (0.0, 179.0, 1.0, 0),
            Self::HandheldCameraFov => (0.0, 179.0, 1.0, 0),
            Self::HandheldCameraRenderScale => (0.5, 3.0, 0.25, 0),
            Self::WalkMultiplier => (1.0, 10.0, 0.1, 1),
            Self::XSensitivity => (0.1, 5.0, 0.01, 2),
            Self::YSensitivity => (0.1, 5.0, 0.01, 2),
            Self::Keyhole => (0.0, 40.0, 5.0, 0),
            Self::FovReductionMin => (0.1, 0.7, 0.05, 2),
            Self::FovReductionOffset => (0.0, 0.3, 0.01, 2),
            Self::AutoSprintThreshold => (0.5, 1.0, 0.01, 2),
            Self::TeleportDownLimit => (0.0, 16.0, 1.0, 0),
            Self::TeleportUpLimit => (0.0, 4.0, 1.0, 0),
            Self::TeleportHorizLimit => (0.0, 32.0, 1.0, 0),
            _ => (0.0, 1.0, 0.0, 0),
        };
        OptionSlider {
            min,
            max,
            step,
            decimal_places,
        }
    }

    pub const fn value_min(self) -> f32 {
        self.slider().min
    }

    pub const fn value_max(self) -> f32 {
        self.slider().max
    }

    pub const fn decimal_places(self) -> i32 {
        self.slider().decimal_places
    }

    /// Button label language key (`vivecraft.options.<NAME>`).
    pub fn label_lang_key(self) -> String {
        format!("vivecraft.options.{}", self.name())
    }

    /// `(trueLangKey, falseLangKey)` for boolean options, matching the
    /// constructor arguments in `VrOptions`.
    pub const fn boolean_lang_keys(self) -> (&'static str, &'static str) {
        match self {
            Self::MenuAlwaysFollowFace => ("vivecraft.options.always", "vivecraft.options.seated"),
            Self::RadialModeHold => ("vivecraft.options.hold", "vivecraft.options.press"),
            Self::PhysicalKeyboard => (
                "vivecraft.options.keyboard.physical",
                "vivecraft.options.keyboard.pointer",
            ),
            Self::MirrorEye => ("vivecraft.options.left", "vivecraft.options.right"),
            Self::MixedRealityUnityLike => {
                ("vivecraft.options.unity", "vivecraft.options.sidebyside")
            }
            Self::PlayModeSeated => ("vivecraft.options.seated", "vivecraft.options.standing"),
            Self::MixedRealityRenderCameraModel
            | Self::AllowStandingOriginOffset
            | Self::ForceStandingFreeMove
            | Self::AllowAdvancedBindings => ("vivecraft.options.yes", "vivecraft.options.no"),
            Self::SeatedHmd => ("vivecraft.options.hmd", "vivecraft.options.crosshair"),
            Self::SeatedHudXhair => ("vivecraft.options.crosshair", "vivecraft.options.hmd"),
            Self::SeatedFreeMove => ("vivecraft.options.freemove", "vivecraft.options.teleport"),
            _ => ("options.on", "options.off"),
        }
    }

    /// The persisted config field this option controls, or `None` for
    /// action-only options (`DUMMY`, `RESET_ORIGIN`, `RELOAD_EXTERNAL_CAMERA`).
    pub const fn field_key(self) -> Option<&'static str> {
        match self {
            Self::HudScale => Some("headHudScale"),
            Self::HudDistance => Some("hudDistance"),
            Self::HudLockTo => Some("vrHudLockMode"),
            Self::HudOpacity => Some("hudOpacity"),
            Self::HudHide => Some("hideGUI"),
            Self::RenderMenuBackground => Some("menuBackground"),
            Self::HudOcclusion => Some("hudOcclusion"),
            Self::MenuAlwaysFollowFace => Some("menuAlwaysFollowFace"),
            Self::CrosshairOcclusion => Some("useCrosshairOcclusion"),
            Self::CrosshairScale => Some("crosshairScale"),
            Self::MenuCrosshairScale => Some("menuCrosshairScale"),
            Self::RenderCrosshairMode => Some("renderInGameCrosshairMode"),
            Self::ChatNotifications => Some("chatNotifications"),
            Self::ChatNotificationSound => Some("chatNotificationSound"),
            Self::CrosshairScalesWithDistance => Some("crosshairScalesWithDistance"),
            Self::RenderBlockOutlineMode => Some("renderBlockOutlineMode"),
            Self::AutoOpenKeyboard => Some("autoOpenKeyboard"),
            Self::RadialModeHold => Some("radialModeHold"),
            Self::PhysicalKeyboard => Some("physicalKeyboard"),
            Self::PhysicalKeyboardScale => Some("physicalKeyboardScale"),
            Self::PhysicalKeyboardTheme => Some("physicalKeyboardTheme"),
            Self::GuiAppearOverBlock => Some("guiAppearOverBlock"),
            Self::Fsaa => Some("useFsaa"),
            Self::MirrorDisplay => Some("displayMirrorMode"),
            Self::MirrorEye => Some("displayMirrorLeftEye"),
            Self::MixedRealityKeyColor => Some("mixedRealityKeyColor"),
            Self::MixedRealityRenderHands => Some("mixedRealityRenderHands"),
            Self::MixedRealityUnityLike => Some("mixedRealityUnityLike"),
            Self::MixedRealityUndistorted => Some("mixedRealityUndistorted"),
            Self::MixedRealityAlphaMask => Some("mixedRealityAlphaMask"),
            Self::MixedRealityFov => Some("mixedRealityFov"),
            Self::WalkUpBlocks => Some("walkUpBlocks"),
            Self::MovementMultiplier => Some("movementSpeedMultiplier"),
            Self::InertiaFactor => Some("inertiaFactor"),
            Self::SimulateFalling => Some("simulateFalling"),
            Self::WeaponCollision => Some("weaponCollisionNew"),
            Self::AllowCrawling => Some("allowCrawling"),
            Self::LimitTeleport => Some("limitedTeleport"),
            Self::ReverseHands => Some("reverseHands"),
            Self::StencilOn => Some("stencilOn"),
            Self::BcbOn => Some("bcbOn"),
            Self::WorldScale => Some("worldScale"),
            Self::WorldRotation => Some("worldRotation"),
            Self::WorldRotationIncrement => Some("vrWorldRotationIncrement"),
            Self::TouchHotbar => Some("vrTouchHotbar"),
            Self::PlayModeSeated => Some("seated"),
            Self::RenderScalefactor => Some("renderScaleFactor"),
            Self::MonoFov => Some("monoFOV"),
            Self::HandheldCameraFov => Some("handCameraFov"),
            Self::HandheldCameraRenderScale => Some("handCameraResScale"),
            Self::MixedRealityRenderCameraModel => Some("mixedRealityRenderCameraModel"),
            Self::RealisticJump => Some("realisticJumpEnabled"),
            Self::RealisticSneak => Some("realisticSneakEnabled"),
            Self::PhysicalGui => Some("physicalGuiEnabled"),
            Self::RealisticClimb => Some("realisticClimbEnabled"),
            Self::RealisticSwim => Some("realisticSwimEnabled"),
            Self::RealisticRow => Some("realisticRowEnabled"),
            Self::WalkMultiplier => Some("walkMultiplier"),
            Self::FreemoveMode => Some("vrFreeMoveMode"),
            Self::VehicleRotation => Some("vehicleRotation"),
            Self::XSensitivity => Some("xSensitivity"),
            Self::YSensitivity => Some("ySensitivity"),
            Self::Keyhole => Some("keyholeX"),
            Self::FovReduction => Some("fovReduction"),
            Self::FovReductionMin => Some("fovReductionMin"),
            Self::FovReductionOffset => Some("fovRedutioncOffset"),
            Self::SeatedHmd => Some("seatedhmd"),
            Self::SeatedHudXhair => Some("seatedHudAltMode"),
            Self::BackpackSwitch => Some("backpackSwitching"),
            Self::AnalogMovement => Some("analogMovement"),
            Self::AutoSprint => Some("autoSprint"),
            Self::AutoSprintThreshold => Some("autoSprintThreshold"),
            Self::BowMode => Some("bowMode"),
            Self::TeleportDownLimit => Some("teleportLimitDown"),
            Self::TeleportUpLimit => Some("teleportLimitUp"),
            Self::TeleportHorizLimit => Some("teleportLimitHoriz"),
            Self::AllowStandingOriginOffset => Some("allowStandingOriginOffset"),
            Self::SeatedFreeMove => Some("seatedFreeMove"),
            Self::ForceStandingFreeMove => Some("forceStandingFreeMove"),
            Self::AllowAdvancedBindings => Some("allowAdvancedBindings"),
            Self::MenuWorldSelection => Some("menuWorldSelection"),
            Self::HrtfSelection => Some("hrtfSelection"),
            Self::RightClickDelay => Some("rightclickDelay"),
            Self::Dummy | Self::ResetOrigin | Self::ReloadExternalCamera => None,
        }
    }

    /// `true` for options that are UI actions without a persisted field.
    pub const fn is_action(self) -> bool {
        matches!(
            self,
            Self::Dummy | Self::ResetOrigin | Self::ReloadExternalCamera
        )
    }

    /// `true` for the option whose Java save/load hooks redirect to vanilla
    /// `options.hideGui`.
    pub const fn forwards_to_vanilla_hide_gui(self) -> bool {
        matches!(self, Self::HudHide)
    }

    /// `true` for the option whose Java slider hooks read/write vanilla
    /// `options.fov`.
    pub const fn forwards_to_vanilla_fov(self) -> bool {
        matches!(self, Self::MonoFov)
    }

    /// `snapToStep` from `VrOptions`.
    pub fn snap_to_step(self, value: f32) -> f32 {
        let slider = self.slider();
        if slider.step > 0.0 {
            slider.step * (value / slider.step).round()
        } else {
            value
        }
    }

    /// `normalizeValue`: map a raw option value onto the `0..=1` slider.
    pub fn normalize_value(self, value: f32) -> f64 {
        let slider = self.slider();
        let snapped = self.snap_to_step(value);
        let normalized = (snapped - slider.min) / (slider.max - slider.min);
        f64::from(normalized).clamp(0.0, 1.0)
    }

    /// `denormalizeValue`: map a `0..=1` slider onto the raw option range.
    pub fn denormalize_value(self, normalized: f32) -> f32 {
        let slider = self.slider();
        let clamped = normalized.clamp(0.0, 1.0);
        let raw = slider.min + (slider.max - slider.min) * clamped;
        self.snap_to_step(raw)
    }

    /// The special `setOptionFloatValue` transform for the raw slider value.
    ///
    /// For most options this is the identity. `WORLD_SCALE` maps slider
    /// indices 0..=29 to the Vivecraft scale table and
    /// `WORLD_ROTATION_INCREMENT` maps -1..=4 to 0/10/36/45/90/180 degrees.
    pub fn apply_special_float(self, raw: f32) -> f32 {
        match self {
            Self::WorldScale => {
                if raw == 0.0 {
                    0.1
                } else if raw == 1.0 {
                    0.25
                } else if (2.0..=17.0).contains(&raw) {
                    raw * 0.1 + 0.3
                } else if raw == 18.0 {
                    3.0
                } else if raw == 19.0 {
                    4.0
                } else if raw == 20.0 {
                    6.0
                } else if raw == 21.0 {
                    8.0
                } else if raw == 22.0 {
                    10.0
                } else if raw == 23.0 {
                    12.0
                } else if raw == 24.0 {
                    16.0
                } else if raw == 25.0 {
                    20.0
                } else if raw == 26.0 {
                    30.0
                } else if raw == 27.0 {
                    50.0
                } else if raw == 28.0 {
                    75.0
                } else if raw == 29.0 {
                    100.0
                } else {
                    1.0
                }
            }
            Self::WorldRotationIncrement => {
                if raw == -1.0 {
                    0.0
                } else if raw == 0.0 {
                    10.0
                } else if raw == 1.0 {
                    36.0
                } else if raw == 2.0 {
                    45.0
                } else if raw == 3.0 {
                    90.0
                } else if raw == 4.0 {
                    180.0
                } else {
                    45.0
                }
            }
            _ => raw,
        }
    }

    /// The special `getOptionFloatValue` transform from a stored value to the
    /// raw slider value.
    pub fn special_value_to_float(self, value: f32) -> f32 {
        match self {
            Self::WorldScale => {
                if value == 0.1 {
                    0.0
                } else if value == 0.25 {
                    1.0
                } else if (0.5..=2.0).contains(&value) {
                    (value / 0.1) - 3.0
                } else if value == 3.0 {
                    18.0
                } else if value == 4.0 {
                    19.0
                } else if value == 6.0 {
                    20.0
                } else if value == 8.0 {
                    21.0
                } else if value == 10.0 {
                    22.0
                } else if value == 12.0 {
                    23.0
                } else if value == 16.0 {
                    24.0
                } else if value == 20.0 {
                    25.0
                } else if value == 30.0 {
                    26.0
                } else if value == 50.0 {
                    27.0
                } else if value == 75.0 {
                    28.0
                } else if value == 100.0 {
                    29.0
                } else {
                    7.0
                }
            }
            Self::WorldRotationIncrement => {
                if value == 0.0 {
                    -1.0
                } else if value == 10.0 {
                    0.0
                } else if value == 36.0 {
                    1.0
                } else if value == 45.0 {
                    2.0
                } else if value == 90.0 {
                    3.0
                } else if value == 180.0 {
                    4.0
                } else {
                    2.0
                }
            }
            _ => value,
        }
    }

    /// Map a stored option value to its `0..=1` normalized slider position.
    pub fn value_to_slider(self, value: f32) -> f64 {
        self.normalize_value(self.special_value_to_float(value))
    }

    /// Apply a `0..=1` slider position, returning the stored option value.
    pub fn slider_to_value(self, normalized: f32) -> f32 {
        let raw = self.denormalize_value(normalized);
        self.apply_special_float(raw)
    }

    /// The stored value for this option in `settings`.
    ///
    /// Action-only options (`DUMMY`, `RESET_ORIGIN`, `RELOAD_EXTERNAL_CAMERA`)
    /// return `None`. `MONO_FOV` reports the deprecated persisted `monoFOV`
    /// field; the vanilla FOV mirroring lives in the game layer.
    pub fn value_in(self, settings: &VrSettings) -> Option<OptionValue> {
        use OptionValue::{Bool, Color, Enum, Float, Int, String as Text};
        let value = match self {
            Self::Dummy | Self::ResetOrigin | Self::ReloadExternalCamera => return None,
            Self::HudScale => Float(settings.hud_scale),
            Self::HudHide => Bool(settings.hide_gui),
            Self::HudDistance => Float(settings.hud_distance),
            Self::HudLockTo => Enum(settings.vr_hud_lock_mode.name().to_owned()),
            Self::HudOpacity => Float(settings.hud_opacity),
            Self::RenderMenuBackground => Bool(settings.menu_background),
            Self::HudOcclusion => Bool(settings.hud_occlusion),
            Self::MenuAlwaysFollowFace => Bool(settings.menu_always_follow_face),
            Self::CrosshairOcclusion => Bool(settings.use_crosshair_occlusion),
            Self::CrosshairScale => Float(settings.crosshair_scale),
            Self::MenuCrosshairScale => Float(settings.menu_crosshair_scale),
            Self::RenderCrosshairMode => {
                Enum(settings.render_in_game_crosshair_mode.name().to_owned())
            }
            Self::ChatNotifications => Enum(settings.chat_notifications.name().to_owned()),
            Self::ChatNotificationSound => Text(settings.chat_notification_sound.clone()),
            Self::CrosshairScalesWithDistance => Bool(settings.crosshair_scales_with_distance),
            Self::RenderBlockOutlineMode => {
                Enum(settings.render_block_outline_mode.name().to_owned())
            }
            Self::AutoOpenKeyboard => Bool(settings.auto_open_keyboard),
            Self::RadialModeHold => Bool(settings.radial_mode_hold),
            Self::PhysicalKeyboard => Bool(settings.physical_keyboard),
            Self::PhysicalKeyboardScale => Float(settings.physical_keyboard_scale),
            Self::PhysicalKeyboardTheme => Enum(settings.physical_keyboard_theme.name().to_owned()),
            Self::GuiAppearOverBlock => Bool(settings.gui_appear_over_block),
            Self::Fsaa => Bool(settings.use_fsaa),
            Self::MirrorDisplay => Enum(settings.display_mirror_mode.name().to_owned()),
            Self::MirrorEye => Bool(settings.display_mirror_left_eye),
            Self::MixedRealityKeyColor => Color(settings.mixed_reality_key_color),
            Self::MixedRealityRenderHands => Bool(settings.mixed_reality_render_hands),
            Self::MixedRealityUnityLike => Bool(settings.mixed_reality_unity_like),
            Self::MixedRealityUndistorted => Bool(settings.mixed_reality_undistorted),
            Self::MixedRealityAlphaMask => Bool(settings.mixed_reality_alpha_mask),
            Self::MixedRealityFov => Float(settings.mixed_reality_fov),
            Self::WalkUpBlocks => Bool(settings.walk_up_blocks),
            Self::MovementMultiplier => Float(settings.movement_speed_multiplier),
            Self::InertiaFactor => Enum(settings.inertia_factor.name().to_owned()),
            Self::SimulateFalling => Bool(settings.simulate_falling),
            Self::WeaponCollision => Enum(settings.weapon_collision.name().to_owned()),
            Self::AllowCrawling => Bool(settings.allow_crawling),
            Self::LimitTeleport => Bool(settings.vr_limited_survival_teleport),
            Self::ReverseHands => Bool(settings.reverse_hands),
            Self::StencilOn => Bool(settings.vr_use_stencil),
            Self::BcbOn => Bool(settings.vr_show_blue_circle_buddy),
            Self::WorldScale => Float(settings.world_scale),
            Self::WorldRotation => Float(settings.world_rotation),
            Self::WorldRotationIncrement => Float(settings.world_rotation_increment),
            Self::TouchHotbar => Bool(settings.vr_touch_hotbar),
            Self::PlayModeSeated => Bool(settings.seated),
            Self::RenderScalefactor => Float(settings.render_scale_factor),
            Self::MonoFov => Float(settings.mono_fov),
            Self::HandheldCameraFov => Float(settings.hand_camera_fov),
            Self::HandheldCameraRenderScale => Float(settings.hand_camera_res_scale),
            Self::MixedRealityRenderCameraModel => Bool(settings.mixed_reality_render_camera_model),
            Self::RealisticJump => Bool(settings.realistic_jump_enabled),
            Self::RealisticSneak => Bool(settings.realistic_sneak_enabled),
            Self::PhysicalGui => Bool(settings.physical_gui_enabled),
            Self::RealisticClimb => Bool(settings.realistic_climb_enabled),
            Self::RealisticSwim => Bool(settings.realistic_swim_enabled),
            Self::RealisticRow => Bool(settings.realistic_row_enabled),
            Self::WalkMultiplier => Float(settings.walk_multiplier),
            Self::FreemoveMode => Enum(settings.vr_free_move_mode.name().to_owned()),
            Self::VehicleRotation => Bool(settings.vehicle_rotation),
            Self::XSensitivity => Float(settings.x_sensitivity),
            Self::YSensitivity => Float(settings.y_sensitivity),
            Self::Keyhole => Float(settings.keyhole_x),
            Self::FovReduction => Bool(settings.use_fov_reduction),
            Self::FovReductionMin => Float(settings.fov_reduction_min),
            Self::FovReductionOffset => Float(settings.fov_reduction_offset),
            Self::SeatedHmd => Bool(settings.seated_use_hmd),
            Self::SeatedHudXhair => Bool(settings.seated_hud_alt_mode),
            Self::BackpackSwitch => Bool(settings.backpack_switching),
            Self::AnalogMovement => Bool(settings.analog_movement),
            Self::AutoSprint => Bool(settings.auto_sprint),
            Self::AutoSprintThreshold => Float(settings.auto_sprint_threshold),
            Self::BowMode => Enum(settings.bow_mode.name().to_owned()),
            Self::TeleportDownLimit => Int(settings.vr_teleport_down_limit),
            Self::TeleportUpLimit => Int(settings.vr_teleport_up_limit),
            Self::TeleportHorizLimit => Int(settings.vr_teleport_horiz_limit),
            Self::AllowStandingOriginOffset => Bool(settings.allow_standing_origin_offset),
            Self::SeatedFreeMove => Bool(settings.seated_free_move),
            Self::ForceStandingFreeMove => Bool(settings.force_standing_free_move),
            Self::AllowAdvancedBindings => Bool(settings.allow_advanced_bindings),
            Self::MenuWorldSelection => Enum(settings.menu_world_selection.name().to_owned()),
            Self::HrtfSelection => Int(settings.hrtf_selection),
            Self::RightClickDelay => Enum(settings.rightclick_delay.name().to_owned()),
        };
        Some(value)
    }

    /// Pure persisted-state part of Java `VrOptions.onOptionChange`.
    ///
    /// Runtime-only hooks are intentionally out of scope for this isolated
    /// crate: mirror/mixed-reality framebuffer reinitialisation (PCVR
    /// renderer), `WORLD_SCALE` room recentering (`VRPlayer`), HRTF sound
    /// engine reload, physical-keyboard scale application and OpenVR/SteamVR
    /// provider updates all belong to the game layer.
    pub fn on_option_change(self, settings: &mut VrSettings) {
        if self == Self::WorldRotationIncrement {
            settings.world_rotation = 0.0;
        }
    }

    /// Apply `VRSettings.setOptionValue` to `settings` (without saving).
    /// Returns whether the option changed state.
    ///
    /// Mirrors the pure cases: boolean toggles, `OptionEnum` cycling,
    /// `MIRROR_DISPLAY` skipping `MIXED_REALITY`, `MIXED_REALITY_KEY_COLOR`
    /// preset cycling, and the `HUD_HIDE` mirror of `hide_gui`. The Java
    /// string/int cycles over runtime registries (`CHAT_NOTIFICATION_SOUND`,
    /// `HRTF_SELECTION`) and action-only options return `false`.
    pub fn set_option_value(self, settings: &mut VrSettings) -> bool {
        match self {
            Self::Dummy | Self::ResetOrigin | Self::ReloadExternalCamera => return false,
            Self::HudHide => {
                settings.hide_gui = !settings.hide_gui;
            }
            Self::MirrorDisplay => {
                settings.display_mirror_mode = settings.display_mirror_mode.next_button_value();
            }
            Self::MixedRealityKeyColor => {
                settings.mixed_reality_key_color = next_key_color(settings.mixed_reality_key_color);
            }
            Self::ChatNotificationSound | Self::HrtfSelection => return false,
            _ => {
                let changed = if let Some(value) = self.bool_field_mut(settings) {
                    *value = !*value;
                    true
                } else {
                    self.cycle_enum(settings)
                };
                if !changed {
                    return false;
                }
            }
        }
        self.on_option_change(settings);
        true
    }

    /// Apply `VRSettings.setOptionFloatValue` to `settings` (without saving or
    /// server-override clamping). Returns `false` for non-float options.
    ///
    /// `WORLD_SCALE` and `WORLD_ROTATION_INCREMENT` apply their Java slider
    /// transforms; teleport limits are truncated to integers like Java's
    /// `Integer.TYPE` field assignment. `MONO_FOV` stores the value in the
    /// `monoFOV` mirror field (the game layer forwards it to vanilla FOV).
    pub fn set_option_float_value(self, settings: &mut VrSettings, value: f32) -> bool {
        if !self.is_float() {
            return false;
        }
        let transformed = self.apply_special_float(value);
        match self {
            Self::HudScale => settings.hud_scale = transformed,
            Self::HudDistance => settings.hud_distance = transformed,
            Self::HudOpacity => settings.hud_opacity = transformed,
            Self::CrosshairScale => settings.crosshair_scale = transformed,
            Self::MenuCrosshairScale => settings.menu_crosshair_scale = transformed,
            Self::PhysicalKeyboardScale => settings.physical_keyboard_scale = transformed,
            Self::MixedRealityFov => settings.mixed_reality_fov = transformed,
            Self::MovementMultiplier => settings.movement_speed_multiplier = transformed,
            Self::WorldScale => settings.world_scale = transformed,
            Self::WorldRotation => settings.world_rotation = transformed,
            Self::WorldRotationIncrement => settings.world_rotation_increment = transformed,
            Self::RenderScalefactor => settings.render_scale_factor = transformed,
            Self::MonoFov => settings.mono_fov = transformed,
            Self::HandheldCameraFov => settings.hand_camera_fov = transformed,
            Self::HandheldCameraRenderScale => settings.hand_camera_res_scale = transformed,
            Self::WalkMultiplier => settings.walk_multiplier = transformed,
            Self::XSensitivity => settings.x_sensitivity = transformed,
            Self::YSensitivity => settings.y_sensitivity = transformed,
            Self::Keyhole => settings.keyhole_x = transformed,
            Self::FovReductionMin => settings.fov_reduction_min = transformed,
            Self::FovReductionOffset => settings.fov_reduction_offset = transformed,
            Self::AutoSprintThreshold => settings.auto_sprint_threshold = transformed,
            Self::TeleportDownLimit => settings.vr_teleport_down_limit = transformed as i32,
            Self::TeleportUpLimit => settings.vr_teleport_up_limit = transformed as i32,
            Self::TeleportHorizLimit => settings.vr_teleport_horiz_limit = transformed as i32,
            _ => return false,
        }
        self.on_option_change(settings);
        true
    }

    /// Pure formatting behind Java `getButtonDisplayString` /
    /// `VrOptions.getDisplayString`. `prefix` is prepended verbatim (usually
    /// the translated label plus `": "`); tokens that Java translates with
    /// `Lang.get` are returned as language keys because this crate has no
    /// language resources. The teleport-limit template combines its language
    /// key and formatted argument (`vivecraft.options.teleportlimit: N Blocks`).
    pub fn display_string(self, settings: &VrSettings, prefix: &str) -> String {
        let Some(value) = self.value_in(settings) else {
            return self.label_lang_key();
        };
        match (self, value) {
            (Self::HudOpacity, OptionValue::Float(v)) if v > 0.99 => {
                format!("{prefix}vivecraft.options.opaque")
            }
            (Self::HudDistance, OptionValue::Float(v)) => {
                format!("{prefix}{}m", format_fixed_half_up(v, 2))
            }
            (Self::WorldScale, OptionValue::Float(v)) => {
                format!("{prefix}{}x", format_fixed_half_up(v, 2))
            }
            (Self::WorldRotation, OptionValue::Float(v)) => {
                format!("{prefix}{}°", format_fixed_half_up(v, 0))
            }
            (Self::WorldRotationIncrement, OptionValue::Float(v)) => {
                if v == 0.0 {
                    format!("{prefix}vivecraft.options.smooth")
                } else {
                    format!("{prefix}{}°", format_fixed_half_up(v, 0))
                }
            }
            (Self::MixedRealityFov, OptionValue::Float(v))
            | (Self::HandheldCameraFov, OptionValue::Float(v))
            | (Self::Keyhole, OptionValue::Float(v))
            | (Self::MonoFov, OptionValue::Float(v)) => {
                format!("{prefix}{}°", format_fixed_half_up(v, 0))
            }
            (Self::RenderScalefactor, OptionValue::Float(v)) => format!(
                "{prefix}{}% ({}x{})",
                java_math_round(v * 100.0),
                (1920.0 * f64::from(v).sqrt()).ceil() as i64,
                (1080.0 * f64::from(v).sqrt()).ceil() as i64
            ),
            (Self::HandheldCameraRenderScale, OptionValue::Float(v)) => format!(
                "{prefix}{}x{}",
                java_math_round(1920.0 * v),
                java_math_round(1080.0 * v)
            ),
            (Self::TeleportDownLimit, OptionValue::Int(v))
            | (Self::TeleportUpLimit, OptionValue::Int(v))
            | (Self::TeleportHorizLimit, OptionValue::Int(v)) => {
                if v > 0 {
                    format!("{prefix}vivecraft.options.teleportlimit: {v} Blocks")
                } else {
                    format!("{prefix}options.off")
                }
            }
            (Self::HrtfSelection, OptionValue::Int(v)) => match v {
                -1 => format!("{prefix}options.off"),
                0 => format!("{prefix}vivecraft.options.default"),
                // Java resolves Library.hrtfList.get(i - 1); the HRTF table is
                // runtime/OpenVR data, so use a stable prefixed fallback.
                _ => format!("{prefix}HRTF {v}"),
            },
            (Self::MixedRealityKeyColor, OptionValue::Color(color)) => {
                match KEY_COLOR_PRESETS
                    .iter()
                    .find(|(preset, _)| *preset == color)
                {
                    Some((_, lang_key)) => format!("{prefix}{lang_key}"),
                    None => format!("{prefix}{} {} {}", color.r, color.g, color.b),
                }
            }
            (Self::ChatNotificationSound, OptionValue::String(text)) => {
                format!("{prefix}{text}")
            }
            (Self::HudHide, OptionValue::Bool(flag)) => {
                let key = if flag {
                    "vivecraft.options.yes"
                } else {
                    "vivecraft.options.no"
                };
                format!("{prefix}{key}")
            }
            (_, OptionValue::Bool(flag)) => {
                let (yes, no) = self.boolean_lang_keys();
                let key = if flag { yes } else { no };
                format!("{prefix}{key}")
            }
            (_, OptionValue::Enum(_)) => {
                format!("{prefix}{}", self.enum_lang_key(settings))
            }
            (_, OptionValue::Float(v)) => {
                let places = self.decimal_places();
                if places < 0 {
                    format!("{prefix}{}%", java_math_round(v * 100.0))
                } else {
                    format!("{prefix}{}", format_fixed_half_up(v, places as usize))
                }
            }
            (_, OptionValue::Int(v)) => format!("{prefix}{v}"),
            (_, OptionValue::Color(color)) => {
                format!("{prefix}{} {} {}", color.r, color.g, color.b)
            }
            (_, OptionValue::String(text)) => format!("{prefix}{text}"),
        }
    }

    fn bool_field_mut(self, settings: &mut VrSettings) -> Option<&mut bool> {
        match self {
            Self::RenderMenuBackground => Some(&mut settings.menu_background),
            Self::HudOcclusion => Some(&mut settings.hud_occlusion),
            Self::MenuAlwaysFollowFace => Some(&mut settings.menu_always_follow_face),
            Self::CrosshairOcclusion => Some(&mut settings.use_crosshair_occlusion),
            Self::CrosshairScalesWithDistance => Some(&mut settings.crosshair_scales_with_distance),
            Self::AutoOpenKeyboard => Some(&mut settings.auto_open_keyboard),
            Self::RadialModeHold => Some(&mut settings.radial_mode_hold),
            Self::PhysicalKeyboard => Some(&mut settings.physical_keyboard),
            Self::GuiAppearOverBlock => Some(&mut settings.gui_appear_over_block),
            Self::Fsaa => Some(&mut settings.use_fsaa),
            Self::MirrorEye => Some(&mut settings.display_mirror_left_eye),
            Self::MixedRealityRenderHands => Some(&mut settings.mixed_reality_render_hands),
            Self::MixedRealityUnityLike => Some(&mut settings.mixed_reality_unity_like),
            Self::MixedRealityUndistorted => Some(&mut settings.mixed_reality_undistorted),
            Self::MixedRealityAlphaMask => Some(&mut settings.mixed_reality_alpha_mask),
            Self::WalkUpBlocks => Some(&mut settings.walk_up_blocks),
            Self::SimulateFalling => Some(&mut settings.simulate_falling),
            Self::AllowCrawling => Some(&mut settings.allow_crawling),
            Self::LimitTeleport => Some(&mut settings.vr_limited_survival_teleport),
            Self::ReverseHands => Some(&mut settings.reverse_hands),
            Self::StencilOn => Some(&mut settings.vr_use_stencil),
            Self::BcbOn => Some(&mut settings.vr_show_blue_circle_buddy),
            Self::TouchHotbar => Some(&mut settings.vr_touch_hotbar),
            Self::PlayModeSeated => Some(&mut settings.seated),
            Self::MixedRealityRenderCameraModel => {
                Some(&mut settings.mixed_reality_render_camera_model)
            }
            Self::RealisticJump => Some(&mut settings.realistic_jump_enabled),
            Self::RealisticSneak => Some(&mut settings.realistic_sneak_enabled),
            Self::PhysicalGui => Some(&mut settings.physical_gui_enabled),
            Self::RealisticClimb => Some(&mut settings.realistic_climb_enabled),
            Self::RealisticSwim => Some(&mut settings.realistic_swim_enabled),
            Self::RealisticRow => Some(&mut settings.realistic_row_enabled),
            Self::VehicleRotation => Some(&mut settings.vehicle_rotation),
            Self::FovReduction => Some(&mut settings.use_fov_reduction),
            Self::SeatedHmd => Some(&mut settings.seated_use_hmd),
            Self::SeatedHudXhair => Some(&mut settings.seated_hud_alt_mode),
            Self::BackpackSwitch => Some(&mut settings.backpack_switching),
            Self::AnalogMovement => Some(&mut settings.analog_movement),
            Self::AutoSprint => Some(&mut settings.auto_sprint),
            Self::AllowStandingOriginOffset => Some(&mut settings.allow_standing_origin_offset),
            Self::SeatedFreeMove => Some(&mut settings.seated_free_move),
            Self::ForceStandingFreeMove => Some(&mut settings.force_standing_free_move),
            Self::AllowAdvancedBindings => Some(&mut settings.allow_advanced_bindings),
            _ => None,
        }
    }

    fn cycle_enum(self, settings: &mut VrSettings) -> bool {
        match self {
            Self::HudLockTo => {
                settings.vr_hud_lock_mode = settings.vr_hud_lock_mode.next();
                true
            }
            Self::RenderCrosshairMode => {
                settings.render_in_game_crosshair_mode =
                    settings.render_in_game_crosshair_mode.next();
                true
            }
            Self::ChatNotifications => {
                settings.chat_notifications = settings.chat_notifications.next();
                true
            }
            Self::RenderBlockOutlineMode => {
                settings.render_block_outline_mode = settings.render_block_outline_mode.next();
                true
            }
            Self::PhysicalKeyboardTheme => {
                settings.physical_keyboard_theme = settings.physical_keyboard_theme.next();
                true
            }
            Self::InertiaFactor => {
                settings.inertia_factor = settings.inertia_factor.next();
                true
            }
            Self::WeaponCollision => {
                settings.weapon_collision = settings.weapon_collision.next();
                true
            }
            Self::FreemoveMode => {
                settings.vr_free_move_mode = settings.vr_free_move_mode.next();
                true
            }
            Self::BowMode => {
                settings.bow_mode = settings.bow_mode.next();
                true
            }
            Self::MenuWorldSelection => {
                settings.menu_world_selection = settings.menu_world_selection.next();
                true
            }
            Self::RightClickDelay => {
                settings.rightclick_delay = settings.rightclick_delay.next();
                true
            }
            _ => false,
        }
    }

    fn enum_lang_key(self, settings: &VrSettings) -> String {
        match self {
            Self::HudLockTo => settings.vr_hud_lock_mode.lang_key(),
            Self::RenderCrosshairMode => settings.render_in_game_crosshair_mode.lang_key(),
            Self::ChatNotifications => settings.chat_notifications.lang_key(),
            Self::RenderBlockOutlineMode => settings.render_block_outline_mode.lang_key(),
            Self::MirrorDisplay => settings.display_mirror_mode.lang_key(),
            Self::PhysicalKeyboardTheme => settings.physical_keyboard_theme.lang_key(),
            Self::InertiaFactor => settings.inertia_factor.lang_key(),
            Self::WeaponCollision => settings.weapon_collision.lang_key(),
            Self::FreemoveMode => settings.vr_free_move_mode.lang_key(),
            Self::BowMode => settings.bow_mode.lang_key(),
            Self::MenuWorldSelection => settings.menu_world_selection.lang_key(),
            Self::RightClickDelay => settings.rightclick_delay.lang_key(),
            _ => self.name().to_owned(),
        }
    }
}

/// A dynamically typed option value, useful for generic option UIs.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
    Color(RgbColor),
    /// Name of an [`crate::enums::ViveEnum`] variant.
    Enum(String),
}

/// Java `Math.round(float)` (`floor(x + 0.5)`, unlike Rust's half-away-from-zero).
fn java_math_round(value: f32) -> i64 {
    (f64::from(value) + 0.5).floor() as i64
}

/// Java `String.format("%.<places>f", (float)value)` half-up rounding on the
/// shortest decimal representation of the promoted double.
fn format_fixed_half_up(value: f32, places: usize) -> String {
    let value = f64::from(value);
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == f64::INFINITY {
        return "Infinity".to_owned();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }
    let negative = value.is_sign_negative();
    let repr = format!("{:?}", value.abs());
    let (mantissa, exponent) = match repr.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().unwrap_or(0)),
        None => (repr.as_str(), 0),
    };
    let mut digits = Vec::new();
    let mut frac_digits = 0i32;
    let mut after_point = false;
    for ch in mantissa.chars() {
        match ch {
            '.' => after_point = true,
            '0'..='9' => {
                digits.push(ch as u8 - b'0');
                if after_point {
                    frac_digits += 1;
                }
            }
            _ => {}
        }
    }
    let shift = exponent - frac_digits + places as i32;
    let mut scaled = 0u128;
    let mut ok = true;
    for digit in &digits {
        match scaled
            .checked_mul(10)
            .and_then(|n| n.checked_add(u128::from(*digit)))
        {
            Some(n) => scaled = n,
            None => {
                ok = false;
                break;
            }
        }
    }
    if ok && shift >= 0 {
        for _ in 0..shift {
            match scaled.checked_mul(10) {
                Some(n) => scaled = n,
                None => {
                    ok = false;
                    break;
                }
            }
        }
    } else if ok {
        let drops = (-shift) as u32;
        if drops > 38 {
            scaled = 0;
        } else {
            let divisor = 10u128.pow(drops);
            let quotient = scaled / divisor;
            let remainder = scaled % divisor;
            scaled = if remainder * 2 >= divisor {
                quotient + 1
            } else {
                quotient
            };
        }
    }
    let scale = if ok {
        10u128.checked_pow(places as u32)
    } else {
        None
    };
    let Some(scale) = scale else {
        return format!("{value:.places$}");
    };
    let integer = scaled / scale;
    let fraction = scaled % scale;
    let sign = if negative { "-" } else { "" };
    if places == 0 {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction:0width$}", width = places)
    }
}

/// Preset colors cycled by `MIXED_REALITY_KEY_COLOR`.
pub const KEY_COLOR_PRESETS: [(RgbColor, &str); 7] = [
    (RgbColor::new(0, 0, 0), "vivecraft.options.color.black"),
    (RgbColor::new(255, 0, 0), "vivecraft.options.color.red"),
    (RgbColor::new(255, 255, 0), "vivecraft.options.color.yellow"),
    (RgbColor::new(0, 255, 0), "vivecraft.options.color.green"),
    (RgbColor::new(0, 255, 255), "vivecraft.options.color.cyan"),
    (RgbColor::new(0, 0, 255), "vivecraft.options.color.blue"),
    (
        RgbColor::new(255, 0, 255),
        "vivecraft.options.color.magenta",
    ),
];

/// Next key color when cycling `MIXED_REALITY_KEY_COLOR`: presets in order,
/// wrapping from magenta (or an unknown color) back to black.
pub fn next_key_color(color: RgbColor) -> RgbColor {
    match KEY_COLOR_PRESETS
        .iter()
        .position(|(preset, _)| *preset == color)
    {
        Some(index) if index + 1 < KEY_COLOR_PRESETS.len() => KEY_COLOR_PRESETS[index + 1].0,
        _ => KEY_COLOR_PRESETS[0].0,
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn option_count_and_ordinals_match_java_enum() {
        assert_eq!(VrOption::ALL.len(), 86);
        assert_eq!(VrOption::Dummy.ordinal(), 0);
        assert_eq!(VrOption::RightClickDelay.ordinal(), 85);
        assert_eq!(VrOption::WorldScale.ordinal(), 42);
        assert_eq!(VrOption::WorldRotation.ordinal(), 43);
        assert_eq!(VrOption::WorldRotationIncrement.ordinal(), 44);
    }

    #[test]
    fn option_names_roundtrip() {
        for &option in VrOption::ALL {
            assert_eq!(VrOption::from_name(option.name()), Some(option));
            assert_eq!(
                option.label_lang_key(),
                format!("vivecraft.options.{}", option.name())
            );
        }
        assert_eq!(VrOption::from_name("NOT_AN_OPTION"), None);
    }

    #[test]
    fn actions_and_vanilla_forwarding_options() {
        assert!(VrOption::ResetOrigin.is_action());
        assert!(VrOption::ReloadExternalCamera.is_action());
        assert!(VrOption::Dummy.is_action());
        assert_eq!(VrOption::ResetOrigin.field_key(), None);
        assert_eq!(VrOption::HudHide.field_key(), Some("hideGUI"));
        assert!(VrOption::HudHide.forwards_to_vanilla_hide_gui());
        assert!(VrOption::MonoFov.forwards_to_vanilla_fov());
        assert_eq!(VrOption::HudScale.field_key(), Some("headHudScale"));
        assert_eq!(
            VrOption::WeaponCollision.field_key(),
            Some("weaponCollisionNew")
        );
        assert_eq!(
            VrOption::FovReductionOffset.field_key(),
            Some("fovRedutioncOffset")
        );
    }

    #[test]
    fn float_and_toggle_flags_match_constructor_arguments() {
        let floats: Vec<_> = VrOption::ALL
            .iter()
            .copied()
            .filter(|option| option.is_float())
            .collect();
        assert_eq!(floats.len(), 25);
        assert!(VrOption::HudScale.is_float());
        assert!(!VrOption::HudScale.enum_boolean());
        assert!(!VrOption::RightClickDelay.is_float());
        assert!(!VrOption::RightClickDelay.enum_boolean());
        assert!(!VrOption::MixedRealityKeyColor.enum_boolean());
        assert!(VrOption::BcbOn.enum_boolean());
        assert!(VrOption::MirrorDisplay.enum_boolean());
    }

    #[test]
    fn boolean_language_keys_match_custom_constructors() {
        assert_eq!(
            VrOption::PlayModeSeated.boolean_lang_keys(),
            ("vivecraft.options.seated", "vivecraft.options.standing")
        );
        assert_eq!(
            VrOption::ForceStandingFreeMove.boolean_lang_keys(),
            ("vivecraft.options.yes", "vivecraft.options.no")
        );
        assert_eq!(
            VrOption::WalkUpBlocks.boolean_lang_keys(),
            ("options.on", "options.off")
        );
    }

    #[test]
    fn world_scale_table_matches_vivecraft() {
        let expected = [
            (0.0, 0.1),
            (1.0, 0.25),
            (2.0, 0.5),
            (3.0, 0.6),
            (7.0, 1.0),
            (17.0, 2.0),
            (18.0, 3.0),
            (19.0, 4.0),
            (20.0, 6.0),
            (21.0, 8.0),
            (22.0, 10.0),
            (23.0, 12.0),
            (24.0, 16.0),
            (25.0, 20.0),
            (26.0, 30.0),
            (27.0, 50.0),
            (28.0, 75.0),
            (29.0, 100.0),
        ];
        for (slider, value) in expected {
            let applied = VrOption::WorldScale.apply_special_float(slider);
            assert!((applied - value).abs() < 1e-5, "{slider} -> {applied}");
            let back = VrOption::WorldScale.special_value_to_float(value);
            assert!((back - slider).abs() < 1e-3, "{value} -> {back}");
        }
        assert_eq!(VrOption::WorldScale.apply_special_float(99.0), 1.0);
        assert_eq!(VrOption::WorldScale.special_value_to_float(5.0), 7.0);
        assert_eq!(VrOption::WorldScale.special_value_to_float(0.3), 7.0);
    }

    #[test]
    fn rotation_increment_table_matches_vivecraft() {
        let pairs = [
            (-1.0, 0.0),
            (0.0, 10.0),
            (1.0, 36.0),
            (2.0, 45.0),
            (3.0, 90.0),
            (4.0, 180.0),
        ];
        for (slider, value) in pairs {
            assert_eq!(
                VrOption::WorldRotationIncrement.apply_special_float(slider),
                value
            );
            assert_eq!(
                VrOption::WorldRotationIncrement.special_value_to_float(value),
                slider
            );
        }
        assert_eq!(
            VrOption::WorldRotationIncrement.apply_special_float(17.0),
            45.0
        );
        assert_eq!(
            VrOption::WorldRotationIncrement.special_value_to_float(77.0),
            2.0
        );
    }

    #[test]
    fn slider_normalization_snaps_to_step() {
        let option = VrOption::HudScale;
        assert_eq!(option.denormalize_value(0.0), 0.35);
        assert_eq!(option.denormalize_value(1.0), 2.5);
        let value = option.denormalize_value(0.5);
        assert!((value - 1.425).abs() < 0.011);
        assert!((option.normalize_value(1.0) - 0.302_325_6).abs() < 1e-5);
        assert_eq!(option.normalize_value(100.0), 1.0);
        assert_eq!(option.normalize_value(-100.0), 0.0);
    }

    #[test]
    fn key_color_cycle_matches_java() {
        let mut color = RgbColor::BLACK;
        let mut seen = Vec::new();
        for _ in 0..7 {
            seen.push(color);
            color = next_key_color(color);
        }
        assert_eq!(
            seen,
            KEY_COLOR_PRESETS
                .iter()
                .map(|(c, _)| *c)
                .collect::<Vec<_>>()
        );
        assert_eq!(color, RgbColor::BLACK);
        assert_eq!(next_key_color(RgbColor::new(1, 2, 3)), RgbColor::BLACK);
    }

    #[test]
    fn value_in_reads_settings() {
        let settings = VrSettings::default();
        assert_eq!(
            VrOption::WorldScale.value_in(&settings),
            Some(OptionValue::Float(1.0))
        );
        assert_eq!(
            VrOption::HudLockTo.value_in(&settings),
            Some(OptionValue::Enum("WRIST".to_owned()))
        );
        assert_eq!(
            VrOption::HudHide.value_in(&settings),
            Some(OptionValue::Bool(false))
        );
        assert_eq!(VrOption::ResetOrigin.value_in(&settings), None);
    }

    #[test]
    fn set_option_value_toggles_cycles_and_applies_hooks() {
        let mut settings = VrSettings::default();
        assert!(VrOption::BcbOn.set_option_value(&mut settings));
        assert!(!settings.vr_show_blue_circle_buddy);

        assert!(VrOption::HudLockTo.set_option_value(&mut settings));
        assert_eq!(settings.vr_hud_lock_mode, crate::enums::HudLock::Hand);

        assert!(VrOption::MirrorDisplay.set_option_value(&mut settings));
        assert_eq!(
            settings.display_mirror_mode,
            crate::enums::MirrorMode::Single
        );
        settings.display_mirror_mode = crate::enums::MirrorMode::ThirdPerson;
        assert!(VrOption::MirrorDisplay.set_option_value(&mut settings));
        assert_eq!(settings.display_mirror_mode, crate::enums::MirrorMode::Off);

        assert!(VrOption::MixedRealityKeyColor.set_option_value(&mut settings));
        assert_eq!(
            settings.mixed_reality_key_color,
            crate::math::RgbColor::new(255, 0, 0)
        );

        assert!(VrOption::HudHide.set_option_value(&mut settings));
        assert!(settings.hide_gui);
        assert!(!VrOption::Dummy.set_option_value(&mut settings));
        assert!(!VrOption::HrtfSelection.set_option_value(&mut settings));
    }

    #[test]
    fn set_option_float_value_applies_transforms_and_hooks() {
        let mut settings = VrSettings::default();
        settings.world_rotation = 90.0;
        assert!(VrOption::WorldRotationIncrement.set_option_float_value(&mut settings, 3.0));
        assert_eq!(settings.world_rotation_increment, 90.0);
        assert_eq!(settings.world_rotation, 0.0);

        assert!(VrOption::WorldScale.set_option_float_value(&mut settings, 18.0));
        assert_eq!(settings.world_scale, 3.0);

        assert!(VrOption::TeleportUpLimit.set_option_float_value(&mut settings, 3.9));
        assert_eq!(settings.vr_teleport_up_limit, 3);

        assert!(VrOption::MonoFov.set_option_float_value(&mut settings, 100.0));
        assert_eq!(settings.mono_fov, 100.0);
        assert!(!VrOption::BcbOn.set_option_float_value(&mut settings, 1.0));
    }

    #[test]
    fn display_string_formats_java_values() {
        let mut settings = VrSettings::default();
        assert_eq!(
            VrOption::WorldRotationIncrement.display_string(&settings, "Rot: "),
            "Rot: 45°"
        );
        settings.world_rotation_increment = 0.0;
        assert_eq!(
            VrOption::WorldRotationIncrement.display_string(&settings, "Rot: "),
            "Rot: vivecraft.options.smooth"
        );
        assert_eq!(
            VrOption::HudOpacity.display_string(&settings, "HUD: "),
            "HUD: vivecraft.options.opaque"
        );
        settings.hud_opacity = 0.5;
        assert_eq!(
            VrOption::HudOpacity.display_string(&settings, "HUD: "),
            "HUD: 50%"
        );
        assert_eq!(
            VrOption::HudDistance.display_string(&settings, "Dist: "),
            "Dist: 1.25m"
        );
        assert_eq!(
            VrOption::WorldScale.display_string(&settings, "Scale: "),
            "Scale: 1.00x"
        );
        assert_eq!(
            VrOption::MixedRealityKeyColor.display_string(&settings, "Key: "),
            "Key: vivecraft.options.color.black"
        );
        assert_eq!(
            VrOption::HudHide.display_string(&settings, "HUD Hide: "),
            "HUD Hide: vivecraft.options.no"
        );
        assert_eq!(
            VrOption::TeleportUpLimit.display_string(&settings, "Up: "),
            "Up: vivecraft.options.teleportlimit: 1 Blocks"
        );
        settings.vr_teleport_up_limit = 0;
        assert_eq!(
            VrOption::TeleportUpLimit.display_string(&settings, "Up: "),
            "Up: options.off"
        );
        assert_eq!(
            VrOption::ReloadExternalCamera.display_string(&settings, ""),
            "vivecraft.options.RELOAD_EXTERNAL_CAMERA"
        );
    }

    #[test]
    fn display_string_handles_special_cases_and_half_up_rounding() {
        let mut settings = VrSettings::default();

        settings.world_rotation = 22.5;
        assert_eq!(
            VrOption::WorldRotation.display_string(&settings, "Rot: "),
            "Rot: 23°"
        );
        settings.world_rotation = -22.5;
        assert_eq!(
            VrOption::WorldRotation.display_string(&settings, "Rot: "),
            "Rot: -23°"
        );

        settings.hud_distance = 1.005;
        assert_eq!(
            VrOption::HudDistance.display_string(&settings, "Dist: "),
            "Dist: 1.00m"
        );
        settings.hud_distance = 2.675;
        assert_eq!(
            VrOption::HudDistance.display_string(&settings, "Dist: "),
            "Dist: 2.67m"
        );
        settings.movement_speed_multiplier = 1.005;
        assert_eq!(
            VrOption::MovementMultiplier.display_string(&settings, "Move: "),
            "Move: 1.00"
        );
        settings.movement_speed_multiplier = 1.25;
        assert_eq!(
            VrOption::MovementMultiplier.display_string(&settings, "Move: "),
            "Move: 1.25"
        );
        settings.hud_scale = 0.505;
        assert_eq!(
            VrOption::HudScale.display_string(&settings, "HUD: "),
            "HUD: 51%"
        );

        assert_eq!(
            VrOption::RenderScalefactor.display_string(&settings, "Res: "),
            "Res: 100% (1920x1080)"
        );
        settings.render_scale_factor = 2.25;
        assert_eq!(
            VrOption::RenderScalefactor.display_string(&settings, "Res: "),
            "Res: 225% (2880x1620)"
        );
        settings.render_scale_factor = 1.005;
        assert!(
            VrOption::RenderScalefactor
                .display_string(&settings, "Res: ")
                .starts_with("Res: 101% (")
        );
        assert_eq!(
            VrOption::HandheldCameraRenderScale.display_string(&settings, "Cam: "),
            "Cam: 1920x1080"
        );

        settings.hrtf_selection = 1;
        assert_eq!(
            VrOption::HrtfSelection.display_string(&settings, "HRTF: "),
            "HRTF: HRTF 1"
        );
        settings.hrtf_selection = -1;
        assert_eq!(
            VrOption::HrtfSelection.display_string(&settings, "HRTF: "),
            "HRTF: options.off"
        );
        settings.hrtf_selection = 0;
        assert_eq!(
            VrOption::HrtfSelection.display_string(&settings, "HRTF: "),
            "HRTF: vivecraft.options.default"
        );
    }

    #[test]
    fn all_options_cover_mutation_and_display_paths() {
        for &option in VrOption::ALL {
            let mut settings = VrSettings::default();
            let before = option.value_in(&settings);
            let text = option.display_string(&settings, "P: ");
            assert!(!text.is_empty(), "{option:?} display empty");
            if before.is_some() {
                assert!(
                    text.starts_with("P: "),
                    "{option:?} display missing prefix: {text}"
                );
            }
            match before {
                None => {
                    assert!(!option.set_option_value(&mut settings), "{option:?}");
                    assert!(
                        !option.set_option_float_value(&mut settings, 3.0),
                        "{option:?}"
                    );
                }
                Some(OptionValue::Bool(_)) => {
                    assert!(
                        option.set_option_value(&mut settings),
                        "{option:?} bool toggle failed"
                    );
                    assert_ne!(
                        option.value_in(&settings),
                        before,
                        "{option:?} did not change"
                    );
                    assert!(
                        !option.set_option_float_value(&mut settings, 3.0),
                        "{option:?}"
                    );
                }
                Some(OptionValue::Enum(_)) => {
                    assert!(
                        option.set_option_value(&mut settings),
                        "{option:?} enum cycle failed"
                    );
                    assert_ne!(
                        option.value_in(&settings),
                        before,
                        "{option:?} did not change"
                    );
                    assert!(
                        !option.set_option_float_value(&mut settings, 3.0),
                        "{option:?}"
                    );
                }
                Some(OptionValue::Float(_)) => {
                    assert!(
                        !option.set_option_value(&mut settings),
                        "{option:?} float toggled"
                    );
                    assert!(
                        option.set_option_float_value(&mut settings, 3.0),
                        "{option:?} float set failed"
                    );
                    assert_ne!(
                        option.value_in(&settings),
                        before,
                        "{option:?} did not change"
                    );
                }
                Some(OptionValue::Int(_)) if option.is_float() => {
                    assert!(!option.set_option_value(&mut settings), "{option:?}");
                    assert!(
                        option.set_option_float_value(&mut settings, 3.0),
                        "{option:?} int-backed float set failed"
                    );
                    assert_ne!(
                        option.value_in(&settings),
                        before,
                        "{option:?} did not change"
                    );
                }
                Some(OptionValue::Int(_)) => {
                    assert_eq!(option, VrOption::HrtfSelection);
                    assert!(!option.set_option_value(&mut settings));
                    assert!(!option.set_option_float_value(&mut settings, 3.0));
                }
                Some(OptionValue::String(_)) => {
                    assert_eq!(option, VrOption::ChatNotificationSound);
                    assert!(!option.set_option_value(&mut settings));
                    assert!(!option.set_option_float_value(&mut settings, 3.0));
                }
                Some(OptionValue::Color(_)) => {
                    assert_eq!(option, VrOption::MixedRealityKeyColor);
                    assert!(option.set_option_value(&mut settings));
                    assert_ne!(option.value_in(&settings), before);
                    assert!(!option.set_option_float_value(&mut settings, 3.0));
                }
            }
        }
    }
}
