# vr-vivecraft-options

Pure-Rust schema, codecs, validation and metadata for Vivecraft's VR settings.
The crate has no Minecraft, game-engine, rendering or VR-runtime dependencies:
it only uses `serde`, `serde_json` and `thiserror`.

## Licence and provenance

This crate is a **Rust port/derivative of Vivecraft 1.17's VR settings**
(schema, keys, defaults, ranges, profile format and behaviour). The Rust
source files live in this crate; no Java source files are vendored here.

Vivecraft/Minecrift is Copyright 2013 Pete Tabram, Mark Browning, StellaArtois
and contributors. The Vivecraft 1.17 Java headers state "Licensed under the
LGPL 3.0 or later (See LICENSE.md for details)" and its `LICENSE.md` includes
the LGPLv3 text. This crate is distributed under **LGPL-3.0-or-later**; every
source file carries an SPDX header and the reference below, and the crate
assumes the LGPL obligations (notice, corresponding source, licence texts and
relinking). The full LGPLv3 text is in [`LICENSE`](LICENSE); the GPLv3 text it
incorporates is in [`COPYING`](COPYING). The attribution notice is in
[THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md).

Reference source: [jrbudda/Vivecraft_117](https://github.com/jrbudda/Vivecraft_117)
at commit `b562f40c326c933b2a01a8268890332c4c43b3b4` (`src/VR/org/vivecraft/`).

## What is covered

| Vivecraft source | Rust module | Coverage |
| --- | --- | --- |
| `settings/VRSettings.java` | `settings`, `options`, `codec` | All 116 persisted `@SettingField` fields with equivalent defaults; all 86 `VrOptions` (including `PHYSICAL_GUI.loadOption` forcing `false`); split-key `key:value` map; legacy numeric enum codes |
| `settings/OptionEnum.java` | `enums` | Language keys, next/previous cycling, config names and legacy conversions |
| `PhysicalKeyboard.java` | `enums` | `KeyboardTheme` (10 themes) and keyboard character rows |
| `settings/profile/ProfileManager.java`, `ProfileReader/Writer.java` | `profile` | `optionsviveprofiles.txt` JSON store (`selectedProfile`, `Profiles.<name>.<set>`), profile CRUD, legacy lines, default controller bindings |
| `settings/VRSettings.ServerOverrides` + `ClientPacketListener` patch | `server` | `SETTING_OVERRIDE` names, values and float-option `.min`/`.max` bounds (including the teleport limits) |
| `settings/VRHotkeys.java` | `external_camera` | `ExternalCamera.cfg` parsing and application to fixed/moving camera settings |
| `gameplay/VRMovementStyle.java` | `movement_style` | `Arc`, `Minimal`, `Beam`, `Tunnel`, `Grapple` teleport presets |
| `settings/AutoCalibration.java` | `settings` | Default 1.52 m player height and manual calibration sentinel `-1` |
| `utils/math/Quaternion.java`, `Vector3.java`, `Angle.java` | `math` | CSV codecs, Euler orders, quaternion products and normalization helpers |
| `patches/VR/net/minecraft/client/Minecraft.java.patch` | `validation` | Provider fallback promotion, smooth tick count minimum |

Non-persisted runtime caches in `VRSettings` (`storeDebugAim`,
`reverseShootingEye`, `worldRotationCached`, `shouldRenderSelf`,
`tmpRenderSelf`, `mixedRealityAspectRatio`, `floatInventory`) are intentionally
not part of the persisted schema.

## Persisted settings correspondence

Every `@SettingField` in `VRSettings` is represented by a field on
`VrSettings`. The `Vr` profile map stores arrays and quaternions as separate
keys (`QUICKCOMMAND_0..11`, `RADIAL_0..7`, `RADIALALT_0..7`,
`vrFixedCamrotW/X/Y/Z`, `mrMovingCamOffsetRotW/X/Y/Z`), while `originOffset`
and `mixedRealityKeyColor` use comma-separated values.

| # | Vivecraft Java field | Config key(s) | Rust field in `VrSettings` | Default |
| ---: | --- | --- | --- | --- |
| 1 | `version` | `version` | `version` | 0 (`UNKNOWN_VERSION`) |
| 2 | `stereoProviderPluginID` | `stereoProviderPluginID` | `stereo_provider_plugin_id` | `openvr` |
| 3 | `badStereoProviderPluginID` | `badStereoProviderPluginID` | `bad_stereo_provider_plugin_id` | "" |
| 4 | `smoothRunTickCount` | `smoothRunTickCount` | `smooth_run_tick_count` | `21` (Java 20 normalized to positive odd) |
| 5 | `smoothTick` | `smoothTick` | `smooth_tick` | `false` |
| 6 | `vrQuickCommands` | `QUICKCOMMAND_0..11` | `vr_quick_commands` | 12 quick-command defaults |
| 7 | `vrRadialItems` | `RADIAL_0..7` | `vr_radial_items` | 8 radial binding defaults |
| 8 | `vrRadialItemsAlt` | `RADIALALT_0..7` | `vr_radial_items_alt` | 8 empty strings |
| 9 | `reverseHands` | `reverseHands` | `reverse_hands` | `false` |
| 10 | `worldScale` | `worldScale` | `world_scale` | `1.0` |
| 11 | `worldRotation` | `worldRotation` | `world_rotation` | `0.0` |
| 12 | `worldRotationIncrement` | `vrWorldRotationIncrement` | `world_rotation_increment` | `45.0` |
| 13 | `xSensitivity` | `xSensitivity` | `x_sensitivity` | `1.0` |
| 14 | `ySensitivity` | `ySensitivity` | `y_sensitivity` | `1.0` |
| 15 | `keyholeX` | `keyholeX` | `keyhole_x` | `15.0` |
| 16 | `headToHmdLength` | `headToHmdLength` | `head_to_hmd_length` | `0.10000000149011612` (Java `0.10f` promoted to double) |
| 17 | `autoCalibration` | `autoCalibration` | `auto_calibration` | `-1.0` |
| 18 | `manualCalibration` | `manualCalibration` | `manual_calibration` | `-1.0` |
| 19 | `alwaysSimulateKeyboard` | `alwaysSimulateKeyboard` | `always_simulate_keyboard` | `false` |
| 20 | `bowMode` | `bowMode` | `bow_mode` | `BowMode::On` |
| 21 | `keyboardKeys` | `keyboardKeys` | `keyboard_keys` | US keyboard row (see `DEFAULT_KEYBOARD_KEYS`) |
| 22 | `keyboardKeysShift` | `keyboardKeysShift` | `keyboard_keys_shift` | shifted keyboard row (see `DEFAULT_KEYBOARD_KEYS_SHIFT`) |
| 23 | `hrtfSelection` | `hrtfSelection` | `hrtf_selection` | `0` |
| 24 | `disableFun` | `disableFun` | `disable_fun` | `false` |
| 25 | `firstRun` | `firstRun` | `first_run` | `true` |
| 26 | `rightclickDelay` | `rightclickDelay` | `rightclick_delay` | `RightClickDelay::Vanilla` |
| 27 | `inertiaFactor` | `inertiaFactor` | `inertia_factor` | `InertiaFactor::Normal` |
| 28 | `walkUpBlocks` | `walkUpBlocks` | `walk_up_blocks` | `true` |
| 29 | `simulateFalling` | `simulateFalling` | `simulate_falling` | `true` |
| 30 | `weaponCollision` | `weaponCollisionNew` | `weapon_collision` | `WeaponCollision::Auto` |
| 31 | `movementSpeedMultiplier` | `movementSpeedMultiplier` | `movement_speed_multiplier` | `1.0` |
| 32 | `vrFreeMoveMode` | `vrFreeMoveMode` | `vr_free_move_mode` | `FreeMove::Controller` |
| 33 | `vrLimitedSurvivalTeleport` | `limitedTeleport` | `vr_limited_survival_teleport` | `true` |
| 34 | `vrTeleportUpLimit` | `teleportLimitUp` | `vr_teleport_up_limit` | `1` |
| 35 | `vrTeleportDownLimit` | `teleportLimitDown` | `vr_teleport_down_limit` | `4` |
| 36 | `vrTeleportHorizLimit` | `teleportLimitHoriz` | `vr_teleport_horiz_limit` | `16` |
| 37 | `seated` | `seated` | `seated` | `false` |
| 38 | `seatedUseHMD` | `seatedhmd` | `seated_use_hmd` | `false` |
| 39 | `jumpThreshold` | `jumpThreshold` | `jump_threshold` | `0.05` |
| 40 | `sneakThreshold` | `sneakThreshold` | `sneak_threshold` | `0.4` |
| 41 | `crawlThreshold` | `crawlThreshold` | `crawl_threshold` | `0.82` |
| 42 | `realisticJumpEnabled` | `realisticJumpEnabled` | `realistic_jump_enabled` | `true` |
| 43 | `realisticSneakEnabled` | `realisticSneakEnabled` | `realistic_sneak_enabled` | `true` |
| 44 | `realisticClimbEnabled` | `realisticClimbEnabled` | `realistic_climb_enabled` | `true` |
| 45 | `realisticSwimEnabled` | `realisticSwimEnabled` | `realistic_swim_enabled` | `true` |
| 46 | `realisticRowEnabled` | `realisticRowEnabled` | `realistic_row_enabled` | `true` |
| 47 | `backpackSwitching` | `backpackSwitching` | `backpack_switching` | `true` |
| 48 | `physicalGuiEnabled` | `physicalGuiEnabled` | `physical_gui_enabled` | `false` |
| 49 | `walkMultiplier` | `walkMultiplier` | `walk_multiplier` | `1.0` |
| 50 | `allowCrawling` | `allowCrawling` | `allow_crawling` | `true` |
| 51 | `vrShowBlueCircleBuddy` | `bcbOn` | `vr_show_blue_circle_buddy` | `true` |
| 52 | `vehicleRotation` | `vehicleRotation` | `vehicle_rotation` | `true` |
| 53 | `analogMovement` | `analogMovement` | `analog_movement` | `true` |
| 54 | `autoSprint` | `autoSprint` | `auto_sprint` | `true` |
| 55 | `autoSprintThreshold` | `autoSprintThreshold` | `auto_sprint_threshold` | `0.9` |
| 56 | `originOffset` | `originOffset` | `origin_offset` | (0, 0, 0) |
| 57 | `allowStandingOriginOffset` | `allowStandingOriginOffset` | `allow_standing_origin_offset` | `false` |
| 58 | `seatedFreeMove` | `seatedFreeMove` | `seated_free_move` | `false` |
| 59 | `forceStandingFreeMove` | `forceStandingFreeMove` | `force_standing_free_move` | `false` |
| 60 | `useFsaa` | `useFsaa` | `use_fsaa` | `true` |
| 61 | `useFOVReduction` | `fovReduction` | `use_fov_reduction` | `false` |
| 62 | `fovRedutioncOffset` | `fovRedutioncOffset` | `fov_reduction_offset` | `0.1` |
| 63 | `fovReductionMin` | `fovReductionMin` | `fov_reduction_min` | `0.25` |
| 64 | `vrUseStencil` | `stencilOn` | `vr_use_stencil` | `true` |
| 65 | `insideBlockSolidColor` | `insideBlockSolidColor` | `inside_block_solid_color` | `false` |
| 66 | `renderScaleFactor` | `renderScaleFactor` | `render_scale_factor` | `1.0` |
| 67 | `displayMirrorMode` | `displayMirrorMode` | `display_mirror_mode` | `MirrorMode::Cropped` |
| 68 | `displayMirrorLeftEye` | `displayMirrorLeftEye` | `display_mirror_left_eye` | `false` |
| 69 | `menuWorldSelection` | `menuWorldSelection` | `menu_world_selection` | `MenuWorld::Both` |
| 70 | `mixedRealityKeyColor` | `mixedRealityKeyColor` | `mixed_reality_key_color` | (0, 0, 0) |
| 71 | `mixedRealityRenderHands` | `mixedRealityRenderHands` | `mixed_reality_render_hands` | `false` |
| 72 | `mixedRealityUnityLike` | `mixedRealityUnityLike` | `mixed_reality_unity_like` | `true` |
| 73 | `mixedRealityUndistorted` | `mixedRealityUndistorted` | `mixed_reality_undistorted` | `true` |
| 74 | `mixedRealityAlphaMask` | `mixedRealityAlphaMask` | `mixed_reality_alpha_mask` | `false` |
| 75 | `mixedRealityFov` | `mixedRealityFov` | `mixed_reality_fov` | `40.0` |
| 76 | `vrFixedCamposX` | `vrFixedCamposX` | `vr_fixed_campos_x` | `-1.0` |
| 77 | `vrFixedCamposY` | `vrFixedCamposY` | `vr_fixed_campos_y` | `2.4` |
| 78 | `vrFixedCamposZ` | `vrFixedCamposZ` | `vr_fixed_campos_z` | `2.7` |
| 79 | `vrFixedCamrotQuat` | `vrFixedCamrotW/X/Y/Z` | `vr_fixed_camrot_quat` | `Quaternion::new(0.962, 0.125, 0.239, 0.041)` |
| 80 | `mrMovingCamOffsetX` | `mrMovingCamOffsetX` | `mr_moving_cam_offset_x` | `0.0` |
| 81 | `mrMovingCamOffsetY` | `mrMovingCamOffsetY` | `mr_moving_cam_offset_y` | `0.0` |
| 82 | `mrMovingCamOffsetZ` | `mrMovingCamOffsetZ` | `mr_moving_cam_offset_z` | `0.0` |
| 83 | `mrMovingCamOffsetRotQuat` | `mrMovingCamOffsetRotW/X/Y/Z` | `mr_moving_cam_offset_rot_quat` | `Quaternion::IDENTITY` |
| 84 | `externalCameraAngleOrder` | `externalCameraAngleOrder` | `external_camera_angle_order` | `AngleOrder::Xzy` |
| 85 | `handCameraFov` | `handCameraFov` | `hand_camera_fov` | `70.0` |
| 86 | `handCameraResScale` | `handCameraResScale` | `hand_camera_res_scale` | `1.0` |
| 87 | `mixedRealityRenderCameraModel` | `mixedRealityRenderCameraModel` | `mixed_reality_render_camera_model` | `true` |
| 88 | `vrTouchHotbar` | `vrTouchHotbar` | `vr_touch_hotbar` | `true` |
| 89 | `hudScale` | `headHudScale` | `hud_scale` | `1.0` |
| 90 | `hudDistance` | `hudDistance` | `hud_distance` | `1.25` |
| 91 | `hudPitchOffset` | `hudPitchOffset` | `hud_pitch_offset` | `-2.0` |
| 92 | `hudYawOffset` | `hudYawOffset` | `hud_yaw_offset` | `0.0` |
| 93 | `menuAlwaysFollowFace` | `menuAlwaysFollowFace` | `menu_always_follow_face` | `false` |
| 94 | `vrHudLockMode` | `vrHudLockMode` | `vr_hud_lock_mode` | `HudLock::Wrist` |
| 95 | `hudOcclusion` | `hudOcclusion` | `hud_occlusion` | `true` |
| 96 | `crosshairScale` | `crosshairScale` | `crosshair_scale` | `1.0` |
| 97 | `crosshairScalesWithDistance` | `crosshairScalesWithDistance` | `crosshair_scales_with_distance` | `false` |
| 98 | `renderInGameCrosshairMode` | `renderInGameCrosshairMode` | `render_in_game_crosshair_mode` | `RenderPointerElement::Always` |
| 99 | `renderBlockOutlineMode` | `renderBlockOutlineMode` | `render_block_outline_mode` | `RenderPointerElement::Always` |
| 100 | `hudOpacity` | `hudOpacity` | `hud_opacity` | `1.0` |
| 101 | `menuBackground` | `menuBackground` | `menu_background` | `false` |
| 102 | `menuCrosshairScale` | `menuCrosshairScale` | `menu_crosshair_scale` | `1.0` |
| 103 | `useCrosshairOcclusion` | `useCrosshairOcclusion` | `use_crosshair_occlusion` | `true` |
| 104 | `seatedHudAltMode` | `seatedHudAltMode` | `seated_hud_alt_mode` | `true` |
| 105 | `autoOpenKeyboard` | `autoOpenKeyboard` | `auto_open_keyboard` | `false` |
| 106 | `forceHardwareDetection` | `forceHardwareDetection` | `force_hardware_detection` | `0` |
| 107 | `radialModeHold` | `radialModeHold` | `radial_mode_hold` | `true` |
| 108 | `physicalKeyboard` | `physicalKeyboard` | `physical_keyboard` | `true` |
| 109 | `physicalKeyboardScale` | `physicalKeyboardScale` | `physical_keyboard_scale` | `1.0` |
| 110 | `physicalKeyboardTheme` | `physicalKeyboardTheme` | `physical_keyboard_theme` | `KeyboardTheme::Default` |
| 111 | `allowAdvancedBindings` | `allowAdvancedBindings` | `allow_advanced_bindings` | `false` |
| 112 | `chatNotifications` | `chatNotifications` | `chat_notifications` | `ChatNotifications::None` |
| 113 | `chatNotificationSound` | `chatNotificationSound` | `chat_notification_sound` | `block.note_block.bell` |
| 114 | `guiAppearOverBlock` | `guiAppearOverBlock` | `gui_appear_over_block` | `true` |
| 115 | `hideGUI` | `hideGUI` | `hide_gui` | `false` |
| 116 | `monoFOV` | `monoFOV` | `mono_fov` | `0.0` |

### `VrOptions` (86 entries, Java ordinal order)

`VrOption` reproduces every `VRSettings.VrOptions` constant in ordinal order,
including the Java enum name, slider metadata (`min`, `max`, `step`,
`decimal_places`), boolean language keys, config field mapping, action-only
options (`DUMMY`, `RESET_ORIGIN`, `RELOAD_EXTERNAL_CAMERA`), and the special
slider transforms for `WORLD_SCALE` and `WORLD_ROTATION_INCREMENT`.

```text
`DUMMY` (0), `HUD_SCALE` (1), `HUD_DISTANCE` (2), `HUD_LOCK_TO` (3), `HUD_OPACITY` (4),
`HUD_HIDE` (5), `RENDER_MENU_BACKGROUND` (6), `HUD_OCCLUSION` (7), `MENU_ALWAYS_FOLLOW_FACE` (8),
`CROSSHAIR_OCCLUSION` (9), `CROSSHAIR_SCALE` (10), `MENU_CROSSHAIR_SCALE` (11),
`RENDER_CROSSHAIR_MODE` (12), `CHAT_NOTIFICATIONS` (13), `CHAT_NOTIFICATION_SOUND` (14),
`CROSSHAIR_SCALES_WITH_DISTANCE` (15), `RENDER_BLOCK_OUTLINE_MODE` (16), `AUTO_OPEN_KEYBOARD` (17),
`RADIAL_MODE_HOLD` (18), `PHYSICAL_KEYBOARD` (19), `PHYSICAL_KEYBOARD_SCALE` (20),
`PHYSICAL_KEYBOARD_THEME` (21), `GUI_APPEAR_OVER_BLOCK` (22), `FSAA` (23), `MIRROR_DISPLAY` (24),
`MIRROR_EYE` (25), `MIXED_REALITY_KEY_COLOR` (26), `MIXED_REALITY_RENDER_HANDS` (27),
`MIXED_REALITY_UNITY_LIKE` (28), `MIXED_REALITY_UNDISTORTED` (29), `MIXED_REALITY_ALPHA_MASK` (30),
`MIXED_REALITY_FOV` (31), `WALK_UP_BLOCKS` (32), `MOVEMENT_MULTIPLIER` (33), `INERTIA_FACTOR` (34),
`SIMULATE_FALLING` (35), `WEAPON_COLLISION` (36), `ALLOW_CRAWLING` (37), `LIMIT_TELEPORT` (38),
`REVERSE_HANDS` (39), `STENCIL_ON` (40), `BCB_ON` (41), `WORLD_SCALE` (42), `WORLD_ROTATION` (43),
`WORLD_ROTATION_INCREMENT` (44), `TOUCH_HOTBAR` (45), `PLAY_MODE_SEATED` (46),
`RENDER_SCALEFACTOR` (47), `MONO_FOV` (48), `HANDHELD_CAMERA_FOV` (49),
`HANDHELD_CAMERA_RENDER_SCALE` (50), `MIXED_REALITY_RENDER_CAMERA_MODEL` (51),
`REALISTIC_JUMP` (52), `REALISTIC_SNEAK` (53), `PHYSICAL_GUI` (54), `REALISTIC_CLIMB` (55),
`REALISTIC_SWIM` (56), `REALISTIC_ROW` (57), `WALK_MULTIPLIER` (58), `FREEMOVE_MODE` (59),
`VEHICLE_ROTATION` (60), `RESET_ORIGIN` (61), `X_SENSITIVITY` (62), `Y_SENSITIVITY` (63),
`KEYHOLE` (64), `FOV_REDUCTION` (65), `FOV_REDUCTION_MIN` (66), `FOV_REDUCTION_OFFSET` (67),
`SEATED_HMD` (68), `SEATED_HUD_XHAIR` (69), `BACKPACK_SWITCH` (70), `ANALOG_MOVEMENT` (71),
`AUTO_SPRINT` (72), `AUTO_SPRINT_THRESHOLD` (73), `BOW_MODE` (74), `TELEPORT_DOWN_LIMIT` (75),
`TELEPORT_UP_LIMIT` (76), `TELEPORT_HORIZ_LIMIT` (77), `ALLOW_STANDING_ORIGIN_OFFSET` (78),
`SEATED_FREE_MOVE` (79), `FORCE_STANDING_FREE_MOVE` (80), `ALLOW_ADVANCED_BINDINGS` (81),
`MENU_WORLD_SELECTION` (82), `HRTF_SELECTION` (83), `RELOAD_EXTERNAL_CAMERA` (84),
`RIGHT_CLICK_DELAY` (85)
```

Special behaviours preserved:

- `WORLD_SCALE` slider `0..=29` maps through the exact Vivecraft table:
  `0.1`, `0.25`, `0.5..=2.0` (0.1 steps), then `3, 4, 6, 8, 10, 12, 16, 20,
  30, 50, 75, 100`; unknown stored values display as slider index `7`.
- `WORLD_ROTATION_INCREMENT` maps slider `-1..=4` to
  `0` (smooth), `10`, `36`, `45`, `90`, `180` degrees.
- `HUD_HIDE` mirrors the deprecated `hideGUI` field; `MONO_FOV` mirrors the
  deprecated `monoFOV` field and is the option whose Java slider hooks read and
  write vanilla `options.fov`.
- `MIXED_REALITY_KEY_COLOR` cycles the seven Vivecraft preset colours
  (black, red, yellow, green, cyan, blue, magenta) via
  `KEY_COLOR_PRESETS` / `next_key_color`.
- `MIRROR_DISPLAY` button cycling skips `MIXED_REALITY`.
- `PHYSICAL_GUI` is forced to `false` by `VrOptions.PHYSICAL_GUI.loadOption`,
  which ignores the stored value; the codec applies this on load (not
  `Minecraft.java.patch`, which is only responsible for the other validation
  rules).

### Enumerations

All option enums keep Vivecraft's exact `SCREAMING_CASE` names for config and
serde, implement `ViveEnum` language keys and cycling, and provide the legacy
numeric converters for the enums that had `convertOption` in Java:

- `InertiaFactor`: `NONE` (factor 100), `NORMAL` (1), `LARGE` (0.25),
  `MASSIVE` (0.0625).
- `BowMode`: `OFF`, `VANILLA`, `ON` (legacy ordinal).
- `RenderPointerElement`: `ALWAYS`, `WITH_HUD`, `NEVER` (legacy ordinal).
- `ChatNotifications`: `NONE`, `HAPTIC`, `SOUND`, `BOTH` (legacy ordinal).
- `MirrorMode`: `OFF`, `CROPPED`, `SINGLE`, `DUAL`, `FIRST_PERSON`,
  `THIRD_PERSON`, `MIXED_REALITY`; legacy codes 10/11/12/16 and `ord - 9`.
- `HudLock`: `WRIST`, `HAND`, `HEAD`; legacy `values()[3 - ord]` for 1..=3.
- `FreeMove`: `CONTROLLER`, `HMD`, `RUN_IN_PLACE`, `ROOM`; legacy 4/5 and
  `ord - 1`.
- `MenuWorld`: `BOTH`, `CUSTOM`, `OFFICIAL`, `NONE` (legacy ordinal).
- `WeaponCollision`: `OFF`, `ON`, `AUTO` (legacy ordinal).
- `RightClickDelay`: `VANILLA`, `SLOW`, `SLOWER`, `SLOWEST` (name only).
- `KeyboardTheme`: `DEFAULT`, `RED`, `GREEN`, `BLUE`, `BLACK`, `GRASS`,
  `BEES`, `AESTHETIC`, `DOSE`, `CUSTOM` (name only).
- `AngleOrder`: `XYZ`, `ZYX`, `YXZ`, `ZXY`, `YZX`, `XZY` (`externalCameraAngleOrder`
  defaults to `XZY`).

## Profiles (`optionsviveprofiles.txt`)

`ProfileStore` mirrors `ProfileManager`:

- JSON fields `selectedProfile` and `Profiles`, each profile containing sets
  such as `Vr`, `Mc`, `Of` and `Controller`.
- `parse_lenient` matches the Java loader (bad JSON resets to a fresh store,
  missing `Default`/`Profiles` are created; a `selectedProfile` name absent
  from `Profiles` is kept as the current name, with an empty profile map, and
  an empty string is kept too -- there is no fallback to `Default`);
  `from_json_str` is the strict typed loader with validation.
- `to_json_string` serialises with Java's `JSONObject.toString(3)` three-space
  indentation and preserves unknown top-level root keys in `extra_root`.
- A missing or empty profile returns an empty map (no `ProfileNotFound`) when
  applying/loading: `load_vr_settings` starts from defaults and
  `load_vr_settings_into` / `apply_profile_to_settings` re-apply only the keys
  present in a partial profile over existing settings.
- Profile operations return `ProfileError` with Vivecraft's wording:
  `set_current_profile`, `create_profile`, `rename_profile` (cannot rename
  `Default`), `duplicate_profile`, `delete_profile` (cannot delete `Default`;
  deleting the selected profile selects `Default`), `profile_list`,
  `profile_exists`.
- `save_vr_settings` preserves unknown keys already in the `Vr` set and leaves
  `Mc`/`Of`/`Controller` untouched; `load_vr_settings` applies the map through
  the same lenient parser as the client.
- `load_controller_defaults` parses all 26 `DEFAULT_BINDINGS` into the current
  profile's `Controller` set, and is a no-op when the selected profile is
  missing or empty like Java's `getCurrentProfile() == null`.
- `parse_legacy_settings` / `decode_config_lines` parse the legacy `key:value`
  text form, splitting on the first colon.

## Server overrides

`ServerOverrides` reproduces the five overridable settings and their network
names: `limitedTeleport`, `teleportLimitUp`, `teleportLimitDown`,
`teleportLimitHoriz` and `worldScale`. `apply_entry` accepts the
`SETTING_OVERRIDE` key/value pairs, including `.min` and `.max` for the four
Java float options (`worldScale` and the three teleport limits, whose stored
values are integers); unknown names/sub-keys are ignored, malformed values
return `ServerOverrideError`, and min/max on the non-float `limitedTeleport` is
rejected like Java's `checkFloat`. `apply_entries`/`apply_packet` process a
whole packet with Java's per-pair try/catch semantics, collecting errors and
continuing with later overrides. Effective getters return the server value or
fall back to the local setting; `worldScale` clamps with float bounds (default
minimum `Float.MIN_VALUE` = `f32::from_bits(1)`) and the teleport limits clamp
with `(int)`-cast bounds (`(int)Float.MIN_VALUE == 0`,
`(int)Float.MAX_VALUE == i32::MAX` by default); `reset_all` clears every
override and bound on disconnect.

## External camera (`ExternalCamera.cfg`)

`ExternalCameraConfig::parse_cfg` reads `x`, `y`, `z`, `rx`, `ry`, `rz` and
`fov` (default `40`), ignoring unknown keys; malformed known keys or non-finite
values return `ExternalCameraError`. This is a deliberate hardening over Java's
raw split/no-trim/non-finite-tolerant `loadExternalCameraConfig`: whitespace is
trimmed, a known key without `=` errors, and non-finite values are rejected.
`apply_to` sets both the fixed and moving
camera offsets, converts Euler degrees with the quaternion of
`settings.external_camera_angle_order` into both camera quaternions, and sets
`mixedRealityFov`. `to_cfg_string` serialises the file back.

## Teleport styles

`MovementStyle::from_preset` / `from_name` reproduces the five VRMovementStyle
presets (`Arc` default, `Minimal`, `Beam`, `Tunnel`, `Grapple`) with the
Vivecraft beam geometry, texture path, scroll speeds, sparkles and sound
volumes/names assigned by each `setStyle` branch.

## Validation and sanitizing

`VrSettings::sanitize()` clamps values to the ranges declared by `VrOptions`
and consuming code, replaces non-finite floats with their defaults, wraps
`worldRotation` into `[0, 360)`, restricts `worldRotationIncrement` to
`0/10/36/45/90/180`, normalizes invalid quaternions to identity, makes
`smoothRunTickCount` positive and odd (even values increment, default 20 -> 21),
clamps teleport limits and hardware detection,
replaces empty provider/keyboard/notification strings with defaults, promotes
`badStereoProviderPluginID`, and force-disables `physicalGuiEnabled` (the
codec already ignores its stored value and forces it to `false` like
`VrOptions.PHYSICAL_GUI.loadOption`).
`validate()` returns the list of changes sanitizing would make, and
`sanitize()` is idempotent.

The legacy `key:value` parser reports unknown keys and malformed values in
`LoadReport` instead of failing the whole load; malformed values keep their
previous value (Vivecraft's "Skipping bad VR option" behaviour), booleans follow
Java's `value.equals("true")` rule, and unknown keys can be re-saved alongside
the known ones by `write_into_config_map`. Split-array keys are recognised only
with the exact canonical suffix (`QUICKCOMMAND_0..11`, `RADIAL_0..7`,
`RADIALALT_0..7`); non-canonical (`_01`, `_+1`) or out-of-range indices are
reported as unknown and preserved, like Java's exact `fieldConfigMap` lookup.
Floats/doubles are serialised with Java `Float.toString`/`Double.toString`
notation (`NaN`, `Infinity`, `-Infinity`, decimal for `1e-3 <= |x| < 1e7`,
`d.dddE±n` otherwise). CSV vectors/colors use Java `split(",")` semantics:
trailing empty fields are discarded and fields after the third are ignored.

## Option operations, defaults and calibration

- `VrSettings::load_defaults` / `reset_settings` restore `VrSettings::default()`
  (the crate has no mutable defaults JSON snapshot).
- `VrOption::set_option_value`, `set_option_float_value`, `on_option_change`
  and `display_string` provide the pure option mutation/formatting logic
  (boolean toggles, enum cycling, mirror/key-color cycles, world-scale and
  rotation-increment transforms, and resetting `worldRotation` to `0` when the
  increment changes). `HUD_HIDE` toggles the persisted `hide_gui` mirror and
  `MONO_FOV` updates the `mono_fov` mirror; the game layer forwards them to
  vanilla `options.hideGui`/`options.fov`.
- `AutoCalibration::calibrate_manual` stores the average HMD pivot height and
  returns the rounded height percentage; `VrSettings::player_height` mirrors
  `getPlayerHeight`.
- `parse_keyboard_theme` reads `keyboardtheme.txt` (`id=r,g,b`, `#` comments,
  malformed lines skipped) into key-id RGB colors.

Runtime-only PCVR/side-effect hooks are intentionally not modelled here:
OpenVR/SteamVR provider and input actions, mirror/mixed-reality framebuffer
reinitialisation, room recentering on world scale, HRTF sound-engine reload,
physical keyboard rendering/scale application, and actual vanilla option
save/load. This crate stays deterministic and dependency-free; callers apply
those runtime hooks through the option metadata/hooks exposed here.

## Build and test

```sh
export PATH="$HOME/.cargo/bin:$PATH" CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup"
export CARGO_TARGET_DIR=/tmp/opencode/tvvc-target
cargo test -p vr-vivecraft-options
cargo clippy -p vr-vivecraft-options --all-targets -- -D warnings
cargo fmt -p vr-vivecraft-options -- --check
cargo check -p vr-vivecraft-options --target aarch64-linux-android
```
