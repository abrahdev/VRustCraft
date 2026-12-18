// SPDX-License-Identifier: LGPL-3.0-only
//
// Clean-room Rust reimplementation of Vivecraft's VR configuration schema.
// No Java source code is copied; configuration keys, defaults, ranges and
// conversions are re-expressed in Rust from the behaviour and schema of
// Vivecraft 1.17 (`src/VR/org/vivecraft/settings/VRSettings.java`,
// `VRPlayer.java`, `profile/ProfileManager.java`, `VRHotkeys.java`,
// `gameplay/VRMovementStyle.java` and `gui/PhysicalKeyboard.java`).
//
// Vivecraft is Copyright 2013 Mark Browning, StellaArtois and contributors,
// licensed under the GNU Lesser General Public License v3.0.
// Reference source: https://github.com/jrbudda/Vivecraft_117 (commit b562f40)

//! Pure-Rust model of Vivecraft's VR settings.
//!
//! This crate has no Minecraft, game-engine or VR-runtime dependencies. It
//! reproduces the persisted `VRSettings` schema, its option metadata and
//! ranges, the `optionsviveprofiles.txt` profile store, the server override
//! protocol, `ExternalCamera.cfg`, teleport movement style presets and the
//! physical keyboard themes.
//!
//! The entry points are:
//!
//! * [`VrSettings`] — all persisted fields with Vivecraft's defaults.
//! * [`VrOption`] — the `VrOptions` enum with slider ranges, labels and
//!   legacy value conversions.
//! * [`codec`] — the `key:value` map format and legacy enum conversions.
//! * [`profile`] — the JSON profile store (`optionsviveprofiles.txt`).
//! * [`validation`] — validation and sanitization of loaded settings.
//! * [`server`] — `SETTING_OVERRIDE` server entries and effective values.
//! * [`external_camera`] — `ExternalCamera.cfg` parsing and application.
//! * [`movement_style`] — teleport style presets.
//!
//! Non-persisted runtime caches from `VRSettings` (`storeDebugAim`,
//! `reverseShootingEye`, `worldRotationCached`, `shouldRenderSelf`,
//! `tmpRenderSelf`, `mixedRealityAspectRatio` and `floatInventory`) are not
//! part of the persisted schema and are intentionally not modelled.

pub mod codec;
pub mod enums;
pub mod external_camera;
pub mod math;
pub mod movement_style;
pub mod options;
pub mod profile;
pub mod server;
pub mod settings;
pub mod validation;

pub use codec::{
    ConfigParseError, LoadReport, decode_config_lines, encode_config_lines, option_for_config_key,
    split_key_value,
};
pub use enums::{
    AngleOrder, BowMode, ChatNotifications, FreeMove, HudLock, InertiaFactor, KeyboardTheme,
    MenuWorld, MirrorMode, RenderPointerElement, RightClickDelay, ViveEnum, WeaponCollision,
    hud_lock_from_legacy_code,
};
pub use external_camera::{ExternalCameraConfig, ExternalCameraError};
pub use math::{DEFAULT_PLAYER_HEIGHT, Quaternion, RgbColor, Vec3, format_double, format_float};
pub use movement_style::{MovementStyle, MovementStylePreset};
pub use options::{KEY_COLOR_PRESETS, OptionSlider, OptionValue, VrOption, next_key_color};
pub use profile::{
    DEFAULT_BINDINGS, DEFAULT_PROFILE, PROFILE_SET_CONTROLLER, PROFILE_SET_MC, PROFILE_SET_OF,
    PROFILE_SET_VR, ProfileData, ProfileError, ProfileStore, parse_legacy_settings,
};
pub use server::{ServerOverrideError, ServerOverrides};
pub use settings::{
    DEFAULT_KEYBOARD_KEYS, DEFAULT_KEYBOARD_KEYS_SHIFT, QUICK_COMMANDS_LEN, RADIAL_ITEMS_LEN,
    UNKNOWN_VERSION, VR_SETTINGS_VERSION, VrSettings, default_quick_commands, default_radial_items,
    default_radial_items_alt,
};
pub use validation::SanitizeChange;
