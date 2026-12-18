// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's option enums. Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! Enumerated VR option values, their config names, language keys and legacy
//! numeric conversions.

use serde::{Deserialize, Serialize};

/// Common behaviour shared by Vivecraft `OptionEnum` implementations.
pub trait ViveEnum: Sized + Copy + Eq + 'static {
    /// Every variant in Java ordinal order.
    const ALL: &'static [Self];
    /// Java enum class simple name, lower-cased (used in language keys).
    const LANG_PREFIX: &'static str;

    /// The config/serde name, matching the Java enum constant (`SCREAMING_CASE`).
    fn name(self) -> &'static str;

    /// Parse an exact Java enum constant name.
    fn from_name(name: &str) -> Option<Self>;

    /// Index in Java ordinal order.
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|variant| *variant == self)
            .unwrap_or(0)
    }

    /// `OptionEnum.getNext()`, wrapping from the last variant to the first.
    fn next(self) -> Self {
        let next = (self.index() + 1) % Self::ALL.len();
        Self::ALL[next]
    }

    /// `OptionEnum.getPrevious()`, wrapping from the first variant to the last.
    fn previous(self) -> Self {
        let len = Self::ALL.len();
        Self::ALL[(self.index() + len - 1) % len]
    }

    /// Language key produced by `OptionEnum.getLangKey()`.
    ///
    /// `yes`/`no`/`on`/`off` map to the shared Vivecraft/vanilla keys; every
    /// other name maps to `vivecraft.options.<enum>.<name>` with underscores
    /// removed, matching the Java implementation.
    fn lang_key(self) -> String {
        option_lang_key(Self::LANG_PREFIX, self.name())
    }
}

fn option_lang_key(prefix: &str, variant: &str) -> String {
    let lower = variant.to_ascii_lowercase();
    match lower.as_str() {
        "yes" => "vivecraft.options.yes".to_owned(),
        "no" => "vivecraft.options.no".to_owned(),
        "on" => "options.on".to_owned(),
        "off" => "options.off".to_owned(),
        other => format!("vivecraft.options.{prefix}.{}", other.replace('_', "")),
    }
}

macro_rules! vive_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident, prefix = $prefix:literal {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[serde(rename = $label)]
                $variant,
            )+
        }

        impl ViveEnum for $name {
            const ALL: &'static [Self] = &[$(Self::$variant),+];
            const LANG_PREFIX: &'static str = $prefix;

            fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $label),+
                }
            }

            fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($label => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

/// Macro for enums whose legacy representation is the Java ordinal, with an
/// explicit default variant.
macro_rules! vive_enums_legacy_ordinal {
    (
        $name:ident, prefix = $prefix:literal, default = $default:ident {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        vive_enum! {
            pub enum $name, prefix = $prefix {
                $($variant => $label),+
            }
        }

        impl $name {
            pub fn from_legacy_code(code: i32) -> Option<Self> {
                usize::try_from(code)
                    .ok()
                    .and_then(|index| <Self as ViveEnum>::ALL.get(index).copied())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
}

vive_enum! {
    /// Movement inertia factor (`VRSettings.InertiaFactor`).
    pub enum InertiaFactor, prefix = "inertiafactor" {
        None => "NONE",
        Normal => "NORMAL",
        Large => "LARGE",
        Massive => "MASSIVE",
    }
}

impl InertiaFactor {
    /// Movement damping factor used by `LocalPlayer.moveRelative`.
    pub const fn factor(self) -> f32 {
        match self {
            Self::None => 100.0,
            Self::Normal => 1.0,
            Self::Large => 0.25,
            Self::Massive => 0.0625,
        }
    }

    pub fn from_legacy_code(code: i32) -> Option<Self> {
        usize::try_from(code)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }
}

#[allow(clippy::derivable_impls)]
impl Default for InertiaFactor {
    fn default() -> Self {
        Self::Normal
    }
}

vive_enum! {
    /// Roomscale bow firing mode.
    pub enum BowMode, prefix = "bowmode" {
        Off => "OFF",
        Vanilla => "VANILLA",
        On => "ON",
    }
}

impl BowMode {
    pub fn from_legacy_code(code: i32) -> Option<Self> {
        usize::try_from(code)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }
}

#[allow(clippy::derivable_impls)]
impl Default for BowMode {
    fn default() -> Self {
        Self::On
    }
}

vive_enums_legacy_ordinal! {
    RenderPointerElement, prefix = "renderpointerelement", default = Always {
        Always => "ALWAYS",
        WithHud => "WITH_HUD",
        Never => "NEVER",
    }
}

vive_enums_legacy_ordinal! {
    ChatNotifications, prefix = "chatnotifications", default = None {
        None => "NONE",
        Haptic => "HAPTIC",
        Sound => "SOUND",
        Both => "BOTH",
    }
}

vive_enum! {
    /// HUD orientation lock target.
    pub enum HudLock, prefix = "hudlock" {
        Wrist => "WRIST",
        Hand => "HAND",
        Head => "HEAD",
    }
}

#[allow(clippy::derivable_impls)]
impl Default for HudLock {
    fn default() -> Self {
        Self::Wrist
    }
}

vive_enums_legacy_ordinal! {
    MenuWorld, prefix = "menuworld", default = Both {
        Both => "BOTH",
        Custom => "CUSTOM",
        Official => "OFFICIAL",
        None => "NONE",
    }
}

vive_enums_legacy_ordinal! {
    WeaponCollision, prefix = "weaponcollision", default = Auto {
        Off => "OFF",
        On => "ON",
        Auto => "AUTO",
    }
}

vive_enum! {
    /// Seated-mode right click repeat delay.
    pub enum RightClickDelay, prefix = "rightclickdelay" {
        Vanilla => "VANILLA",
        Slow => "SLOW",
        Slower => "SLOWER",
        Slowest => "SLOWEST",
    }
}

#[allow(clippy::derivable_impls)]
impl Default for RightClickDelay {
    fn default() -> Self {
        Self::Vanilla
    }
}

vive_enum! {
    /// Physical keyboard color theme.
    pub enum KeyboardTheme, prefix = "keyboardtheme" {
        Default => "DEFAULT",
        Red => "RED",
        Green => "GREEN",
        Blue => "BLUE",
        Black => "BLACK",
        Grass => "GRASS",
        Bees => "BEES",
        Aesthetic => "AESTHETIC",
        Dose => "DOSE",
        Custom => "CUSTOM",
    }
}

#[allow(clippy::derivable_impls)]
impl Default for KeyboardTheme {
    fn default() -> Self {
        Self::Default
    }
}

vive_enum! {
    /// Desktop mirror mode.
    pub enum MirrorMode, prefix = "mirrormode" {
        Off => "OFF",
        Cropped => "CROPPED",
        Single => "SINGLE",
        Dual => "DUAL",
        FirstPerson => "FIRST_PERSON",
        ThirdPerson => "THIRD_PERSON",
        MixedReality => "MIXED_REALITY",
    }
}

impl MirrorMode {
    /// Legacy `MIRROR_DISPLAY` numeric conversion.
    ///
    /// 10 -> OFF, 11 -> DUAL, 12 -> SINGLE, 16 -> CROPPED and otherwise the
    /// ordinal offset by 9 (`values()[ord - 9]`) for ordinals 9..=15.
    pub fn from_legacy_code(code: i32) -> Option<Self> {
        match code {
            10 => Some(Self::Off),
            11 => Some(Self::Dual),
            12 => Some(Self::Single),
            16 => Some(Self::Cropped),
            9..=15 => usize::try_from(code - 9)
                .ok()
                .and_then(|index| Self::ALL.get(index).copied()),
            _ => None,
        }
    }

    /// Cycling behaviour of the `MIRROR_DISPLAY` button: skips
    /// [`MirrorMode::MixedReality`] (the Java setter does the same).
    pub fn next_button_value(self) -> Self {
        let next = self.next();
        if next == Self::MixedReality {
            next.next()
        } else {
            next
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for MirrorMode {
    fn default() -> Self {
        Self::Cropped
    }
}

vive_enum! {
    /// Standing-mode free-move direction source.
    pub enum FreeMove, prefix = "freemove" {
        Controller => "CONTROLLER",
        Hmd => "HMD",
        RunInPlace => "RUN_IN_PLACE",
        Room => "ROOM",
    }
}

impl FreeMove {
    /// Legacy `FREEMOVE_MODE` numeric conversion.
    ///
    /// 4 -> CONTROLLER, 5 -> ROOM and otherwise `values()[ord - 1]` for
    /// ordinals 1..=4.
    pub fn from_legacy_code(code: i32) -> Option<Self> {
        match code {
            4 => Some(Self::Controller),
            5 => Some(Self::Room),
            1..=4 => usize::try_from(code - 1)
                .ok()
                .and_then(|index| Self::ALL.get(index).copied()),
            _ => None,
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for FreeMove {
    fn default() -> Self {
        Self::Controller
    }
}

vive_enum! {
    /// Euler angle application order (`Angle.Order`).
    pub enum AngleOrder, prefix = "angleorder" {
        Xyz => "XYZ",
        Zyx => "ZYX",
        Yxz => "YXZ",
        Zxy => "ZXY",
        Yzx => "YZX",
        Xzy => "XZY",
    }
}

#[allow(clippy::derivable_impls)]
impl Default for AngleOrder {
    /// Matches the default of `VRSettings.externalCameraAngleOrder` (`XZY`).
    fn default() -> Self {
        Self::Xzy
    }
}

/// `HUD_LOCK_TO` legacy conversion.
///
/// Java performs `HUDLock.values()[3 - ord]`; ordinals 1..=3 map to HEAD (2),
/// HAND (1), WRIST (0). Ordinal 0 and values outside 1..=3 throw in Java and
/// are rejected here as `None`.
pub fn hud_lock_from_legacy_code(code: i32) -> Option<HudLock> {
    match code {
        1..=3 => usize::try_from(3 - code)
            .ok()
            .and_then(|index| <HudLock as ViveEnum>::ALL.get(index).copied()),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn enum_names_match_vivecraft_constants() {
        assert_eq!(InertiaFactor::Large.name(), "LARGE");
        assert_eq!(RenderPointerElement::WithHud.name(), "WITH_HUD");
        assert_eq!(MirrorMode::MixedReality.name(), "MIXED_REALITY");
        assert_eq!(FreeMove::RunInPlace.name(), "RUN_IN_PLACE");
        assert_eq!(KeyboardTheme::Aesthetic.name(), "AESTHETIC");
        assert_eq!(AngleOrder::Xzy.name(), "XZY");
    }

    #[test]
    fn next_and_previous_wrap_around() {
        assert_eq!(InertiaFactor::Massive.next(), InertiaFactor::None);
        assert_eq!(InertiaFactor::None.previous(), InertiaFactor::Massive);
        assert_eq!(KeyboardTheme::Default.previous(), KeyboardTheme::Custom);
        assert_eq!(BowMode::On.next(), BowMode::Off);
    }

    #[test]
    fn mirror_button_skips_mixed_reality() {
        assert_eq!(MirrorMode::ThirdPerson.next_button_value(), MirrorMode::Off);
        assert_eq!(
            MirrorMode::Dual.next_button_value(),
            MirrorMode::FirstPerson
        );
    }

    #[test]
    fn lang_keys_follow_option_enum_rules() {
        assert_eq!(BowMode::On.lang_key(), "options.on");
        assert_eq!(WeaponCollision::Off.lang_key(), "options.off");
        assert_eq!(
            InertiaFactor::Massive.lang_key(),
            "vivecraft.options.inertiafactor.massive"
        );
        assert_eq!(
            RenderPointerElement::WithHud.lang_key(),
            "vivecraft.options.renderpointerelement.withhud"
        );
        assert_eq!(
            ChatNotifications::Both.lang_key(),
            "vivecraft.options.chatnotifications.both"
        );
        assert_eq!(
            FreeMove::RunInPlace.lang_key(),
            "vivecraft.options.freemove.runinplace"
        );
        assert_eq!(
            KeyboardTheme::Custom.lang_key(),
            "vivecraft.options.keyboardtheme.custom"
        );
        assert_eq!(HudLock::Wrist.lang_key(), "vivecraft.options.hudlock.wrist");
        assert_eq!(
            MirrorMode::MixedReality.lang_key(),
            "vivecraft.options.mirrormode.mixedreality"
        );
    }

    #[test]
    fn inertia_factor_matches_java_constants() {
        assert_eq!(InertiaFactor::None.factor(), 100.0);
        assert_eq!(InertiaFactor::Normal.factor(), 1.0);
        assert_eq!(InertiaFactor::Large.factor(), 0.25);
        assert_eq!(InertiaFactor::Massive.factor(), 0.0625);
    }

    #[test]
    fn legacy_mirror_codes_match_java_switch() {
        assert_eq!(MirrorMode::from_legacy_code(9), Some(MirrorMode::Off));
        assert_eq!(MirrorMode::from_legacy_code(10), Some(MirrorMode::Off));
        assert_eq!(MirrorMode::from_legacy_code(11), Some(MirrorMode::Dual));
        assert_eq!(MirrorMode::from_legacy_code(12), Some(MirrorMode::Single));
        assert_eq!(
            MirrorMode::from_legacy_code(13),
            Some(MirrorMode::FirstPerson)
        );
        assert_eq!(
            MirrorMode::from_legacy_code(14),
            Some(MirrorMode::ThirdPerson)
        );
        assert_eq!(
            MirrorMode::from_legacy_code(15),
            Some(MirrorMode::MixedReality)
        );
        assert_eq!(MirrorMode::from_legacy_code(16), Some(MirrorMode::Cropped));
        assert_eq!(MirrorMode::from_legacy_code(8), None);
        assert_eq!(MirrorMode::from_legacy_code(17), None);
    }

    #[test]
    fn legacy_free_move_codes_match_java_switch() {
        assert_eq!(FreeMove::from_legacy_code(1), Some(FreeMove::Controller));
        assert_eq!(FreeMove::from_legacy_code(2), Some(FreeMove::Hmd));
        assert_eq!(FreeMove::from_legacy_code(3), Some(FreeMove::RunInPlace));
        assert_eq!(FreeMove::from_legacy_code(4), Some(FreeMove::Controller));
        assert_eq!(FreeMove::from_legacy_code(5), Some(FreeMove::Room));
        assert_eq!(FreeMove::from_legacy_code(0), None);
        assert_eq!(FreeMove::from_legacy_code(6), None);
    }

    #[test]
    fn legacy_hud_lock_codes_match_java_array_index() {
        assert_eq!(hud_lock_from_legacy_code(1), Some(HudLock::Head));
        assert_eq!(hud_lock_from_legacy_code(2), Some(HudLock::Hand));
        assert_eq!(hud_lock_from_legacy_code(3), Some(HudLock::Wrist));
        assert_eq!(hud_lock_from_legacy_code(0), None);
        assert_eq!(hud_lock_from_legacy_code(4), None);
    }

    #[test]
    fn serde_uses_java_names() {
        let json = serde_json::to_string(&FreeMove::RunInPlace).unwrap();
        assert_eq!(json, "\"RUN_IN_PLACE\"");
        let parsed: FreeMove = serde_json::from_str("\"HMD\"").unwrap();
        assert_eq!(parsed, FreeMove::Hmd);
    }
}
