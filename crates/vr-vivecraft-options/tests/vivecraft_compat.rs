// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's VR settings schema.
// Reference: https://github.com/jrbudda/Vivecraft_117 (commit b562f40),
// LGPL-3.0-or-later.

#![allow(clippy::field_reassign_with_default)]

use std::collections::BTreeMap;

use vr_vivecraft_options::{
    ExternalCameraConfig, FreeMove, MirrorMode, MovementStyle, ProfileStore, Quaternion, RgbColor,
    ServerOverrides, VrOption, VrSettings, decode_config_lines, encode_config_lines,
};

#[test]
fn vivecraft_profile_fixture_loads_saves_and_preserves_other_sets() {
    let fixture = r#"{
   "selectedProfile": "Default",
   "Profiles": {
      "Default": {
         "Vr": {
            "worldScale": "2.0",
            "displayMirrorMode": "12",
            "seated": "true",
            "QUICKCOMMAND_0": "/home",
            "futureSetting": "keep-me"
         },
         "Mc": {
            "fov": "90"
         },
         "Controller": {
            "key.attack": "a:4:-:Z "
         }
      }
   }
}"#;
    let mut store = ProfileStore::from_json_str(fixture).unwrap();
    assert_eq!(store.current_profile_name(), "Default");

    let (mut settings, report) = store.load_vr_settings("Default").unwrap();
    assert_eq!(report.unknown, vec!["futureSetting".to_owned()]);
    assert!(report.errors.is_empty());
    assert_eq!(settings.world_scale, 2.0);
    assert_eq!(settings.display_mirror_mode, MirrorMode::Single);
    assert!(settings.seated);
    assert_eq!(settings.vr_quick_commands[0], "/home");
    assert_eq!(settings.vr_quick_commands[1], "/gamemode creative");
    assert!(settings.validate().is_ok());

    settings.world_rotation_increment = 90.0;
    store.save_vr_settings("Default", &settings);
    let saved = store.to_json_string().unwrap();
    let reparsed = ProfileStore::parse_lenient(&saved);
    assert_eq!(
        reparsed.get_vr_map("Default").get("futureSetting").unwrap(),
        "keep-me"
    );
    assert_eq!(
        reparsed
            .get_vr_map("Default")
            .get("vrWorldRotationIncrement")
            .unwrap(),
        "90.0"
    );
    assert_eq!(
        reparsed
            .get_profile_set("Default", "Mc")
            .get("fov")
            .unwrap(),
        "90"
    );
    assert_eq!(
        reparsed
            .get_profile_set("Default", "Controller")
            .get("key.attack")
            .unwrap(),
        "a:4:-:Z "
    );
}

#[test]
fn key_value_codec_handles_legacy_and_split_keys() {
    let text = "\
worldScale:1.5
vrWorldRotationIncrement:0
vrFreeMoveMode:5
displayMirrorMode:16
mixedRealityKeyColor:255,0,128
vrFixedCamrotW:1.0
vrFixedCamrotX:0.0
vrFixedCamrotY:0.0
vrFixedCamrotZ:0.0
QUICKCOMMAND_0:/spawn
";
    let pairs = decode_config_lines(text);
    let (settings, report) = VrSettings::from_config_pairs(&pairs);
    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert_eq!(settings.world_scale, 1.5);
    assert_eq!(settings.world_rotation_increment, 0.0);
    assert_eq!(settings.vr_free_move_mode, FreeMove::Room);
    assert_eq!(settings.display_mirror_mode, MirrorMode::Cropped);
    assert_eq!(settings.mixed_reality_key_color, RgbColor::new(255, 0, 128));
    assert_eq!(settings.vr_fixed_camrot_quat, Quaternion::IDENTITY);
    assert_eq!(settings.vr_quick_commands[0], "/spawn");

    let roundtrip = VrSettings::from_config_pairs(&decode_config_lines(&encode_config_lines(
        &settings.to_config_pairs(),
    )))
    .0;
    assert_eq!(roundtrip, settings);
}

#[test]
fn validation_and_sanitize_fix_out_of_range_values() {
    let mut settings = VrSettings::default();
    settings.world_scale = f32::NAN;
    settings.hud_opacity = 5.0;
    settings.world_rotation = -450.0;
    settings.physical_gui_enabled = true;
    settings.bad_stereo_provider_plugin_id = "opencomposite".to_owned();
    assert!(settings.validate().is_err());
    let changes = settings.sanitize();
    assert!(!changes.is_empty());
    assert!(settings.validate().is_ok());
    assert_eq!(settings.world_scale, 1.0);
    assert_eq!(settings.hud_opacity, 1.0);
    assert_eq!(settings.world_rotation, 270.0);
    assert!(!settings.physical_gui_enabled);
    assert_eq!(settings.stereo_provider_plugin_id, "opencomposite");
    assert!(settings.sanitize().is_empty());
}

#[test]
fn server_overrides_and_external_camera_apply_to_settings() {
    let mut overrides = ServerOverrides::default();
    overrides.apply_entry("worldScale", "4.0").unwrap();
    overrides.apply_entry("worldScale.max", "2.5").unwrap();
    overrides.apply_entry("teleportLimitUp", "0").unwrap();
    overrides.apply_entry("limitedTeleport", "false").unwrap();

    let mut settings = VrSettings::default();
    assert_eq!(overrides.world_scale(&settings), 2.5);
    assert_eq!(overrides.teleport_up_limit(&settings), 0);
    assert!(!overrides.limited_teleport(&settings));
    assert_eq!(
        ServerOverrides::network_name(VrOption::WorldScale),
        Some("worldScale")
    );

    let camera =
        ExternalCameraConfig::parse_cfg("x=1\ny=2\nz=3\nrx=0\nry=0\nrz=0\nfov=60\n").unwrap();
    camera.apply_to(&mut settings);
    assert_eq!(settings.vr_fixed_campos_y, 2.0);
    assert_eq!(settings.mixed_reality_fov, 60.0);
    assert_eq!(settings.vr_fixed_camrot_quat, Quaternion::IDENTITY);
}

#[test]
fn option_metadata_and_movement_presets_are_available() {
    let map = BTreeMap::from([("headHudScale".to_owned(), "1.5".to_owned())]);
    let key = map.keys().next().unwrap();
    assert_eq!(
        vr_vivecraft_options::option_for_config_key(key),
        Some(VrOption::HudScale)
    );
    assert_eq!(VrOption::WorldScale.apply_special_float(0.0), 0.1);
    assert_eq!(VrOption::WorldScale.apply_special_float(1.0), 0.25);
    assert_eq!(VrOption::WorldScale.slider_to_value(1.0), 100.0);
    assert_eq!(MovementStyle::default().name, "Arc");
}
