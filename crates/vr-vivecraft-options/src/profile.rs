// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of Vivecraft's `optionsviveprofiles.txt`
// profile store (`org.vivecraft.settings.profile.ProfileManager`). Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! The JSON profile store (`optionsviveprofiles.txt`).
//!
//! Structure: `selectedProfile` and `Profiles.<name>.<set>.<key> = value`.
//! The VR set is named `Vr`; `Mc`, `Of` and `Controller` are preserved as
//! opaque sets so callers can round-trip full profile files.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::ser::{PrettyFormatter, Serializer};
use thiserror::Error;

use crate::codec::{LoadReport, decode_config_lines, split_key_value};
use crate::settings::VrSettings;

/// Name of the default profile, which cannot be renamed or deleted.
pub const DEFAULT_PROFILE: &str = "Default";
/// Profile set for vanilla/optifine settings.
pub const PROFILE_SET_OF: &str = "Of";
/// Profile set for vanilla client options.
pub const PROFILE_SET_MC: &str = "Mc";
/// Profile set for Vivecraft VR settings.
pub const PROFILE_SET_VR: &str = "Vr";
/// Profile set for controller bindings.
pub const PROFILE_SET_CONTROLLER: &str = "Controller";

/// Default controller bindings from `ProfileManager.DEFAULT_BINDINGS`.
pub const DEFAULT_BINDINGS: [&str; 26] = [
    "key.playerlist:b:6:Button 6",
    "axis.updown:a:2:-:Y Rotation",
    "walk.forward:a:0:-:Y ",
    "gui.axis.leftright:a:3:-:X Rotation",
    "gui.axis.updown:a:2:-:Y Rotation",
    "key.sneak:b:9:Button 9",
    "gui.Left:px:-",
    "key.itemright:b:5:Button 5",
    "gui.Right:px:+",
    "key.left:a:1:-:X ",
    "gui.Select:b:0:Button 0",
    "key.aimcenter:b:8:Button 8",
    "key.pickItem:b:2:Button 2",
    "key.menu:b:7:Button 7",
    "key.attack:a:4:-:Z ",
    "gui.Up:py:-",
    "key.use:a:4:+:Z ",
    "axis.leftright:a:3:-:X Rotation",
    "gui.Down:py:+",
    "key.right:a:1:+:X ",
    "key.back:a:0:+:Y ",
    "key.inventory:b:3:Button 3",
    "key.jump:b:0:Button 0",
    "key.drop:b:1:Button 1",
    "gui.Back:b:1:Button 1",
    "key.itemleft:b:4:Button 4",
];

/// Errors returned by profile operations, with Vivecraft's wording.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
pub enum ProfileError {
    #[error("Profile '{0}' not found.")]
    ProfileNotFound(String),
    #[error("Profile '{0}' already exists.")]
    ProfileAlreadyExists(String),
    #[error("Cannot rename Default profile.")]
    CannotRenameDefault,
    #[error("Cannot delete Default profile.")]
    CannotDeleteDefault,
    #[error("Invalid profile JSON: {0}")]
    InvalidJson(String),
    #[error("Invalid profile data: {0}")]
    InvalidData(String),
}

/// One profile: a map of set name (`Vr`, `Mc`, `Of`, `Controller`, ...) to
/// key/value entries.
pub type ProfileData = BTreeMap<String, BTreeMap<String, Value>>;

/// Parsed contents of `optionsviveprofiles.txt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileStore {
    #[serde(rename = "selectedProfile")]
    pub selected_profile: String,
    #[serde(rename = "Profiles")]
    pub profiles: BTreeMap<String, ProfileData>,
    /// Unknown top-level JSON keys preserved from Java's `jsonConfigRoot`.
    #[serde(flatten)]
    pub extra_root: BTreeMap<String, Value>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert(DEFAULT_PROFILE.to_owned(), BTreeMap::new());
        Self {
            selected_profile: DEFAULT_PROFILE.to_owned(),
            profiles,
            extra_root: BTreeMap::new(),
        }
    }
}

impl ProfileStore {
    /// A fresh store with only the empty `Default` profile.
    pub fn new() -> Self {
        Self::default()
    }

    /// Lenient loader matching `ProfileManager.load()`: invalid JSON yields
    /// a fresh default store; missing `Profiles`/`Default` entries are
    /// created. A selected profile name that is absent from `Profiles` (or
    /// empty) is kept as the current profile name, exactly like Java;
    /// lookups for it return an empty map instead of falling back to
    /// `Default`.
    pub fn parse_lenient(json: &str) -> Self {
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(json) else {
            return Self::default();
        };

        let mut profiles = BTreeMap::new();
        if let Some(profile_objects) = root.get("Profiles").and_then(Value::as_object) {
            for (profile_name, profile_value) in profile_objects {
                let mut sets = BTreeMap::new();
                if let Some(set_objects) = profile_value.as_object() {
                    for (set_name, set_value) in set_objects {
                        let mut entries = BTreeMap::new();
                        if let Some(set_object) = set_value.as_object() {
                            for (key, value) in set_object {
                                if value.is_string() || value.is_number() || value.is_boolean() {
                                    entries.insert(key.clone(), value.clone());
                                } else if value.is_null() {
                                    entries.insert(key.clone(), Value::String(String::new()));
                                }
                            }
                        }
                        sets.insert(set_name.clone(), entries);
                    }
                }
                profiles.insert(profile_name.clone(), sets);
            }
        }

        let selected = root
            .get("selectedProfile")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_PROFILE)
            .to_owned();
        profiles.entry(DEFAULT_PROFILE.to_owned()).or_default();
        let extra_root = root
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "selectedProfile" | "Profiles"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();

        Self {
            selected_profile: selected,
            profiles,
            extra_root,
        }
    }

    /// Strict loader: parses the JSON typed form and checks that `Default`
    /// exists and the selected profile is present.
    pub fn from_json_str(json: &str) -> Result<Self, ProfileError> {
        let store: Self = serde_json::from_str(json)
            .map_err(|error| ProfileError::InvalidJson(error.to_string()))?;
        store.validate()?;
        Ok(store)
    }

    /// Validate the basic structural invariants of a store.
    pub fn validate(&self) -> Result<(), ProfileError> {
        if self.selected_profile.is_empty() {
            return Err(ProfileError::InvalidData(
                "selectedProfile must not be empty".to_owned(),
            ));
        }
        if !self.profiles.contains_key(DEFAULT_PROFILE) {
            return Err(ProfileError::InvalidData(
                "Profiles must contain the Default profile".to_owned(),
            ));
        }
        if !self.profiles.contains_key(&self.selected_profile) {
            return Err(ProfileError::ProfileNotFound(self.selected_profile.clone()));
        }
        Ok(())
    }

    /// Serialize with three-space indentation, matching Java's
    /// `JSONObject.toString(3)`.
    pub fn to_json_string(&self) -> Result<String, ProfileError> {
        let mut output = Vec::new();
        {
            let mut serializer =
                Serializer::with_formatter(&mut output, PrettyFormatter::with_indent(b"   "));
            self.serialize(&mut serializer)
                .map_err(|error| ProfileError::InvalidJson(error.to_string()))?;
        }
        String::from_utf8(output).map_err(|error| ProfileError::InvalidData(error.to_string()))
    }

    /// Whether `profile` exists.
    pub fn profile_exists(&self, profile: &str) -> bool {
        self.profiles.contains_key(profile)
    }

    /// Sorted profile names (`ProfileManager.getProfileList`).
    pub fn profile_list(&self) -> BTreeSet<String> {
        self.profiles.keys().cloned().collect()
    }

    /// Currently selected profile name.
    pub fn current_profile_name(&self) -> &str {
        &self.selected_profile
    }

    /// Select an existing profile.
    pub fn set_current_profile(&mut self, profile: &str) -> Result<(), ProfileError> {
        if !self.profile_exists(profile) {
            return Err(ProfileError::ProfileNotFound(profile.to_owned()));
        }
        self.selected_profile = profile.to_owned();
        Ok(())
    }

    /// Create an empty profile.
    pub fn create_profile(&mut self, profile: &str) -> Result<(), ProfileError> {
        if self.profile_exists(profile) {
            return Err(ProfileError::ProfileAlreadyExists(profile.to_owned()));
        }
        self.profiles.insert(profile.to_owned(), BTreeMap::new());
        Ok(())
    }

    /// Rename a profile; `Default` cannot be renamed.
    pub fn rename_profile(&mut self, old_name: &str, new_name: &str) -> Result<(), ProfileError> {
        if old_name == DEFAULT_PROFILE {
            return Err(ProfileError::CannotRenameDefault);
        }
        if !self.profile_exists(old_name) {
            return Err(ProfileError::ProfileNotFound(old_name.to_owned()));
        }
        if self.profile_exists(new_name) {
            return Err(ProfileError::ProfileAlreadyExists(new_name.to_owned()));
        }
        if let Some(data) = self.profiles.remove(old_name) {
            self.profiles.insert(new_name.to_owned(), data);
        }
        if self.selected_profile == old_name {
            self.selected_profile = new_name.to_owned();
        }
        Ok(())
    }

    /// Duplicate an existing profile under a new name.
    pub fn duplicate_profile(
        &mut self,
        original: &str,
        duplicate: &str,
    ) -> Result<(), ProfileError> {
        if !self.profile_exists(original) {
            return Err(ProfileError::ProfileNotFound(original.to_owned()));
        }
        if self.profile_exists(duplicate) {
            return Err(ProfileError::ProfileAlreadyExists(duplicate.to_owned()));
        }
        let data = self.profiles.get(original).cloned().unwrap_or_default();
        self.profiles.insert(duplicate.to_owned(), data);
        Ok(())
    }

    /// Delete a profile; `Default` cannot be deleted. Deleting the selected
    /// profile selects `Default`.
    pub fn delete_profile(&mut self, profile: &str) -> Result<(), ProfileError> {
        if profile == DEFAULT_PROFILE {
            return Err(ProfileError::CannotDeleteDefault);
        }
        if !self.profile_exists(profile) {
            return Err(ProfileError::ProfileNotFound(profile.to_owned()));
        }
        self.profiles.remove(profile);
        if self.selected_profile == profile {
            self.profiles.entry(DEFAULT_PROFILE.to_owned()).or_default();
            self.selected_profile = DEFAULT_PROFILE.to_owned();
        }
        Ok(())
    }

    /// String-valued view of a profile set; scalar numbers/booleans are
    /// converted to strings like Java's `JSONObject.getString`.
    pub fn get_profile_set(&self, profile: &str, set: &str) -> BTreeMap<String, String> {
        self.profiles
            .get(profile)
            .and_then(|sets| sets.get(set))
            .map(stringify_entries)
            .unwrap_or_default()
    }

    /// Replace a profile set with string entries, creating the profile or
    /// set when missing (matching `ProfileManager.setProfileSet`).
    pub fn set_profile_set(&mut self, profile: &str, set: &str, entries: BTreeMap<String, String>) {
        let encoded = entries
            .into_iter()
            .map(|(key, value)| (key, Value::String(value)))
            .collect();
        self.profiles
            .entry(profile.to_owned())
            .or_default()
            .insert(set.to_owned(), encoded);
    }

    /// String map of the `Vr` set for `profile`.
    pub fn get_vr_map(&self, profile: &str) -> BTreeMap<String, String> {
        self.get_profile_set(profile, PROFILE_SET_VR)
    }

    /// Replace the `Vr` set for `profile`.
    pub fn set_vr_map(&mut self, profile: &str, entries: BTreeMap<String, String>) {
        self.set_profile_set(profile, PROFILE_SET_VR, entries);
    }

    /// Apply a profile's `Vr` set to an existing settings object.
    ///
    /// Matches Java `ProfileManager.getProfileSet`: a missing or empty
    /// selected profile yields an empty map, so missing fields retain their
    /// current values and existing fields are re-applied over `settings`.
    pub fn apply_profile_to_settings(
        &self,
        profile: &str,
        settings: &mut VrSettings,
    ) -> Result<LoadReport, ProfileError> {
        let map = self.get_vr_map(profile);
        Ok(settings.apply_config_pairs(&map))
    }

    /// Load settings from a profile using defaults for missing keys.
    pub fn load_vr_settings(
        &self,
        profile: &str,
    ) -> Result<(VrSettings, LoadReport), ProfileError> {
        let mut settings = VrSettings::default();
        let report = self.apply_profile_to_settings(profile, &mut settings)?;
        Ok((settings, report))
    }

    /// Re-apply a profile's `Vr` set to existing settings (`VRSettings.loadAll`):
    /// keys absent from a partial profile keep their current value.
    pub fn load_vr_settings_into(&self, profile: &str, settings: &mut VrSettings) -> LoadReport {
        let map = self.get_vr_map(profile);
        settings.apply_config_pairs(&map)
    }

    /// Save settings to a profile, preserving unknown keys already present
    /// in its `Vr` set and preserving the other sets.
    pub fn save_vr_settings(&mut self, profile: &str, settings: &VrSettings) {
        let mut map = self.get_vr_map(profile);
        settings.write_into_config_map(&mut map);
        self.set_vr_map(profile, map);
    }

    /// Load the default controller bindings into the selected profile's
    /// `Controller` set (`ProfileManager.loadControllerDefaults`). No-op when
    /// the selected profile does not exist (`getCurrentProfile() == null`).
    pub fn load_controller_defaults(&mut self) {
        let profile = self.selected_profile.clone();
        if !self.profile_exists(&profile) {
            return;
        }
        let mut entries = BTreeMap::new();
        for binding in DEFAULT_BINDINGS {
            let (key, value) = split_key_value(binding);
            entries.insert(key.to_owned(), value.to_owned());
        }
        self.set_profile_set(&profile, PROFILE_SET_CONTROLLER, entries);
    }
}

/// Parse legacy `key:value` profile text into a map
/// (`ProfileManager.loadLegacySettings`).
pub fn parse_legacy_settings(text: &str) -> BTreeMap<String, String> {
    decode_config_lines(text)
}

fn stringify_entries(entries: &BTreeMap<String, Value>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        match value {
            Value::String(text) => {
                map.insert(key.clone(), text.clone());
            }
            Value::Number(number) => {
                map.insert(key.clone(), number.to_string());
            }
            Value::Bool(flag) => {
                map.insert(key.clone(), flag.to_string());
            }
            Value::Null => {
                map.insert(key.clone(), String::new());
            }
            Value::Array(_) | Value::Object(_) => {}
        }
    }
    map
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn default_store_has_default_profile_selected() {
        let store = ProfileStore::new();
        assert_eq!(store.current_profile_name(), "Default");
        assert!(store.profile_exists("Default"));
        assert_eq!(store.profile_list().len(), 1);
        assert!(store.validate().is_ok());
    }

    #[test]
    fn profile_management_matches_java_errors() {
        let mut store = ProfileStore::new();
        assert_eq!(
            store.create_profile("Default").unwrap_err(),
            ProfileError::ProfileAlreadyExists("Default".to_owned())
        );
        assert_eq!(
            store.set_current_profile("missing").unwrap_err(),
            ProfileError::ProfileNotFound("missing".to_owned())
        );
        store.create_profile("VR").unwrap();
        store.set_current_profile("VR").unwrap();
        assert_eq!(store.current_profile_name(), "VR");

        store.rename_profile("VR", "VR2").unwrap();
        assert_eq!(store.current_profile_name(), "VR2");
        assert!(!store.profile_exists("VR"));
        assert_eq!(
            store.rename_profile("Default", "Other").unwrap_err(),
            ProfileError::CannotRenameDefault
        );
        assert_eq!(
            store.rename_profile("VR2", "Default").unwrap_err(),
            ProfileError::ProfileAlreadyExists("Default".to_owned())
        );

        store.duplicate_profile("VR2", "Copy").unwrap();
        assert!(store.profile_exists("Copy"));
        store.set_current_profile("Copy").unwrap();
        store.delete_profile("Copy").unwrap();
        assert_eq!(store.current_profile_name(), "Default");
        assert_eq!(
            store.delete_profile("Default").unwrap_err(),
            ProfileError::CannotDeleteDefault
        );
    }

    #[test]
    fn save_and_load_vr_settings_preserves_unknown_keys_and_other_sets() {
        let mut store = ProfileStore::new();
        let mut vr_map = BTreeMap::new();
        vr_map.insert("futureKey".to_owned(), "future".to_owned());
        vr_map.insert("worldScale".to_owned(), "2.0".to_owned());
        store.set_vr_map("Default", vr_map);
        store.set_profile_set(
            "Default",
            PROFILE_SET_MC,
            BTreeMap::from([("fov".to_owned(), "90".to_owned())]),
        );

        let mut settings = VrSettings::default();
        settings.world_scale = 4.0;
        settings.hud_scale = 1.5;
        store.save_vr_settings("Default", &settings);

        let saved = store.get_vr_map("Default");
        assert_eq!(saved.get("futureKey").unwrap(), "future");
        assert_eq!(saved.get("worldScale").unwrap(), "4.0");
        assert_eq!(saved.get("headHudScale").unwrap(), "1.5");
        assert_eq!(
            store
                .get_profile_set("Default", PROFILE_SET_MC)
                .get("fov")
                .unwrap(),
            "90"
        );

        let (loaded, report) = store.load_vr_settings("Default").unwrap();
        assert_eq!(loaded.world_scale, 4.0);
        assert_eq!(loaded.hud_scale, 1.5);
        assert_eq!(report.unknown, vec!["futureKey".to_owned()]);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn load_vr_settings_missing_profile_uses_empty_map() {
        let store = ProfileStore::new();
        let (settings, report) = store.load_vr_settings("nope").unwrap();
        assert_eq!(settings, VrSettings::default());
        assert!(report.applied.is_empty());
        assert!(report.unknown.is_empty());
        assert!(report.errors.is_empty());

        let store = ProfileStore::parse_lenient(r#"{"selectedProfile":"Missing","Profiles":{}}"#);
        let (settings, report) = store
            .load_vr_settings(store.current_profile_name())
            .unwrap();
        assert_eq!(settings, VrSettings::default());
        assert!(report.applied.is_empty());
    }

    #[test]
    fn load_vr_settings_into_preserves_fields_absent_from_partial_profile() {
        let mut store = ProfileStore::new();
        store.set_vr_map(
            "Default",
            BTreeMap::from([
                ("seated".to_owned(), "true".to_owned()),
                ("worldScale".to_owned(), "2.5".to_owned()),
            ]),
        );
        let mut settings = VrSettings::default();
        settings.hud_scale = 1.5;
        settings.vr_quick_commands[0] = "/keep".to_owned();
        let report = store.load_vr_settings_into("Default", &mut settings);
        assert!(report.errors.is_empty());
        assert!(report.unknown.is_empty());
        assert!(settings.seated);
        assert_eq!(settings.world_scale, 2.5);
        assert_eq!(settings.hud_scale, 1.5);
        assert_eq!(settings.vr_quick_commands[0], "/keep");
    }

    #[test]
    fn unknown_root_keys_are_preserved_on_roundtrip() {
        let json = r#"{
            "selectedProfile": "Default",
            "Profiles": {"Default": {}},
            "extraObject": {"a": 1},
            "futureRootKey": "keep-me"
        }"#;
        let mut store = ProfileStore::parse_lenient(json);
        assert_eq!(store.extra_root.len(), 2);
        assert!(store.extra_root.contains_key("extraObject"));
        assert_eq!(
            store.extra_root.get("futureRootKey"),
            Some(&Value::String("keep-me".to_owned()))
        );
        let saved = store.to_json_string().unwrap();
        assert!(saved.contains("\"futureRootKey\""));
        let reparsed = ProfileStore::parse_lenient(&saved);
        assert_eq!(reparsed, store);
        let strict = ProfileStore::from_json_str(json).unwrap();
        assert_eq!(strict, store);
        store.extra_root.clear();
        let cleared = ProfileStore::parse_lenient(&store.to_json_string().unwrap());
        assert!(cleared.extra_root.is_empty());
    }

    #[test]
    fn json_roundtrip_uses_three_space_indent() {
        let mut store = ProfileStore::new();
        store.create_profile("Seated").unwrap();
        store.set_vr_map(
            "Seated",
            BTreeMap::from([("seated".to_owned(), "true".to_owned())]),
        );
        let json = store.to_json_string().unwrap();
        assert!(json.contains("\n   \"Profiles\""));
        let parsed = ProfileStore::from_json_str(&json).unwrap();
        assert_eq!(parsed, store);
        let lenient = ProfileStore::parse_lenient(&json);
        assert_eq!(lenient, store);
    }

    #[test]
    fn lenient_parser_repairs_invalid_or_incomplete_documents() {
        assert_eq!(ProfileStore::parse_lenient("not json"), ProfileStore::new());
        assert_eq!(ProfileStore::parse_lenient("[]"), ProfileStore::new());

        let store = ProfileStore::parse_lenient(
            r#"{"selectedProfile":"Missing","Profiles":{"Seated":{"Vr":{"seated":"true"},"Mc":{}}}}"#,
        );
        assert_eq!(store.current_profile_name(), "Missing");
        assert!(store.profile_exists("Default"));
        assert!(store.profile_exists("Seated"));
        assert!(store.get_vr_map("Missing").is_empty());
        assert_eq!(store.get_vr_map("Seated").get("seated").unwrap(), "true");

        let store = ProfileStore::parse_lenient(r#"{"selectedProfile":"","Profiles":{}}"#);
        assert_eq!(store.current_profile_name(), "");
        assert!(store.profile_exists("Default"));
        assert!(store.get_vr_map("").is_empty());

        let store = ProfileStore::parse_lenient(
            r#"{"Profiles":{"Default":{"Vr":{"worldScale":2.5,"seated":true}}}}"#,
        );
        assert_eq!(store.current_profile_name(), "Default");
        assert_eq!(
            store.get_vr_map("Default").get("worldScale").unwrap(),
            "2.5"
        );
        assert_eq!(store.get_vr_map("Default").get("seated").unwrap(), "true");
    }

    #[test]
    fn strict_parser_rejects_invalid_structure() {
        assert!(ProfileStore::from_json_str("not json").is_err());
        let error = ProfileStore::from_json_str(r#"{"selectedProfile":"Default","Profiles":{}}"#)
            .unwrap_err();
        assert!(matches!(error, ProfileError::InvalidData(_)));
        let error = ProfileStore::from_json_str(
            r#"{"selectedProfile":"Missing","Profiles":{"Default":{}}}"#,
        )
        .unwrap_err();
        assert_eq!(error, ProfileError::ProfileNotFound("Missing".to_owned()));
    }

    #[test]
    fn controller_defaults_parse_into_selected_profile() {
        let mut store = ProfileStore::new();
        store.load_controller_defaults();
        let controller = store.get_profile_set("Default", PROFILE_SET_CONTROLLER);
        assert_eq!(controller.len(), 26);
        assert_eq!(controller.get("key.attack").unwrap(), "a:4:-:Z ");
        assert_eq!(store.profile_list().len(), 1);
    }

    #[test]
    fn controller_defaults_are_noop_when_selected_profile_is_missing() {
        let mut store =
            ProfileStore::parse_lenient(r#"{"selectedProfile":"Missing","Profiles":{}}"#);
        store.load_controller_defaults();
        assert!(!store.profile_exists("Missing"));
        assert!(
            store
                .get_profile_set("Missing", PROFILE_SET_CONTROLLER)
                .is_empty()
        );
        assert_eq!(store.profile_list().len(), 1);

        let mut store = ProfileStore::parse_lenient(r#"{"selectedProfile":"","Profiles":{}}"#);
        store.load_controller_defaults();
        assert!(!store.profile_exists(""));
        assert_eq!(store.profile_list().len(), 1);
    }

    #[test]
    fn legacy_settings_text_parses_key_value_lines() {
        let map = parse_legacy_settings("a:1\nb:two:three\nempty\n");
        assert_eq!(map.get("a").unwrap(), "1");
        assert_eq!(map.get("b").unwrap(), "two:three");
        assert_eq!(map.get("empty").unwrap(), "");
    }
}
