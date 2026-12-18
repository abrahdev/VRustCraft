// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's teleport `VRMovementStyle`
// presets. Reference: https://github.com/jrbudda/Vivecraft_117 (commit
// b562f40), LGPL-3.0-or-later.

//! Teleport movement style presets (`org.vivecraft.gameplay.VRMovementStyle`).

use serde::{Deserialize, Serialize};

const BEAM_TEXTURE: &str = "textures/entity/endercrystal/endercrystal_beam.png";

/// The five teleport styles selectable in Vivecraft (`setStyle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MovementStylePreset {
    #[serde(rename = "Minimal")]
    Minimal,
    #[serde(rename = "Beam")]
    Beam,
    #[serde(rename = "Tunnel")]
    Tunnel,
    #[serde(rename = "Grapple")]
    Grapple,
    #[serde(rename = "Arc")]
    Arc,
}

impl MovementStylePreset {
    pub const ALL: [Self; 5] = [
        Self::Arc,
        Self::Minimal,
        Self::Beam,
        Self::Tunnel,
        Self::Grapple,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Minimal => "Minimal",
            Self::Beam => "Beam",
            Self::Tunnel => "Tunnel",
            Self::Grapple => "Grapple",
            Self::Arc => "Arc",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.name() == name)
    }
}

/// Full visual configuration of a teleport style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MovementStyle {
    pub name: String,
    pub camera_slide: bool,
    pub air_sparkles: bool,
    pub destination_sparkles: bool,
    pub show_beam: bool,
    pub beam_wave: bool,
    pub beam_arc: bool,
    pub beam_spiral: bool,
    pub beam_grow: bool,
    pub render_vertical_strip: bool,
    pub beam_half_width: f32,
    pub beam_segment_length: f32,
    pub beam_spiral_radius: f32,
    pub beam_v_strips: i32,
    pub texture_scroll_speed: f32,
    pub texture: Option<String>,
    pub start_teleporting_sound: Option<String>,
    pub start_teleporting_sound_volume: f32,
    pub end_teleporting_sound: Option<String>,
    pub end_teleporting_sound_volume: f32,
    pub teleport_on_release: bool,
    pub arc_aiming: bool,
}

impl Default for MovementStyle {
    fn default() -> Self {
        Self::from_preset(MovementStylePreset::Arc)
    }
}

impl MovementStyle {
    /// Build the preset values assigned by `VRMovementStyle.setStyle`.
    /// Fields not assigned by a Java branch keep the struct defaults
    /// (zero / false / `None`).
    pub fn from_preset(preset: MovementStylePreset) -> Self {
        let mut style = Self {
            name: preset.name().to_owned(),
            camera_slide: false,
            air_sparkles: false,
            destination_sparkles: false,
            show_beam: false,
            beam_wave: false,
            beam_arc: false,
            beam_spiral: false,
            beam_grow: false,
            render_vertical_strip: false,
            beam_half_width: 0.0,
            beam_segment_length: 0.0,
            beam_spiral_radius: 0.0,
            beam_v_strips: 0,
            texture_scroll_speed: 0.0,
            texture: None,
            start_teleporting_sound: None,
            start_teleporting_sound_volume: 0.0,
            end_teleporting_sound: None,
            end_teleporting_sound_volume: 0.0,
            teleport_on_release: false,
            arc_aiming: false,
        };
        match preset {
            MovementStylePreset::Minimal => {
                style.camera_slide = false;
                style.air_sparkles = true;
                style.destination_sparkles = true;
                style.show_beam = false;
                style.start_teleporting_sound = None;
                style.end_teleporting_sound_volume = 0.8;
                style.end_teleporting_sound = Some("mob.endermen.portal".to_owned());
                style.teleport_on_release = false;
                style.arc_aiming = false;
            }
            MovementStylePreset::Beam => {
                style.camera_slide = false;
                style.air_sparkles = true;
                style.destination_sparkles = true;
                style.show_beam = true;
                style.beam_wave = false;
                style.beam_arc = false;
                style.beam_spiral = false;
                style.beam_grow = true;
                style.beam_half_width = 0.1;
                style.beam_segment_length = 0.1;
                style.beam_v_strips = 16;
                style.render_vertical_strip = true;
                style.texture_scroll_speed = 3.0;
                style.texture = Some(BEAM_TEXTURE.to_owned());
                style.start_teleporting_sound = None;
                style.end_teleporting_sound_volume = 0.8;
                style.end_teleporting_sound = Some("mob.endermen.portal".to_owned());
                style.teleport_on_release = false;
                style.arc_aiming = false;
            }
            MovementStylePreset::Tunnel => {
                style.camera_slide = false;
                style.air_sparkles = true;
                style.destination_sparkles = true;
                style.show_beam = true;
                style.beam_wave = false;
                style.beam_arc = false;
                style.beam_spiral = true;
                style.beam_grow = true;
                style.beam_half_width = 0.1;
                style.beam_spiral_radius = 1.6;
                style.render_vertical_strip = true;
                style.beam_v_strips = 16;
                style.texture_scroll_speed = 3.0;
                style.texture = Some(BEAM_TEXTURE.to_owned());
                style.start_teleporting_sound = None;
                style.end_teleporting_sound_volume = 0.8;
                style.end_teleporting_sound = Some("mob.endermen.portal".to_owned());
                style.teleport_on_release = false;
                style.arc_aiming = false;
            }
            MovementStylePreset::Grapple => {
                style.camera_slide = true;
                style.air_sparkles = false;
                style.destination_sparkles = true;
                style.show_beam = true;
                style.beam_wave = true;
                style.beam_arc = false;
                style.beam_spiral = false;
                style.beam_grow = true;
                style.beam_half_width = 0.05;
                style.beam_segment_length = 0.05;
                style.render_vertical_strip = false;
                style.beam_v_strips = 2;
                style.texture_scroll_speed = 7.0;
                style.texture = Some(BEAM_TEXTURE.to_owned());
                style.start_teleporting_sound_volume = 0.5;
                style.end_teleporting_sound_volume = 0.5;
                style.start_teleporting_sound = None;
                style.end_teleporting_sound = Some("mob.endermen.portal".to_owned());
                style.teleport_on_release = false;
                style.arc_aiming = false;
            }
            MovementStylePreset::Arc => {
                style.camera_slide = false;
                style.air_sparkles = false;
                style.destination_sparkles = false;
                style.show_beam = true;
                style.beam_wave = false;
                style.beam_arc = false;
                style.beam_spiral = false;
                style.beam_grow = false;
                style.beam_half_width = 0.1;
                style.beam_v_strips = 1;
                style.render_vertical_strip = true;
                style.texture_scroll_speed = 3.0;
                style.texture = Some(BEAM_TEXTURE.to_owned());
                style.start_teleporting_sound = None;
                style.end_teleporting_sound_volume = 0.7;
                style.end_teleporting_sound = None;
                style.teleport_on_release = true;
                style.arc_aiming = true;
            }
        }
        style
    }

    /// Build a style by its case-sensitive preset name.
    pub fn from_name(name: &str) -> Option<Self> {
        MovementStylePreset::from_name(name).map(Self::from_preset)
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn default_style_is_arc() {
        let style = MovementStyle::default();
        assert_eq!(style, MovementStyle::from_preset(MovementStylePreset::Arc));
        assert_eq!(style.name, "Arc");
        assert!(style.show_beam);
        assert!(style.render_vertical_strip);
        assert_eq!(style.beam_half_width, 0.1);
        assert_eq!(style.beam_v_strips, 1);
        assert_eq!(style.texture_scroll_speed, 3.0);
        assert_eq!(style.end_teleporting_sound_volume, 0.7);
        assert_eq!(style.end_teleporting_sound, None);
        assert!(style.teleport_on_release);
        assert!(style.arc_aiming);
        assert!(!style.camera_slide);
        assert!(!style.air_sparkles);
    }

    #[test]
    fn minimal_has_no_beam_or_arc_aiming() {
        let style = MovementStyle::from_name("Minimal").unwrap();
        assert!(!style.show_beam);
        assert!(style.air_sparkles);
        assert!(style.destination_sparkles);
        assert_eq!(style.end_teleporting_sound_volume, 0.8);
        assert_eq!(
            style.end_teleporting_sound.as_deref(),
            Some("mob.endermen.portal")
        );
        assert!(!style.teleport_on_release);
        assert!(!style.arc_aiming);
        assert_eq!(style.texture, None);
    }

    #[test]
    fn beam_and_tunnel_presets_match_branches() {
        let beam = MovementStyle::from_name("Beam").unwrap();
        assert!(beam.show_beam && beam.beam_grow && !beam.beam_spiral);
        assert_eq!(beam.beam_segment_length, 0.1);
        assert_eq!(beam.beam_v_strips, 16);
        assert_eq!(beam.beam_spiral_radius, 0.0);
        assert_eq!(beam.texture.as_deref(), Some(BEAM_TEXTURE));

        let tunnel = MovementStyle::from_name("Tunnel").unwrap();
        assert!(tunnel.show_beam && tunnel.beam_spiral && tunnel.beam_grow);
        assert_eq!(tunnel.beam_spiral_radius, 1.6);
        assert_eq!(tunnel.beam_segment_length, 0.0);
        assert!(!tunnel.teleport_on_release);
    }

    #[test]
    fn grapple_preset_matches_branch() {
        let style = MovementStyle::from_name("Grapple").unwrap();
        assert!(style.camera_slide);
        assert!(style.show_beam && style.beam_wave && !style.beam_spiral);
        assert!(!style.air_sparkles);
        assert_eq!(style.beam_half_width, 0.05);
        assert_eq!(style.beam_segment_length, 0.05);
        assert_eq!(style.beam_v_strips, 2);
        assert!(!style.render_vertical_strip);
        assert_eq!(style.texture_scroll_speed, 7.0);
        assert_eq!(style.start_teleporting_sound_volume, 0.5);
        assert_eq!(style.end_teleporting_sound_volume, 0.5);
        assert!(!style.teleport_on_release);
    }

    #[test]
    fn unknown_style_name_is_none_and_case_sensitive() {
        assert_eq!(MovementStyle::from_name("Unknown"), None);
        assert_eq!(MovementStyle::from_name("arc"), None);
        assert_eq!(
            MovementStylePreset::from_name("Arc"),
            Some(MovementStylePreset::Arc)
        );
    }

    #[test]
    fn serde_roundtrip() {
        let style = MovementStyle::from_preset(MovementStylePreset::Tunnel);
        let json = serde_json::to_string(&style).unwrap();
        let parsed: MovementStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, style);
    }
}
