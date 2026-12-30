//! Persistent VR configuration (`vr.json`) and its validation.
//!
//! Loading is total for callers: a missing file yields the defaults, malformed JSON or an
//! I/O failure returns [`ConfigError`], and no parsing path panics. Values read from disk
//! are clamped into their supported ranges by [`VrConfig::sanitize`].

use std::fs;
use std::path::Path;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::comfort::{
    AUTO_CALIBRATION_WINDOW_S, ComfortMode, FOV_REDUCTION_OFFSET_DEFAULT, SEATED_EYE_HEIGHT,
    WalkInPlaceConfig, WalkInPlaceDetector, average_height_in_window, calibrated_eye_height,
    calibrated_player_height, fov_reduction_with, vignette_intensity,
};
use crate::input::{ActionBindings, GameAction, InputConfig};
use crate::locomotion::{
    LocomotionConfig, TELEPORT_LIMIT_DOWN_DEFAULT, TELEPORT_LIMIT_HORIZ_DEFAULT,
    TELEPORT_LIMIT_UP_DEFAULT, TeleportDestination, TeleportError, TeleportHit, plan_teleport,
};
use crate::math::EYE_HEIGHT;

/// Inclusive limit for stored per-mode floor calibration offsets.
const FLOOR_HEIGHT_OFFSET_MIN: f32 = -2.0;
const FLOOR_HEIGHT_OFFSET_MAX: f32 = 2.0;

/// Default snap-turn threshold (`MCVR.java:1066`: `Math.abs(axis) > 0.5` on the raw axis).
pub const SNAP_TURN_THRESHOLD_DEFAULT: f32 = 0.5;
/// Vivecraft `worldRotationIncrement` default (`VRSettings.java:172`).
pub const SNAP_TURN_DEGREES_DEFAULT: f32 = 45.0;
/// `WORLD_ROTATION_INCREMENT` choices: 10, 36, 45, 90, 180 degrees; `0` selects smooth turn.
pub const TURN_INCREMENT_OPTIONS: [f32; 5] = [10.0, 36.0, 45.0, 90.0, 180.0];
/// Smooth rotation per 20 Hz tick at full stick deflection (`10 * axis`, `MCVR.java:1052`).
pub const SMOOTH_TURN_DEGREES_PER_TICK: f32 = 10.0;
/// Smooth rotation speed in degrees per second (`10 * 20 Hz`).
pub const SMOOTH_TURN_DEGREES_PER_SECOND: f32 = SMOOTH_TURN_DEGREES_PER_TICK * 20.0;
/// Default arc teleport distance cap in blocks.
pub const TELEPORT_MAX_DISTANCE_DEFAULT: f32 = 20.0;

/// Comfort options, matching the fields of the comfort helpers.
///
/// Defaults follow Vivecraft 1.17 (`VRSettings.java`) where noted; Quest-specific comfort
/// additions (vignette and its strength, snap release hysteresis, separate smooth toggle)
/// remain configurable fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComfortConfig {
    /// Snap-turn step in degrees. Vivecraft's `worldRotationIncrement` default is `45`;
    /// configured presets are 10/36/45/90/180, and `0` selects smooth turn.
    pub snap_turn_degrees: f32,
    /// Raw stick axis magnitude strictly above which a snap turn fires (`> 0.5` in Vivecraft
    /// `MCVR.java:1066`). Read the raw axis with [`crate::input::raw_look_axes`] (or
    /// [`crate::input::InputConfig::raw_look_axes`]) instead of the deadzoned `look_axes`.
    pub snap_turn_threshold: f32,
    /// Stick magnitude at or below which the snap detector re-arms (Quest hysteresis field).
    pub snap_turn_release: f32,
    /// Use smooth turn instead of snap turn on the right stick (Vivecraft uses increment `0`).
    pub smooth_turn: bool,
    /// Smooth-turn speed in degrees per second (default 200 = 10°/tick at 20 Hz).
    pub smooth_turn_speed_deg_s: f32,
    /// Draw the comfort vignette while turning artificially (Quest comfort overlay).
    pub vignette: bool,
    /// Maximum vignette strength (0..=1).
    pub vignette_strength: f32,
    /// Y button teleports to the aimed block surface (on by default).
    pub teleport: bool,
    /// Standing-mode calibration offset added to the tracked eye height, in blocks/metres.
    pub floor_height_offset: f32,
    /// Seated-mode calibration offset added to the tracked eye height, in blocks/metres.
    pub seated_floor_height_offset: f32,
    /// Full 3D origin offset from Reset Origin (`MCVR.resetPosition`): recentered X/Z and
    /// vertical offset to reach the vanilla eye height `1.62`. Kept in sync with the active
    /// mode's floor-height offset.
    pub origin_offset: Vec3,
    /// Standing roomscale or seated/desktop-style setup.
    pub mode: ComfortMode,
    /// Allow standing origin offset/reset (`VRSettings.allowStandingOriginOffset`, default
    /// `false`). Seated mode always applies origin offset like Vivecraft.
    pub allow_origin_offset: bool,
    /// Target eye height for standing mode calibration, in blocks/metres.
    pub standing_eye_height: f32,
    /// Seated player-height default (`AutoCalibration.defaultHeight`, 1.52 m).
    pub seated_eye_height: f32,
    /// Manual height calibration (`AutoCalibration.calibrateManual`, average over 0.5 s).
    /// When `None`, `AutoCalibration.getPlayerHeight` reports 1.52.
    pub manual_calibration: Option<f32>,
    /// Shrink the FOV dynamically while moving artificially (`VRSettings.useFOVReduction`,
    /// Vivecraft default `false`).
    pub fov_reduction: bool,
    /// Maximum fraction of the FOV removed at full speed (`0..=0.75`).
    pub fov_reduction_strength: f32,
    /// Speed at which FOV reduction saturates, in blocks/s.
    pub fov_reduction_full_speed: f32,
    /// Per-eye circular mask offset (`VRSettings.fovRedutioncOffset`, default `0.1`).
    pub fov_reduction_offset: f32,
    /// Maximum arc teleport distance, in blocks.
    pub teleport_max_distance: f32,
    /// Finite survival teleport limits (`VRSettings.vrLimitedSurvivalTeleport`, default `true`):
    /// adds exhaustion, spends energy (with miss time and arc aiming) and enforces the
    /// up/down/horizontal limits when not flying.
    pub limited_survival_teleport: bool,
    /// Survival teleport up limit in blocks (`VRSettings.vrTeleportUpLimit`, default `1`,
    /// `0` = off).
    pub teleport_limit_up: i32,
    /// Survival teleport down limit in blocks (`VRSettings.vrTeleportDownLimit`, default `4`,
    /// `0` = off).
    pub teleport_limit_down: i32,
    /// Survival teleport horizontal limit in blocks (`VRSettings.vrTeleportHorizLimit`, default
    /// `16`, `0` = off).
    pub teleport_limit_horiz: i32,
    /// Roomscale/tracker falling simulation (`VRSettings.simulateFalling`, default `true`).
    ///
    /// Only affects roomscale movement and roomscale trackers (physical jump/sneak/climb),
    /// as in Vivecraft's `getFreeMove() || simulateFalling` guard. Teleport arcs are always
    /// ballistic and ignore this flag.
    pub simulate_falling: bool,
    /// Walk-in-place head-bob detector tuning (Quest/desktop fallback; Vivecraft uses the
    /// controller-swing `RunInPlaceTracker`).
    pub walk_in_place: WalkInPlaceConfig,
}

impl Default for ComfortConfig {
    fn default() -> Self {
        Self {
            snap_turn_degrees: SNAP_TURN_DEGREES_DEFAULT,
            snap_turn_threshold: SNAP_TURN_THRESHOLD_DEFAULT,
            snap_turn_release: 0.25,
            smooth_turn: false,
            smooth_turn_speed_deg_s: SMOOTH_TURN_DEGREES_PER_SECOND,
            vignette: true,
            vignette_strength: 0.75,
            teleport: true,
            floor_height_offset: 0.0,
            seated_floor_height_offset: 0.0,
            origin_offset: Vec3::ZERO,
            mode: ComfortMode::Standing,
            allow_origin_offset: false,
            standing_eye_height: EYE_HEIGHT,
            seated_eye_height: SEATED_EYE_HEIGHT,
            manual_calibration: None,
            fov_reduction: false,
            fov_reduction_strength: 0.25,
            fov_reduction_full_speed: 5.612,
            fov_reduction_offset: FOV_REDUCTION_OFFSET_DEFAULT,
            teleport_max_distance: TELEPORT_MAX_DISTANCE_DEFAULT,
            limited_survival_teleport: true,
            teleport_limit_up: TELEPORT_LIMIT_UP_DEFAULT,
            teleport_limit_down: TELEPORT_LIMIT_DOWN_DEFAULT,
            teleport_limit_horiz: TELEPORT_LIMIT_HORIZ_DEFAULT,
            simulate_falling: true,
            walk_in_place: WalkInPlaceConfig::default(),
        }
    }
}

impl ComfortConfig {
    pub fn sanitize(&mut self) {
        // Vivecraft's rotation-increment slider offers 0 (smooth) and 10/36/45/90/180.
        if !self.snap_turn_degrees.is_finite() {
            self.snap_turn_degrees = SNAP_TURN_DEGREES_DEFAULT;
        } else if self.snap_turn_degrees <= 0.0 {
            self.smooth_turn = true;
            self.snap_turn_degrees = SNAP_TURN_DEGREES_DEFAULT;
        } else {
            self.snap_turn_degrees = self.snap_turn_degrees.clamp(5.0, 180.0);
        }
        self.snap_turn_threshold = sanitize_range(
            self.snap_turn_threshold,
            SNAP_TURN_THRESHOLD_DEFAULT,
            0.1,
            1.0,
        );
        self.snap_turn_release = sanitize_range(
            self.snap_turn_release,
            0.25,
            0.0,
            (self.snap_turn_threshold - 0.05).max(0.0),
        );
        self.smooth_turn_speed_deg_s = sanitize_range(
            self.smooth_turn_speed_deg_s,
            SMOOTH_TURN_DEGREES_PER_SECOND,
            10.0,
            720.0,
        );
        self.vignette_strength = sanitize_range(self.vignette_strength, 0.75, 0.0, 1.0);
        self.floor_height_offset = sanitize_range(
            self.floor_height_offset,
            0.0,
            FLOOR_HEIGHT_OFFSET_MIN,
            FLOOR_HEIGHT_OFFSET_MAX,
        );
        self.seated_floor_height_offset = sanitize_range(
            self.seated_floor_height_offset,
            0.0,
            FLOOR_HEIGHT_OFFSET_MIN,
            FLOOR_HEIGHT_OFFSET_MAX,
        );
        if !self.origin_offset.is_finite() {
            self.origin_offset = Vec3::ZERO;
        }
        self.standing_eye_height = sanitize_range(self.standing_eye_height, EYE_HEIGHT, 1.0, 2.5);
        self.seated_eye_height =
            sanitize_range(self.seated_eye_height, SEATED_EYE_HEIGHT, 0.5, 2.5);
        self.manual_calibration = match self.manual_calibration {
            Some(height) if height.is_finite() && height > 0.0 => Some(height.clamp(0.5, 2.5)),
            _ => None,
        };
        self.fov_reduction_strength = sanitize_range(self.fov_reduction_strength, 0.25, 0.0, 0.75);
        self.fov_reduction_full_speed =
            sanitize_range(self.fov_reduction_full_speed, 5.612, 0.5, 20.0);
        self.fov_reduction_offset = sanitize_range(
            self.fov_reduction_offset,
            FOV_REDUCTION_OFFSET_DEFAULT,
            0.0,
            0.3,
        );
        self.teleport_max_distance = sanitize_range(
            self.teleport_max_distance,
            TELEPORT_MAX_DISTANCE_DEFAULT,
            1.0,
            64.0,
        );
        self.teleport_limit_up = self.teleport_limit_up.clamp(0, 4);
        self.teleport_limit_down = self.teleport_limit_down.clamp(0, 16);
        self.teleport_limit_horiz = self.teleport_limit_horiz.clamp(0, 32);
        self.walk_in_place.sanitize();
    }

    /// Comfort vignette strength for a turn rate, honoring `vignette`/`vignette_strength`.
    pub fn vignette_for_turn(&self, turn_rate_dps: f32) -> f32 {
        vignette_intensity(turn_rate_dps, self.vignette, self.vignette_strength)
    }

    /// Applies the configured FOV reduction to a base FOV angle in degrees.
    pub fn fov_angle(&self, base_angle_deg: f32, speed: f32, moving: bool) -> f32 {
        if !base_angle_deg.is_finite() || base_angle_deg <= 0.0 {
            return 0.0;
        }
        if !self.fov_reduction {
            return base_angle_deg;
        }
        fov_reduction_with(
            base_angle_deg,
            speed,
            moving,
            self.fov_reduction_strength,
            self.fov_reduction_full_speed,
        )
    }

    /// Target eye height for the active [`ComfortMode`].
    ///
    /// Note: Reset Origin always targets the vanilla eye height `1.62` like
    /// `MCVR.resetPosition`; this accessor returns the configurable Quest targets.
    pub fn target_eye_height(&self) -> f32 {
        match self.mode {
            ComfortMode::Standing => self.standing_eye_height,
            ComfortMode::Seated => self.seated_eye_height,
        }
    }

    /// Whether origin offset/reset is active in the current mode.
    ///
    /// Vivecraft always applies `originOffset` when seated and requires
    /// `allowStandingOriginOffset` (default `false`) when standing.
    pub fn origin_offset_applied(&self) -> bool {
        self.mode.is_seated() || self.allow_origin_offset
    }

    /// Calibrated in-game eye height for a measured tracked eye height.
    ///
    /// Standing mode uses `floor_height_offset` (only when `allow_origin_offset` is on);
    /// seated mode uses `seated_floor_height_offset` (always active), so calibrating one mode
    /// does not leak into the other and standing offsets respect `allowStandingOriginOffset`.
    pub fn calibrated_eye_height(&self, measured_eye_height: f32) -> f32 {
        let offset = if self.origin_offset_applied() {
            match self.mode {
                ComfortMode::Standing => self.floor_height_offset,
                ComfortMode::Seated => self.seated_floor_height_offset,
            }
        } else {
            0.0
        };
        calibrated_eye_height(measured_eye_height, offset)
    }

    /// Resets the origin height so a measured tracked eye height reaches the vanilla eye
    /// height `1.62` (`MCVR.resetPosition`), storing the offset in `floor_height_offset`
    /// (standing) or `seated_floor_height_offset` (seated) and in `origin_offset`.
    ///
    /// Returns the new vertical offset, or `None` when origin offset is not active
    /// (`allow_origin_offset` off while standing), the measurement is invalid, or the offset
    /// lies outside `-2..=2`. Seated mode always allows Reset Origin like Vivecraft.
    pub fn reset_origin(&mut self, measured_eye_height: f32) -> Option<f32> {
        if !measured_eye_height.is_finite() {
            return None;
        }
        self.reset_origin_position(Vec3::new(0.0, measured_eye_height, 0.0))
            .map(|offset| offset.y)
    }

    /// 3D Reset Origin matching `MCVR.resetPosition` (`MCVR.java:488-495`).
    ///
    /// Recenters the room origin on the tracked eye horizontally (offset X/Z cancel the
    /// measured eye X/Z) and offsets Y so the eye reaches vanilla height `1.62`. Stores the
    /// full offset in `origin_offset` and syncs the active mode's floor-height offset.
    pub fn reset_origin_position(&mut self, measured_eye_position: Vec3) -> Option<Vec3> {
        if !self.origin_offset_applied() || !measured_eye_position.is_finite() {
            return None;
        }
        let offset = Vec3::new(
            -measured_eye_position.x,
            EYE_HEIGHT - measured_eye_position.y,
            -measured_eye_position.z,
        );
        if !offset.is_finite()
            || !(FLOOR_HEIGHT_OFFSET_MIN..=FLOOR_HEIGHT_OFFSET_MAX).contains(&offset.y)
        {
            return None;
        }
        if (measured_eye_position.y + offset.y - EYE_HEIGHT).abs() > 1e-4 {
            return None;
        }
        self.origin_offset = offset;
        match self.mode {
            ComfortMode::Standing => self.floor_height_offset = offset.y,
            ComfortMode::Seated => self.seated_floor_height_offset = offset.y,
        }
        Some(offset)
    }

    /// Performs `AutoCalibration.calibrateManual`: averages head heights over the last
    /// `0.5 s` and stores the result as `manual_calibration`.
    pub fn calibrate_manual_height(&mut self, samples: &[(f32, f32)], now_s: f32) -> Option<f32> {
        let height = average_height_in_window(samples, now_s, AUTO_CALIBRATION_WINDOW_S)?;
        self.manual_calibration = Some(height);
        Some(height)
    }

    /// Player height for physical sneak/jump thresholds (`AutoCalibration.getPlayerHeight`):
    /// 1.52 in seated mode or without a manual calibration, otherwise the manual height.
    pub fn player_height(&self) -> f32 {
        calibrated_player_height(self.mode.is_seated(), self.manual_calibration)
    }

    /// Whether roomscale falling/tracker behaviour is enabled for the given free-move state.
    ///
    /// Matches Vivecraft's `!seated && (getFreeMove() || simulateFalling)` guard used by
    /// physical jump/sneak/climb trackers. Teleport arcs do not consult `simulate_falling`.
    pub fn roomscale_falling_active(&self, free_move: bool) -> bool {
        !self.mode.is_seated() && (free_move || self.simulate_falling)
    }

    /// Checks Vivecraft's survival teleport limits (`TeleportTracker.java:322-341`).
    ///
    /// `from` is the player's current position and `to` the candidate destination. Sneaking
    /// always forbids teleporting downward by more than `0.2` (even while flying or with
    /// limited survival off), matching the unconditional `if (isShiftKeyDown && d0 > 0.2)`
    /// check. The directional limits apply only when not flying and
    /// `limited_survival_teleport` is on; a limit of `0` is off. Each directional limit
    /// allows a `0.2` tolerance (up/down/horizontal multiplied by the jump/speed factors).
    pub fn teleport_within_limits(
        &self,
        from: Vec3,
        to: Vec3,
        may_fly: bool,
        sneaking: bool,
        jump_factor: f32,
        speed_factor: f32,
    ) -> bool {
        if !from.is_finite() || !to.is_finite() {
            return false;
        }
        let delta = from - to;
        let dy = delta.y;
        if sneaking && dy > 0.2 {
            return false;
        }
        if may_fly || !self.limited_survival_teleport {
            return true;
        }
        let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
        let jump_factor = if jump_factor.is_finite() && jump_factor > 0.0 {
            jump_factor
        } else {
            1.0
        };
        let speed_factor = if speed_factor.is_finite() && speed_factor > 0.0 {
            speed_factor
        } else {
            1.0
        };
        if self.teleport_limit_down > 0 && dy > self.teleport_limit_down as f32 + 0.2 {
            return false;
        }
        if self.teleport_limit_up > 0 && -dy > self.teleport_limit_up as f32 * jump_factor + 0.2 {
            return false;
        }
        if self.teleport_limit_horiz > 0
            && horizontal > self.teleport_limit_horiz as f32 * speed_factor + 0.2
        {
            return false;
        }
        true
    }

    /// Creates a walk-in-place detector configured from this profile.
    pub fn walk_in_place_detector(&self) -> WalkInPlaceDetector {
        WalkInPlaceDetector::new(self.walk_in_place)
    }

    /// Traces a teleport arc under this profile's `teleport`, distance and energy settings.
    ///
    /// Returns [`TeleportError::Disabled`] when `teleport` is off. Teleport is always the
    /// Vivecraft ballistic arc resolved by [`plan_teleport`], independent of
    /// `simulate_falling` (which only affects roomscale movement/trackers). The arc is cut
    /// when `teleport_energy` is insufficient and a missing collision returns
    /// [`TeleportError::NoSurface`].
    pub fn teleport_plan<F>(
        &self,
        origin: Vec3,
        direction: Vec3,
        teleport_energy: f32,
        collide: F,
    ) -> Result<TeleportDestination, TeleportError>
    where
        F: FnMut(Vec3, Vec3) -> Option<TeleportHit>,
    {
        if !self.teleport {
            return Err(TeleportError::Disabled);
        }
        plan_teleport(
            origin,
            direction,
            self.teleport_max_distance,
            teleport_energy,
            collide,
        )
    }
}

/// Where the gameplay HUD (hotbar, health, hunger, XP) is displayed in VR.
///
/// Vivecraft's standing default is `Wrist` (the inner left forearm); seated mode uses `Head`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudLockMode {
    /// Attached to the off hand / left forearm (Vivecraft's Wrist HUD).
    #[default]
    Wrist,
    /// Fixed in front of the view.
    Head,
}

/// How the VR player arm models are anchored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArmMode {
    /// Free forearms attached to and following only the controllers (default).
    #[default]
    Forearm,
    /// Full arms oriented from the player's shoulder to the tracked controller.
    Shoulder,
}

/// Where an open menu/inventory interface sits in VR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiMode {
    /// Attached to the tracked left forearm/hand.
    Forearm,
    /// Floating upright in front of the player where the screen was opened; stays fixed as
    /// the head moves.
    Fixed,
    /// Floating in front of the player and following the head every frame (default): the
    /// panel is always square to the view, never tilted or skewed.
    #[default]
    Head,
}

/// The complete persistent VR configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrConfig {
    /// Arm rendering mode: free controller forearms (default) or shoulder-anchored arms.
    pub arm_mode: ArmMode,
    /// Menu/inventory placement: head-following aligned panel (default), upright fixed
    /// floating panel, or left forearm.
    pub ui_mode: UiMode,
    /// Draw the player's own body model in first-person VR (head and arms are left out).
    /// Off by default: the body is hidden until the player asks for it.
    pub show_body: bool,
    /// Per-eye render target scale relative to the OpenXR runtime's recommended resolution,
    /// `0.5..=1.5` (default `1.0`, native; above `1.0` supersamples to reduce aliasing).
    pub eye_resolution_scale: f32,
    /// Headset refresh rate in Hz (default `90`); choices include 72, 80, 90, 120, 144,
    /// 180, 200 and 207 Hz on Horizon OS 2.7+ Quest 3.
    pub refresh_hz: u32,
    /// Whether the player explicitly chose the refresh rate in settings (an older saved
    /// profile without this flag migrates its old 72 Hz default to 90 Hz once).
    pub refresh_hz_chosen: bool,
    /// World size in world blocks per physical stage metre (`VRSettings.worldScale`),
    /// `0.1..=20.0` (default `1.0`).
    pub world_scale: f32,
    /// Gameplay HUD placement: `wrist` (default, standing) or `head`.
    pub hud_lock: HudLockMode,
    /// Chunk render distance for VR, `2..=32` (default `6`).
    pub render_distance_chunks: u32,
    pub comfort: ComfortConfig,
    /// Foveation level, `0..=3` (default `0`, off).
    pub foveation_level: u8,
    pub input: InputConfig,
    /// Locomotion speeds, acceleration and auto-sprint tuning.
    pub locomotion: LocomotionConfig,
    /// Display mode: `"vr"` (default), `"flat"` or `"2d"`; unknown or empty values sanitize
    /// to `"vr"`.
    pub display_mode: String,
    /// Revision of the defaults this profile was migrated to. Missing in profiles written
    /// before the aligned-UI/controller-default update, which `load_config` migrates once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaults_revision: Option<u32>,
}

/// Current VR defaults revision (see [`VrConfig::migrate_legacy_defaults`]).
pub const VR_DEFAULTS_REVISION: u32 = 3;

/// Refresh rates offered in VR settings. Quest 3 on Horizon OS 2.7+ also offers extended
/// rates (144/180/200/207 Hz) through the standard OpenXR display-refresh-rate extension;
/// unsupported rates fall back to 90 then 72 at runtime.
pub const REFRESH_RATE_CHOICES: [u32; 8] = [72, 80, 90, 120, 144, 180, 200, 207];

impl Default for VrConfig {
    fn default() -> Self {
        Self {
            arm_mode: ArmMode::Forearm,
            ui_mode: UiMode::default(),
            show_body: false,
            eye_resolution_scale: 1.0,
            refresh_hz: 90,
            refresh_hz_chosen: false,
            world_scale: 1.0,
            hud_lock: HudLockMode::Wrist,
            render_distance_chunks: 6,
            comfort: ComfortConfig::default(),
            foveation_level: 0,
            input: InputConfig::default(),
            locomotion: LocomotionConfig::default(),
            display_mode: "vr".to_string(),
            defaults_revision: None,
        }
    }
}

impl VrConfig {
    /// Update a profile written with the old defaults to the new defaults: head-following
    /// aligned menus, hidden body, Y teleport, and the requested controller layout. Values
    /// the player chose before are not preserved here because an old file cannot tell an
    /// old default from the same value chosen explicitly; they can change them again.
    pub fn migrate_legacy_defaults(&mut self) {
        let revision = self.defaults_revision.unwrap_or(0);
        if revision >= VR_DEFAULTS_REVISION {
            return;
        }
        let old = ActionBindings {
            left_stick: Some(GameAction::Move),
            right_stick: Some(GameAction::Turn),
            right_trigger: Some(GameAction::Attack),
            left_trigger: Some(GameAction::Teleport),
            right_grip: Some(GameAction::HotbarNext),
            left_grip: Some(GameAction::HotbarPrev),
            a: Some(GameAction::Use),
            b: Some(GameAction::Radial),
            x: Some(GameAction::Inventory),
            y: Some(GameAction::Pause),
            menu: Some(GameAction::Pause),
            oculus: Some(GameAction::Back),
            right_stick_click: Some(GameAction::Sneak),
            left_stick_click: Some(GameAction::Jump),
            both_stick_clicks: Some(GameAction::Radial),
        };
        if revision < 2 && self.input.bindings == old {
            self.input.bindings = ActionBindings::default();
        }
        // Revision 3: head-following menus always default back to Head, body hidden, Y
        // teleport, and Player Height no longer carries the old manual override.
        self.ui_mode = UiMode::Head;
        self.show_body = false;
        self.comfort.teleport = true;
        self.comfort.manual_calibration = None;
        self.defaults_revision = Some(VR_DEFAULTS_REVISION);
        self.sanitize();
    }

    /// Clamps every numeric field into its supported range and repairs non-finite values.
    pub fn sanitize(&mut self) {
        self.eye_resolution_scale = sanitize_range(self.eye_resolution_scale, 1.0, 0.5, 1.5);
        // Old profiles saved the old 72 Hz default before this flag existed: raise that
        // default to 90 Hz unless the player picked a rate explicitly. Explicit choices
        // keep any integer rate from 30..=240 Hz (Quest 3's extended rates reach 207 Hz;
        // the OpenXR request picks the closest offered rate / falls back).
        self.refresh_hz = if !self.refresh_hz_chosen {
            90
        } else {
            self.refresh_hz.clamp(30, 240)
        };
        self.world_scale = sanitize_range(self.world_scale, 1.0, 0.1, 20.0);
        self.render_distance_chunks = self.render_distance_chunks.clamp(2, 32);
        self.comfort.sanitize();
        self.foveation_level = self.foveation_level.min(3);
        self.input.sanitize();
        self.locomotion.sanitize();
        let mode = self.display_mode.trim().to_ascii_lowercase();
        self.display_mode = match mode.as_str() {
            "vr" => "vr".to_string(),
            "flat" => "flat".to_string(),
            "2d" => "2d".to_string(),
            _ => "vr".to_string(),
        };
    }

    /// Parses JSON, filling missing fields from the defaults and sanitizing the result.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut config: Self = serde_json::from_str(text)?;
        config.sanitize();
        Ok(config)
    }

    /// Pretty-prints the configuration as JSON.
    pub fn to_json_pretty(&self) -> Result<String, ConfigError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Loads and sanitizes `path`, returning the defaults when the file does not exist.
    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    /// Writes pretty JSON to `path`, creating its parent directories when needed.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let json = self.to_json_pretty()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        fs::write(path, json).map_err(|source| ConfigError::Io {
            path: path.display().to_string(),
            source,
        })
    }
}

fn sanitize_range(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// Errors from loading, parsing or saving [`VrConfig`].
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to access config file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid config JSON: {0}")]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        path.push(format!(
            "horizon-xr-{}-{}-{}",
            std::process::id(),
            name,
            stamp
        ));
        path.push("vr.json");
        path
    }

    #[test]
    fn defaults_match_the_vr_profile() {
        let config = VrConfig::default();
        assert_eq!(config.arm_mode, ArmMode::Forearm);
        assert_eq!(config.ui_mode, UiMode::Head);
        assert!(!config.show_body);
        assert_eq!(config.eye_resolution_scale, 1.0);
        assert_eq!(config.refresh_hz, 90);
        assert_eq!(config.world_scale, 1.0);
        assert_eq!(config.hud_lock, HudLockMode::Wrist);
        assert_eq!(config.render_distance_chunks, 6);
        assert_eq!(config.foveation_level, 0);
        assert_eq!(config.display_mode, "vr");
        let comfort = &config.comfort;
        // Vivecraft 1.17 defaults: worldRotationIncrement=45, snap threshold 0.5 on raw axis,
        // smooth=10*axis per 20 Hz tick (200 deg/s), FOV reduction off, offset 0.1,
        // allowStandingOriginOffset=false, survival teleport limits 1/4/16.
        assert_eq!(comfort.snap_turn_degrees, 45.0);
        assert_eq!(comfort.snap_turn_threshold, 0.5);
        assert_eq!(comfort.snap_turn_release, 0.25);
        assert!(!comfort.smooth_turn);
        assert_eq!(comfort.smooth_turn_speed_deg_s, 200.0);
        assert_eq!(SMOOTH_TURN_DEGREES_PER_TICK, 10.0);
        assert_eq!(TURN_INCREMENT_OPTIONS, [10.0, 36.0, 45.0, 90.0, 180.0]);
        assert!(comfort.vignette);
        assert_eq!(comfort.vignette_strength, 0.75);
        assert!(comfort.teleport);
        assert_eq!(comfort.floor_height_offset, 0.0);
        assert_eq!(comfort.seated_floor_height_offset, 0.0);
        assert_eq!(comfort.origin_offset, Vec3::ZERO);
        assert_eq!(comfort.mode, ComfortMode::Standing);
        assert!(!comfort.allow_origin_offset);
        assert!(!comfort.origin_offset_applied());
        assert_eq!(comfort.standing_eye_height, 1.62);
        assert_eq!(comfort.seated_eye_height, 1.52);
        assert_eq!(comfort.manual_calibration, None);
        assert_eq!(comfort.player_height(), 1.52);
        assert!(!comfort.fov_reduction);
        assert_eq!(comfort.fov_reduction_strength, 0.25);
        assert_eq!(comfort.fov_reduction_full_speed, 5.612);
        assert_eq!(comfort.fov_reduction_offset, 0.1);
        assert_eq!(comfort.teleport_max_distance, 20.0);
        assert!(comfort.limited_survival_teleport);
        assert_eq!(comfort.teleport_limit_up, 1);
        assert_eq!(comfort.teleport_limit_down, 4);
        assert_eq!(comfort.teleport_limit_horiz, 16);
        assert!(comfort.simulate_falling);
        assert_eq!(comfort.walk_in_place, WalkInPlaceConfig::default());
        assert_eq!(config.input, InputConfig::default());
        assert_eq!(config.input.deadzone, 0.05);
        assert_eq!(config.locomotion, LocomotionConfig::default());
        assert_eq!(
            config.locomotion.free_move_mode,
            crate::locomotion::FreeMoveMode::Controller
        );
        assert!(config.locomotion.analog_movement);
    }

    #[test]
    fn legacy_defaults_migrate_to_aligned_head_ui_and_new_controls() {
        let mut legacy = VrConfig {
            ui_mode: UiMode::Forearm,
            show_body: true,
            defaults_revision: None,
            ..VrConfig::default()
        };
        legacy.comfort.teleport = false;
        legacy.input.bindings = ActionBindings {
            left_stick: Some(GameAction::Move),
            right_stick: Some(GameAction::Turn),
            right_trigger: Some(GameAction::Attack),
            left_trigger: Some(GameAction::Teleport),
            right_grip: Some(GameAction::HotbarNext),
            left_grip: Some(GameAction::HotbarPrev),
            a: Some(GameAction::Use),
            b: Some(GameAction::Radial),
            x: Some(GameAction::Inventory),
            y: Some(GameAction::Pause),
            menu: Some(GameAction::Pause),
            oculus: Some(GameAction::Back),
            right_stick_click: Some(GameAction::Sneak),
            left_stick_click: Some(GameAction::Jump),
            both_stick_clicks: Some(GameAction::Radial),
        };
        legacy.migrate_legacy_defaults();
        assert_eq!(legacy.ui_mode, UiMode::Head);
        assert!(!legacy.show_body);
        assert!(legacy.comfort.teleport);
        assert_eq!(legacy.input.bindings, ActionBindings::default());
        assert_eq!(legacy.defaults_revision, Some(VR_DEFAULTS_REVISION));

        // Custom bindings are left alone, and a second migration is a no-op.
        let mut custom = VrConfig::default();
        custom.input.bindings.a = Some(GameAction::Use);
        custom.ui_mode = UiMode::Forearm;
        custom.migrate_legacy_defaults();
        assert_eq!(custom.ui_mode, UiMode::Head);
        assert_eq!(custom.input.bindings.a, Some(GameAction::Use));
        custom.ui_mode = UiMode::Forearm;
        custom.migrate_legacy_defaults();
        assert_eq!(custom.ui_mode, UiMode::Forearm);
    }

    #[test]
    fn parse_fills_defaults_and_clamps_out_of_range_values() {
        let partial = VrConfig::parse(r#"{"refresh_hz": 90, "comfort": {"smooth_turn": true}}"#)
            .expect("valid partial config");
        assert_eq!(partial.refresh_hz, 90);
        assert!(partial.comfort.smooth_turn);
        assert_eq!(partial.comfort.snap_turn_degrees, 45.0);
        assert_eq!(partial.eye_resolution_scale, 1.0);
        assert_eq!(partial.arm_mode, ArmMode::Forearm);
        assert_eq!(partial.ui_mode, UiMode::Head);
        assert!(!partial.show_body);
        assert_eq!(partial.world_scale, 1.0);
        assert_eq!(partial.hud_lock, HudLockMode::Wrist);
        assert_eq!(partial.display_mode, "vr");

        let clamped = VrConfig::parse(
            r#"{
                "eye_resolution_scale": 2.0,
                "refresh_hz": 60,
                "refresh_hz_chosen": true,
                "world_scale": 100.0,
                "hud_lock": "head",
                "render_distance_chunks": 0,
                "foveation_level": 9,
                "comfort": {
                    "snap_turn_degrees": 1000.0,
                    "snap_turn_threshold": 2.0,
                    "snap_turn_release": 2.0,
                    "smooth_turn_speed_deg_s": 0.0,
                    "vignette_strength": -1.0,
                    "floor_height_offset": 100.0,
                    "mode": "seated",
                    "standing_eye_height": 10.0,
                    "seated_eye_height": 0.1,
                    "manual_calibration": 9.0,
                    "fov_reduction_strength": 2.0,
                    "fov_reduction_full_speed": 0.0,
                    "fov_reduction_offset": 1.0,
                    "teleport_max_distance": 1000.0,
                    "teleport_limit_up": 20,
                    "teleport_limit_down": -2,
                    "teleport_limit_horiz": 100,
                    "walk_in_place": {
                        "min_amplitude": 5.0,
                        "hysteresis": 4.0,
                        "min_step_interval_s": 100.0
                    }
                },
                "input": {"deadzone": 2.0, "trigger_threshold": 0.0},
                "locomotion": {
                    "walk_speed": 100.0,
                    "sprint_speed": -5.0,
                    "acceleration": 0.0,
                    "deceleration": 1000.0,
                    "sprint_threshold": 0.0
                },
                "display_mode": "  "
            }"#,
        )
        .expect("valid clamped config");
        assert_eq!(clamped.eye_resolution_scale, 1.5);
        assert_eq!(clamped.refresh_hz, 60);
        assert_eq!(clamped.world_scale, 20.0);
        assert_eq!(clamped.hud_lock, HudLockMode::Head);
        assert_eq!(clamped.render_distance_chunks, 2);
        assert_eq!(clamped.foveation_level, 3);
        assert_eq!(clamped.comfort.snap_turn_degrees, 180.0);
        assert_eq!(clamped.comfort.snap_turn_threshold, 1.0);
        assert_eq!(clamped.comfort.snap_turn_release, 0.95);
        assert_eq!(clamped.comfort.smooth_turn_speed_deg_s, 10.0);
        assert_eq!(clamped.comfort.vignette_strength, 0.0);
        assert_eq!(clamped.comfort.floor_height_offset, 2.0);
        assert_eq!(clamped.comfort.mode, ComfortMode::Seated);
        assert_eq!(clamped.comfort.standing_eye_height, 2.5);
        assert_eq!(clamped.comfort.seated_eye_height, 0.5);
        assert_eq!(clamped.comfort.manual_calibration, Some(2.5));
        assert_eq!(clamped.comfort.fov_reduction_strength, 0.75);
        assert_eq!(clamped.comfort.fov_reduction_full_speed, 0.5);
        assert_eq!(clamped.comfort.fov_reduction_offset, 0.3);
        assert_eq!(clamped.comfort.teleport_max_distance, 64.0);
        assert_eq!(clamped.comfort.teleport_limit_up, 4);
        assert_eq!(clamped.comfort.teleport_limit_down, 0);
        assert_eq!(clamped.comfort.teleport_limit_horiz, 32);
        assert_eq!(clamped.comfort.walk_in_place.min_amplitude, 0.5);
        assert_eq!(clamped.comfort.walk_in_place.hysteresis, 0.45);
        assert_eq!(clamped.comfort.walk_in_place.min_step_interval_s, 2.0);
        assert_eq!(clamped.input.deadzone, 0.9);
        assert_eq!(clamped.input.trigger_threshold, 0.01);
        assert_eq!(clamped.locomotion.walk_speed, 10.0);
        assert_eq!(clamped.locomotion.sprint_speed, 10.0);
        assert_eq!(clamped.locomotion.acceleration, 0.5);
        assert_eq!(clamped.locomotion.deceleration, 200.0);
        assert_eq!(clamped.locomotion.sprint_threshold, 0.5);
        assert_eq!(clamped.display_mode, "vr");

        let low = VrConfig::parse(
            r#"{"eye_resolution_scale": 0.1, "refresh_hz": 120, "render_distance_chunks": 1000, "foveation_level": 0, "comfort": {"snap_turn_release": 0.8, "snap_turn_degrees": 0}}"#,
        )
        .expect("valid low config");
        assert_eq!(low.eye_resolution_scale, 0.5);
        assert_eq!(low.refresh_hz, 90);
        let extended = VrConfig::parse(
            r#"{"refresh_hz": 207, "refresh_hz_chosen": true}"#,
        )
        .expect("extended refresh rate");
        assert_eq!(extended.refresh_hz, 207);
        assert!(REFRESH_RATE_CHOICES.contains(&207));
        assert!(REFRESH_RATE_CHOICES.contains(&120));
        assert_eq!(low.render_distance_chunks, 32);
        // snap_turn_degrees 0 selects smooth turning (Vivecraft WORLD_ROTATION_INCREMENT 0)
        // and falls back to the 45-degree snap step.
        assert!(low.comfort.smooth_turn);
        assert_eq!(low.comfort.snap_turn_degrees, 45.0);
        // Release stays strictly below the 0.5 default threshold so hysteresis cannot chatter.
        assert!((low.comfort.snap_turn_release - 0.45).abs() < 1e-6);
        assert!(VrConfig::parse("{ not json").is_err());
    }

    #[test]
    fn config_overrides_reach_input_bindings() {
        let config = VrConfig::parse(
            r#"{
                "input": {
                    "bindings": {
                        "a": "use",
                        "right_trigger": "jump"
                    }
                }
            }"#,
        )
        .expect("valid nested config");
        assert_eq!(config.input.bindings.a, Some(crate::input::GameAction::Use));
        assert_eq!(
            config.input.bindings.right_trigger,
            Some(crate::input::GameAction::Jump)
        );
        assert_eq!(
            config.input.bindings.b,
            Some(crate::input::GameAction::Jump)
        );
        assert_eq!(
            config.input.action_bits(
                &crate::input::VrInputFrame::default()
                    .with_pressed(crate::input::VrHand::Right, crate::input::VrButton::A)
            ),
            crate::input::GameAction::Use.bit()
        );
    }

    #[test]
    fn display_mode_accepts_only_known_modes_and_falls_back_to_vr() {
        for (raw, expected) in [
            ("vr", "vr"),
            (" VR ", "vr"),
            ("flat", "flat"),
            ("Flat", "flat"),
            ("2d", "2d"),
            ("2D", "2d"),
            ("", "vr"),
            ("   ", "vr"),
            ("sideways", "vr"),
            ("stereo", "vr"),
        ] {
            let json = format!(
                r#"{{"display_mode": {}}}"#,
                serde_json::to_string(raw).expect("encode raw mode")
            );
            let config = VrConfig::parse(&json).expect("valid display mode config");
            assert_eq!(config.display_mode, expected, "raw {raw:?}");
        }
        let mut config = VrConfig {
            display_mode: "unknown".to_string(),
            ..VrConfig::default()
        };
        config.sanitize();
        assert_eq!(config.display_mode, "vr");
    }

    #[test]
    fn json_round_trip_and_files() {
        let comfort = crate::config::ComfortConfig {
            smooth_turn: true,
            vignette_strength: 0.5,
            floor_height_offset: -0.1,
            seated_floor_height_offset: 0.05,
            origin_offset: Vec3::new(0.1, -0.05, 0.25),
            mode: ComfortMode::Seated,
            allow_origin_offset: true,
            manual_calibration: Some(1.6),
            teleport: true,
            teleport_max_distance: 12.0,
            limited_survival_teleport: false,
            teleport_limit_up: 2,
            teleport_limit_down: 8,
            teleport_limit_horiz: 24,
            fov_reduction: true,
            fov_reduction_strength: 0.35,
            fov_reduction_offset: 0.2,
            simulate_falling: false,
            ..crate::config::ComfortConfig::default()
        };
        let bindings = crate::input::ActionBindings {
            a: Some(crate::input::GameAction::Radial),
            oculus: None,
            ..crate::input::ActionBindings::default()
        };
        let input = crate::input::InputConfig {
            bindings,
            ..crate::input::InputConfig::default()
        };
        let locomotion = LocomotionConfig {
            walk_speed: 4.5,
            auto_sprint: false,
            free_move_mode: crate::locomotion::FreeMoveMode::Hmd,
            analog_movement: false,
            ..LocomotionConfig::default()
        };
        let config = VrConfig {
            arm_mode: ArmMode::Shoulder,
            ui_mode: UiMode::Head,
            show_body: false,
            eye_resolution_scale: 0.65,
            refresh_hz: 90,
            refresh_hz_chosen: true,
            world_scale: 1.25,
            hud_lock: HudLockMode::Head,
            render_distance_chunks: 10,
            foveation_level: 2,
            comfort,
            input,
            locomotion,
            display_mode: "vr".to_string(),
            ..VrConfig::default()
        };

        let json = config.to_json_pretty().expect("pretty JSON");
        assert!(json.contains("\"display_mode\": \"vr\""));
        assert!(json.contains("\"mode\": \"seated\""));
        let parsed = VrConfig::parse(&json).expect("re-parse JSON");
        assert_eq!(parsed, config);

        let path = temp_path("roundtrip");
        let loaded = VrConfig::load_or_default(&path).expect("missing file uses defaults");
        assert_eq!(loaded, VrConfig::default());
        config.save(&path).expect("save config");
        let reloaded = VrConfig::load_or_default(&path).expect("load saved config");
        assert_eq!(reloaded, config);
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn comfort_helpers_apply_profile_settings() {
        let mut comfort = ComfortConfig::default();
        assert_eq!(comfort.target_eye_height(), 1.62);
        // Standing origin offset is off by default (Vivecraft allowStandingOriginOffset=false).
        assert!(!comfort.allow_origin_offset);
        comfort.floor_height_offset = 0.2;
        assert!((comfort.calibrated_eye_height(1.4) - 1.4).abs() < 1e-6);
        comfort.floor_height_offset = 0.0;
        assert_eq!(comfort.reset_origin(1.3), None);
        comfort.allow_origin_offset = true;
        let offset = comfort.reset_origin(1.3).expect("standing origin allowed");
        // MCVR.resetPosition always aligns to vanilla eye height 1.62.
        assert!((offset - 0.32).abs() < 1e-6, "offset {offset}");
        assert_eq!(comfort.floor_height_offset, offset);
        assert_eq!(comfort.seated_floor_height_offset, 0.0);
        assert_eq!(comfort.origin_offset, Vec3::new(0.0, offset, 0.0));
        assert!((comfort.calibrated_eye_height(1.3) - 1.62).abs() < 1e-5);
        assert_eq!(comfort.reset_origin(f32::NAN), None);

        // Seated mode always applies origin offset and Reset Origin, even with the standing
        // option off.
        comfort.mode = ComfortMode::Seated;
        assert_eq!(comfort.target_eye_height(), 1.52);
        comfort.allow_origin_offset = false;
        assert!(comfort.origin_offset_applied());
        let seated = comfort.reset_origin(1.2).expect("seated origin allowed");
        assert!((seated - 0.42).abs() < 1e-5, "seated offset {seated}");
        assert_eq!(comfort.seated_floor_height_offset, seated);
        assert!(comfort.origin_offset_applied());
        assert!((comfort.calibrated_eye_height(1.2) - 1.62).abs() < 1e-5);
        let recalibrated = comfort.reset_origin(1.3).expect("seated recalibration");
        assert!((recalibrated - 0.32).abs() < 1e-5);
        assert!((comfort.seated_floor_height_offset - 0.32).abs() < 1e-6);

        // FOV reduction is off by default (Vivecraft useFOVReduction=false); when enabled it
        // integrates the profile settings and disabled switch.
        assert_eq!(comfort.fov_angle(100.0, 0.0, true), 100.0);
        assert_eq!(comfort.fov_angle(100.0, 5.612, true), 100.0);
        assert_eq!(comfort.fov_reduction_offset, 0.1);
        comfort.fov_reduction = true;
        assert!(comfort.fov_angle(100.0, 5.612, true) < 100.0);
        assert!((comfort.fov_angle(100.0, f32::INFINITY, true) - 75.0).abs() < 1e-4);
        comfort.fov_reduction = false;
        assert_eq!(comfort.fov_angle(100.0, 5.612, true), 100.0);
        assert_eq!(comfort.fov_angle(f32::NAN, 5.612, true), 0.0);
        assert_eq!(comfort.vignette_for_turn(0.0), 0.0);
        assert!(comfort.vignette_for_turn(120.0) > 0.0);
        let mut detector = comfort.walk_in_place_detector();
        assert_eq!(detector.step_count(), 0);
        detector.update(1.0, 0.1);
        assert_eq!(detector.step_count(), 0);

        // AutoCalibration.calibrateManual: 0.5 s average stored as manual height; seated
        // player height stays 1.52.
        comfort.mode = ComfortMode::Standing;
        let samples = [(0.0, 1.70), (0.6, 1.55), (0.9, 1.45), (1.0, 1.60)];
        let manual = comfort
            .calibrate_manual_height(&samples, 1.0)
            .expect("samples within 0.5 s");
        assert!((manual - (1.55 + 1.45 + 1.60) / 3.0).abs() < 1e-5);
        assert_eq!(comfort.manual_calibration, Some(manual));
        assert!((comfort.player_height() - manual).abs() < 1e-6);
        comfort.mode = ComfortMode::Seated;
        assert_eq!(comfort.player_height(), 1.52);

        // simulateFalling gates roomscale/trackers (not teleport arcs).
        comfort.mode = ComfortMode::Standing;
        comfort.simulate_falling = true;
        assert!(comfort.roomscale_falling_active(false));
        comfort.simulate_falling = false;
        assert!(!comfort.roomscale_falling_active(false));
        assert!(comfort.roomscale_falling_active(true));
        comfort.simulate_falling = true;
        comfort.mode = ComfortMode::Seated;
        assert!(!comfort.roomscale_falling_active(true));
    }

    #[test]
    fn calibration_offsets_are_per_mode_and_reject_unreachable_targets() {
        let mut comfort = ComfortConfig {
            mode: ComfortMode::Standing,
            allow_origin_offset: true,
            ..ComfortConfig::default()
        };
        let standing = comfort.reset_origin(1.52).expect("standing calibration");
        assert!((standing - 0.1).abs() < 1e-5, "standing offset {standing}");
        assert!((comfort.calibrated_eye_height(1.52) - 1.62).abs() < 1e-5);
        // Switching to Seated must not keep applying the standing offset.
        comfort.mode = ComfortMode::Seated;
        assert!((comfort.calibrated_eye_height(1.52) - 1.52).abs() < 1e-5);
        let seated = comfort.reset_origin(1.3).expect("seated calibration");
        // Reset Origin targets vanilla 1.62 in both modes (MCVR.resetPosition).
        assert!((seated - 0.32).abs() < 1e-5, "seated offset {seated}");
        assert!((comfort.calibrated_eye_height(1.3) - 1.62).abs() < 1e-5);
        assert_eq!(comfort.floor_height_offset, standing);
        // Switching back restores the standing calibration.
        comfort.mode = ComfortMode::Standing;
        assert!((comfort.calibrated_eye_height(1.52) - 1.62).abs() < 1e-5);

        // 3D Reset Origin recenters X/Z and stores the full originOffset vector.
        let recentered = comfort
            .reset_origin_position(Vec3::new(0.35, 1.3, -0.2))
            .expect("standing 3D origin reset");
        assert!((recentered.x + 0.35).abs() < 1e-6);
        assert!((recentered.y - 0.32).abs() < 1e-6);
        assert!((recentered.z - 0.2).abs() < 1e-6);
        assert_eq!(comfort.origin_offset, recentered);
        assert_eq!(comfort.reset_origin_position(Vec3::NAN), None);

        // Required offsets outside [-2, 2] fail without mutating stored state.
        let standing_before = comfort.floor_height_offset;
        assert_eq!(comfort.reset_origin(-0.5), None);
        assert_eq!(comfort.floor_height_offset, standing_before);
        comfort.mode = ComfortMode::Seated;
        let seated_before = comfort.seated_floor_height_offset;
        assert_eq!(comfort.reset_origin(4.0), None);
        assert_eq!(comfort.seated_floor_height_offset, seated_before);
        assert!((comfort.calibrated_eye_height(1.3) - 1.62).abs() < 1e-5);
    }

    #[test]
    fn teleport_plan_respects_profile_switch_distance_and_falling() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let direction = Vec3::Z;
        let energy = crate::locomotion::TELEPORT_ENERGY_MAX;
        let collide = |_prev: Vec3, next: Vec3| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 1.45, next.z), true))
        };
        let mut comfort = ComfortConfig::default();
        comfort.teleport = false;
        assert_eq!(
            comfort.teleport_plan(origin, direction, energy, collide),
            Err(TeleportError::Disabled)
        );
        comfort.teleport = true;
        let plan = comfort
            .teleport_plan(origin, direction, energy, collide)
            .expect("teleport plan");
        // The reported hit surface height is preserved instead of ceil-snapped.
        assert_eq!(plan.position.y, 1.45);
        assert!(plan.position.z >= 0.5);
        // Vivecraft's teleport arc is always ballistic: simulate_falling only controls
        // roomscale/trackers and does not flatten the arc.
        comfort.simulate_falling = false;
        let still_arc = comfort
            .teleport_plan(origin, direction, energy, collide)
            .expect("ballistic teleport");
        assert_eq!(still_arc, plan);
        // Energy cuts the arc: with zero energy no step is simulated -> NoSurface.
        assert_eq!(
            comfort.teleport_plan(origin, direction, 0.0, |_, _| Some(TeleportHit::new(
                Vec3::new(0.0, 1.45, 0.5),
                true
            ))),
            Err(TeleportError::NoSurface)
        );
        // A short max distance rejects a landing whose true 3D distance is too far.
        comfort.teleport_max_distance = 1.0;
        comfort.simulate_falling = true;
        let rejected = comfort.teleport_plan(origin, direction, energy, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 5.0, next.z), true))
        });
        assert!(
            matches!(rejected, Err(TeleportError::TooFar { .. })),
            "{rejected:?}"
        );
    }

    #[test]
    fn teleport_plan_requires_collision_and_stays_ballistic_without_simulate_falling() {
        let mut comfort = ComfortConfig {
            teleport: true,
            simulate_falling: false,
            teleport_max_distance: 12.0,
            ..ComfortConfig::default()
        };
        let origin = Vec3::new(1.0, 8.0, 2.0);
        let energy = crate::locomotion::TELEPORT_ENERGY_MAX;
        // Open air with no collision is NoSurface in every mode; no open-air endpoint is
        // fabricated and the vertical level is not held flat.
        assert_eq!(
            comfort.teleport_plan(origin, Vec3::Z, energy, |_, _| None),
            Err(TeleportError::NoSurface)
        );
        // Tilted launch axis: the collinear acceleration drops Y along the axis even with
        // simulate_falling off.
        let tilted_axis = Vec3::new(0.0, -0.5, 1.0);
        let plan = comfort
            .teleport_plan(origin, tilted_axis, energy, |_prev, next| {
                (next.z >= origin.z + 0.3)
                    .then_some(TeleportHit::new(Vec3::new(next.x, next.y, next.z), true))
            })
            .expect("arc collision");
        assert!(plan.position.z >= origin.z + 0.3);
        assert!(
            plan.position.y < origin.y,
            "ballistic arc must move along its angled axis: {plan:?}"
        );
        // Negative origins remain valid in the world-space arc.
        let low_origin = Vec3::new(0.0, -20.0, 0.0);
        let low = comfort
            .teleport_plan(low_origin, tilted_axis, energy, |_prev, next| {
                (next.z >= low_origin.z + 0.3).then_some(TeleportHit::new(next, true))
            })
            .expect("negative-y arc");
        assert!(low.position.y < -20.0);
        // Invalid hit data is rejected as invalid input.
        let invalid = comfort.teleport_plan(origin, Vec3::Z, energy, |_prev, next| {
            (next.z >= origin.z + 0.5)
                .then_some(TeleportHit::new(Vec3::new(f32::NAN, 0.0, next.z), true))
        });
        assert_eq!(invalid, Err(TeleportError::InvalidInput));
        // Disabled still wins.
        comfort.teleport = false;
        assert_eq!(
            comfort.teleport_plan(origin, Vec3::Z, energy, |_, _| None),
            Err(TeleportError::Disabled)
        );
    }

    #[test]
    fn survival_teleport_limits_match_vivecraft_defaults() {
        let mut comfort = ComfortConfig::default();
        let from = Vec3::new(0.0, 64.0, 0.0);
        // Defaults 1/4/16 with +/-0.2 tolerance.
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 60.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 59.7, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 65.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 65.3, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(16.0, 64.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(16.3, 64.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        // Sneaking forbids downward teleports greater than 0.2.
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 63.7, 0.0),
            false,
            true,
            1.0,
            1.0
        ));
        // Flying and limited-survival-off bypass the directional limits, but the sneak
        // downward block (`TeleportTracker.java:322-325`) applies unconditionally.
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 64.0, 0.0),
            true,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 64.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 63.7, 0.0),
            true,
            true,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 63.7, 0.0),
            false,
            true,
            1.0,
            1.0
        ));
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 64.0, 0.0),
            true,
            true,
            1.0,
            1.0
        ));
        comfort.limited_survival_teleport = false;
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 64.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 63.7, 0.0),
            false,
            true,
            1.0,
            1.0
        ));
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 64.0, 0.0),
            false,
            true,
            1.0,
            1.0
        ));
        comfort.limited_survival_teleport = true;
        // Jump/speed factors scale up/down/horizontal limits.
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 66.0, 0.0),
            false,
            false,
            2.0,
            1.0
        ));
        assert!(!comfort.teleport_within_limits(
            from,
            Vec3::new(0.0, 66.3, 0.0),
            false,
            false,
            2.0,
            1.0
        ));
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(32.0, 64.0, 0.0),
            false,
            false,
            1.0,
            2.0
        ));
        assert!(!comfort.teleport_within_limits(from, Vec3::NAN, false, false, 1.0, 1.0));
        // Zero disables a directional limit.
        comfort.teleport_limit_up = 0;
        comfort.teleport_limit_down = 0;
        comfort.teleport_limit_horiz = 0;
        assert!(comfort.teleport_within_limits(
            from,
            Vec3::new(100.0, 0.0, 0.0),
            false,
            false,
            1.0,
            1.0
        ));
    }

    #[test]
    fn previous_version_json_without_locomotion_or_new_fields_keeps_defaults() {
        let old_json = r#"{
            "eye_resolution_scale": 0.75,
            "refresh_hz": 90,
            "render_distance_chunks": 8,
            "comfort": {
                "snap_turn_degrees": 45.0,
                "snap_turn_threshold": 0.7,
                "snap_turn_release": 0.3,
                "smooth_turn": true,
                "smooth_turn_speed_deg_s": 180.0,
                "vignette": true,
                "vignette_strength": 0.5,
                "teleport": true,
                "floor_height_offset": 0.12
            },
            "foveation_level": 1,
            "input": {
                "deadzone": 0.2,
                "trigger_threshold": 0.6,
                "sneak_toggle": false,
                "bindings": {
                    "left_stick": "move",
                    "right_stick": "turn",
                    "right_trigger": "attack",
                    "left_trigger": "use",
                    "right_grip": "use",
                    "left_grip": "sprint",
                    "a": "jump",
                    "b": "sneak",
                    "x": "drop",
                    "y": "inventory",
                    "menu": "pause",
                    "oculus": "back",
                    "right_stick_click": "sneak"
                }
            },
            "display_mode": "vr"
        }"#;
        let config = VrConfig::parse(old_json).expect("legacy vr.json parses");
        assert_eq!(config.eye_resolution_scale, 0.75);
        assert_eq!(config.refresh_hz, 90);
        assert_eq!(config.render_distance_chunks, 8);
        assert_eq!(config.foveation_level, 1);
        assert_eq!(config.display_mode, "vr");
        assert!(config.comfort.smooth_turn);
        assert_eq!(config.comfort.snap_turn_degrees, 45.0);
        assert!(config.comfort.teleport);
        assert_eq!(config.comfort.floor_height_offset, 0.12);
        // New comfort fields fall back to their defaults.
        assert_eq!(config.comfort.seated_floor_height_offset, 0.0);
        assert_eq!(config.comfort.mode, ComfortMode::Standing);
        assert!(!config.comfort.allow_origin_offset);
        assert_eq!(config.comfort.standing_eye_height, 1.62);
        assert_eq!(config.comfort.seated_eye_height, 1.52);
        assert_eq!(config.comfort.manual_calibration, None);
        assert!(!config.comfort.fov_reduction);
        assert_eq!(config.comfort.fov_reduction_strength, 0.25);
        assert_eq!(config.comfort.fov_reduction_offset, 0.1);
        assert_eq!(config.comfort.teleport_max_distance, 20.0);
        assert!(config.comfort.limited_survival_teleport);
        assert_eq!(config.comfort.teleport_limit_up, 1);
        assert_eq!(config.comfort.teleport_limit_down, 4);
        assert_eq!(config.comfort.teleport_limit_horiz, 16);
        assert!(config.comfort.simulate_falling);
        assert_eq!(config.comfort.walk_in_place, WalkInPlaceConfig::default());
        // New locomotion section falls back to defaults.
        assert_eq!(config.locomotion, LocomotionConfig::default());
        assert_eq!(
            config.locomotion.free_move_mode,
            crate::locomotion::FreeMoveMode::Controller
        );
        assert!(config.locomotion.analog_movement);
        // Existing input overrides survive and newly added bindings use defaults.
        assert_eq!(config.input.deadzone, 0.2);
        assert_eq!(config.input.trigger_threshold, 0.6);
        assert!(!config.input.sneak_toggle);
        assert_eq!(
            config.input.bindings.right_stick_click,
            Some(crate::input::GameAction::Sneak)
        );
        assert_eq!(
            config.input.bindings.left_stick_click,
            Some(crate::input::GameAction::Sprint)
        );
        assert_eq!(config.input.bindings.both_stick_clicks, None);
        // A legacy config without any new sections at all still loads.
        let sparse = VrConfig::parse(
            r#"{"comfort": {"snap_turn_degrees": 60.0}, "input": {"deadzone": 0.1}}"#,
        )
        .expect("sparse legacy config parses");
        assert_eq!(sparse.comfort.snap_turn_degrees, 60.0);
        assert_eq!(sparse.input.deadzone, 0.1);
        assert_eq!(sparse.locomotion, LocomotionConfig::default());
        assert_eq!(
            sparse.input.bindings,
            crate::input::ActionBindings::default()
        );
    }
}
