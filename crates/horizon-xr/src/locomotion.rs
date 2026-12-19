//! Locomotion: gaze-relative movement, smooth acceleration, sprint and teleport policies.
//!
//! This module is written clean-room from the public behavior documented in
//! `docs/vr/VIVECRAFT-REFERENCE.md`; it uses only pure math and callbacks so the game layer
//! can query blocks and reroute movement through its existing routes.

use std::collections::VecDeque;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::input::axis_to_digital_movement;

/// Default walking speed in blocks per second (vanilla walking speed).
pub const DEFAULT_WALK_SPEED: f32 = 4.317;
/// Default sprinting speed in blocks per second (vanilla sprint speed).
pub const DEFAULT_SPRINT_SPEED: f32 = 5.612;
/// Default smoothing acceleration in blocks per second squared.
pub const DEFAULT_ACCELERATION: f32 = 16.0;
/// Default smoothing deceleration in blocks per second squared.
pub const DEFAULT_DECELERATION: f32 = 24.0;
/// Default forward stick deflection that triggers auto-sprint (`VRSettings.autoSprintThreshold`).
pub const DEFAULT_SPRINT_THRESHOLD: f32 = 0.9;

/// Maximum teleport energy reserve.
pub const TELEPORT_ENERGY_MAX: f32 = 100.0;
/// Energy spent per block crossed by a teleport (`distance * 4`).
pub const TELEPORT_ENERGY_COST_PER_BLOCK: f32 = 4.0;
/// Energy regenerated per tick (`TeleportTracker.doProcess`: `++teleportEnergy` at 20 Hz).
pub const TELEPORT_ENERGY_RECHARGE_PER_TICK: f32 = 1.0;
/// Tick rate used by Vivecraft's teleport arc and energy recharge.
pub const TELEPORT_ENERGY_TICK_HZ: f32 = 20.0;
/// Energy regenerated per second (`20` at 20 Hz, i.e. `1/tick`).
pub const TELEPORT_ENERGY_RECHARGE_PER_S: f32 =
    TELEPORT_ENERGY_RECHARGE_PER_TICK * TELEPORT_ENERGY_TICK_HZ;
/// Exhaustion gained per block crossed by a teleport (`distance / 16 * 1.2`).
pub const TELEPORT_EXHAUSTION_PER_BLOCK: f32 = 1.2 / 16.0;

/// Vivecraft `TeleportTracker` arc length limit: the arc holds at most 50 points
/// (origin at index 0 plus up to 49 simulated steps in the `for (j = 1; j < 50; ...)` loop).
pub const TELEPORT_ARC_MAX_STEPS: usize = 50;
/// Arc simulation tick rate (`TeleportTracker` updates once per 20 Hz tick).
pub const TELEPORT_ARC_TICK_HZ: f32 = 20.0;
/// Seconds represented by one arc step (`1 / 20 s`).
pub const TELEPORT_ARC_STEP_SECONDS: f32 = 1.0 / TELEPORT_ARC_TICK_HZ;
/// Launch speed per arc step (`vec33 = direction * 0.5F`).
pub const TELEPORT_ARC_SPEED_PER_STEP: f32 = 0.5;
/// Gravity acceleration per arc step² (`float f = 0.098F`).
pub const TELEPORT_ARC_GRAVITY_PER_STEP: f32 = 0.098;
/// Teleport energy required before step index `j` is simulated (`j * 4 > teleportEnergy`).
pub const TELEPORT_ARC_ENERGY_PER_STEP: f32 = 4.0;

/// Default survival teleport up limit (`VRSettings.vrTeleportUpLimit`, `1`; `0` = off).
pub const TELEPORT_LIMIT_UP_DEFAULT: i32 = 1;
/// Default survival teleport down limit (`VRSettings.vrTeleportDownLimit`, `4`; `0` = off).
pub const TELEPORT_LIMIT_DOWN_DEFAULT: i32 = 4;
/// Default survival teleport horizontal limit (`VRSettings.vrTeleportHorizLimit`, `16`; `0` = off).
pub const TELEPORT_LIMIT_HORIZ_DEFAULT: i32 = 16;

/// Vivecraft's free-move modes (`VRSettings.FreeMove`, default `CONTROLLER`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreeMoveMode {
    /// Move relative to the secondary controller's aim (Vivecraft default).
    #[default]
    Controller,
    /// Move relative to the HMD gaze.
    Hmd,
    /// Run in place from controller swing history (`RunTracker`).
    RunInPlace,
    /// Physical roomscale movement only.
    Room,
}

impl FreeMoveMode {
    /// Parses a mode name case-insensitively, accepting snake_case and habitually used aliases.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "controller" | "joypad" => Some(Self::Controller),
            "hmd" => Some(Self::Hmd),
            "run_in_place" | "run-in-place" | "runinplace" => Some(Self::RunInPlace),
            "room" => Some(Self::Room),
            _ => None,
        }
    }

    /// Canonical snake_case name, matching the serde representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Controller => "controller",
            Self::Hmd => "hmd",
            Self::RunInPlace => "run_in_place",
            Self::Room => "room",
        }
    }
}

/// Movement tuning for gaze-relative VR locomotion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocomotionConfig {
    /// Maximum walking speed in blocks/s.
    pub walk_speed: f32,
    /// Maximum sprinting speed in blocks/s.
    pub sprint_speed: f32,
    /// Acceleration in blocks/s² while speeding up.
    pub acceleration: f32,
    /// Deceleration in blocks/s² while slowing down or stopping.
    pub deceleration: f32,
    /// Trigger sprint automatically when the raw forward axis reaches `sprint_threshold`.
    pub auto_sprint: bool,
    /// Raw forward axis deflection at which auto-sprint engages (`VRSettings` default `0.9`).
    pub sprint_threshold: f32,
    /// Vivecraft free-move mode (`VRSettings.vrFreeMoveMode`, default `Controller`).
    pub free_move_mode: FreeMoveMode,
    /// Analog stick movement (`VRSettings.analogMovement`, default `true`). When off, axes are
    /// quantized by `axisToDigitalMovement` (`>0.5` / `<-0.5`).
    pub analog_movement: bool,
}

impl Default for LocomotionConfig {
    fn default() -> Self {
        Self {
            walk_speed: DEFAULT_WALK_SPEED,
            sprint_speed: DEFAULT_SPRINT_SPEED,
            acceleration: DEFAULT_ACCELERATION,
            deceleration: DEFAULT_DECELERATION,
            auto_sprint: true,
            sprint_threshold: DEFAULT_SPRINT_THRESHOLD,
            free_move_mode: FreeMoveMode::Controller,
            analog_movement: true,
        }
    }
}

impl LocomotionConfig {
    /// Clamps every field into its supported range and repairs non-finite values.
    pub fn sanitize(&mut self) {
        self.walk_speed = sanitize_range(self.walk_speed, DEFAULT_WALK_SPEED, 0.5, 10.0);
        self.sprint_speed = sanitize_range(self.sprint_speed, DEFAULT_SPRINT_SPEED, 0.5, 15.0);
        if self.sprint_speed < self.walk_speed {
            self.sprint_speed = self.walk_speed;
        }
        self.acceleration = sanitize_range(self.acceleration, DEFAULT_ACCELERATION, 0.5, 200.0);
        self.deceleration = sanitize_range(self.deceleration, DEFAULT_DECELERATION, 0.5, 200.0);
        self.sprint_threshold =
            sanitize_range(self.sprint_threshold, DEFAULT_SPRINT_THRESHOLD, 0.5, 1.0);
    }

    /// Maximum speed for the requested sprint state.
    pub fn max_speed(&self, sprinting: bool) -> f32 {
        let mut config = *self;
        config.sanitize();
        if sprinting {
            config.sprint_speed
        } else {
            config.walk_speed
        }
    }

    /// Whether Vivecraft's `RunTracker` (run-in-place) is active for the given mode state.
    pub fn run_in_place_active(&self, free_move: bool, seated: bool) -> bool {
        free_move && !seated && self.free_move_mode == FreeMoveMode::RunInPlace
    }
}

fn sanitize_range(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// Projects a gaze direction onto the horizontal plane and normalizes it.
///
/// Returns `None` for non-finite input or a direction that is exactly vertical (no
/// horizontal component), so callers can keep their last heading instead of stopping.
pub fn horizontal_gaze_direction(gaze: Vec3) -> Option<Vec3> {
    if !gaze.is_finite() {
        return None;
    }
    let flat = Vec3::new(gaze.x, 0.0, gaze.z);
    let length_squared = flat.length_squared();
    if !length_squared.is_finite() {
        let max = gaze.x.abs().max(gaze.z.abs());
        if max > 0.0 && max.is_finite() {
            let scaled = Vec3::new(gaze.x / max, 0.0, gaze.z / max);
            let length = scaled.length();
            if length > 0.0 && length.is_finite() {
                return Some(scaled / length);
            }
        }
        return None;
    }
    if length_squared <= f32::MIN_POSITIVE {
        return None;
    }
    let length = length_squared.sqrt();
    if length > 0.0 && length.is_finite() {
        Some(flat / length)
    } else {
        None
    }
}

/// Clamps a stick reading to the unit circle; non-finite values become zero.
fn sanitize_stick(input: [f32; 2]) -> [f32; 2] {
    if !input[0].is_finite() || !input[1].is_finite() {
        return [0.0, 0.0];
    }
    let x = input[0].clamp(-1.0, 1.0);
    let y = input[1].clamp(-1.0, 1.0);
    let length_squared = x * x + y * y;
    if length_squared > 1.0 {
        let length = length_squared.sqrt();
        [x / length, y / length]
    } else {
        [x, y]
    }
}

/// Clamps each axis component independently without radial normalization.
///
/// Vivecraft's auto-sprint threshold compares the raw forward axis (`vector2.getY()`)
/// directly, independent of the strafe component.
fn clamp_axes(input: [f32; 2]) -> [f32; 2] {
    if !input[0].is_finite() || !input[1].is_finite() {
        return [0.0, 0.0];
    }
    [input[0].clamp(-1.0, 1.0), input[1].clamp(-1.0, 1.0)]
}

/// Horizontal movement direction in world space for a stick reading and head gaze.
///
/// `input` is `[x strafe right, y forward]` with magnitude at most one. The gaze is
/// projected onto the horizontal plane; `+X`/`+Z` follow Minecraft's world axes where
/// yaw `0` looks along `+Z` and its right side is `-X`. Returns zero for a vertical gaze or
/// invalid input. The result keeps the stick's analog magnitude.
pub fn planar_move_direction(input: [f32; 2], gaze: Vec3) -> Vec3 {
    let Some(forward) = horizontal_gaze_direction(gaze) else {
        return Vec3::ZERO;
    };
    let input = sanitize_stick(input);
    let right = forward.cross(Vec3::Y);
    let direction = forward * input[1] + right * input[0];
    if direction.is_finite() {
        direction
    } else {
        Vec3::ZERO
    }
}

/// Whether this stick reading and sprint binding should sprint.
///
/// Sprinting only applies while moving forward (`input[1] > 0`). Holding the sprint binding
/// (`sprint_held`) always requests sprint; auto-sprint requests it when `auto_sprint` is on
/// and the raw forward axis reaches `sprint_threshold`. The forward axis is compared without
/// deadzone rescaling or radial normalization, matching `VivecraftMovementInput.java:176`.
pub fn wants_sprint(input: [f32; 2], sprint_held: bool, config: &LocomotionConfig) -> bool {
    let mut config = *config;
    config.sanitize();
    let forward = clamp_axes(input)[1];
    forward > 0.0 && (sprint_held || (config.auto_sprint && forward >= config.sprint_threshold))
}

/// One locomotion integration step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocomotionStep {
    /// Horizontal world velocity after the step, in blocks/s.
    pub velocity: Vec3,
    /// Horizontal displacement for this frame, in blocks.
    pub displacement: Vec3,
    /// Whether sprint speed was requested for this step.
    pub sprinting: bool,
}

impl LocomotionStep {
    /// Current speed (magnitude of the horizontal velocity), in blocks/s.
    pub fn speed(&self) -> f32 {
        self.velocity.length()
    }
}

/// Smooth gaze-relative locomotion state.
///
/// The state keeps the current horizontal velocity and the last valid gaze heading. Vertical
/// gaze (looking straight up or down) reuses the last heading so walking does not stop while
/// the player looks at the ground or sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocomotionState {
    velocity: Vec3,
    heading: Vec3,
}

impl Default for LocomotionState {
    fn default() -> Self {
        Self {
            velocity: Vec3::ZERO,
            heading: Vec3::Z,
        }
    }
}

impl LocomotionState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current horizontal world velocity in blocks/s.
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Current horizontal speed in blocks/s.
    pub fn speed(&self) -> f32 {
        self.velocity.length()
    }

    /// Last valid horizontal gaze heading (unit vector).
    pub fn heading(&self) -> Vec3 {
        self.heading
    }

    /// Clears velocity and restores the default `+Z` heading.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances locomotion by `dt` seconds and returns this frame's velocity/displacement.
    ///
    /// `input` is the raw analog stick reading `[strafe right, forward]` (for example from
    /// [`crate::input::raw_movement_axes`]). Its direction is rotated into the horizontal gaze
    /// frame and its magnitude scales the target speed. Auto-sprint compares the raw forward
    /// axis against `config.sprint_threshold`; at or above the threshold the forward impulse
    /// becomes `1.0` (full sprint speed), while below it and with `analog_movement` on the
    /// forward impulse is divided by the threshold (`VivecraftMovementInput.java:176-184`).
    /// With `analog_movement` off each axis is quantized with `axis_to_digital_movement`
    /// (`abs > 0.5`).
    ///
    /// Velocity moves linearly toward the target at `config.acceleration` when speeding up and
    /// `config.deceleration` when slowing down, stopping or turning back, and the displacement
    /// is integrated exactly for that constant acceleration.
    ///
    /// Non-finite or non-positive `dt` leaves the state unchanged and returns zero
    /// displacement. Non-finite stick input is treated as centred.
    pub fn step(
        &mut self,
        input: [f32; 2],
        gaze_forward: Vec3,
        sprint_held: bool,
        config: &LocomotionConfig,
        dt: f32,
    ) -> LocomotionStep {
        if !dt.is_finite() || dt <= 0.0 {
            return LocomotionStep {
                velocity: self.velocity,
                displacement: Vec3::ZERO,
                sprinting: false,
            };
        }
        if let Some(heading) = horizontal_gaze_direction(gaze_forward) {
            self.heading = heading;
        }
        let mut config = *config;
        config.sanitize();
        let raw = clamp_axes(input);
        let raw_forward = raw[1];
        let (mut strafe, mut forward) = if config.analog_movement {
            (raw[0], raw[1])
        } else {
            (
                axis_to_digital_movement(raw[0]),
                axis_to_digital_movement(raw[1]),
            )
        };
        let sprinting = raw_forward > 0.0
            && (sprint_held || (config.auto_sprint && raw_forward >= config.sprint_threshold));
        if sprinting {
            forward = 1.0;
        } else if config.auto_sprint && config.analog_movement && forward > 0.0 {
            forward = (forward / config.sprint_threshold).min(1.0);
        }
        let axes = sanitize_stick([strafe, forward]);
        strafe = axes[0];
        forward = axes[1];
        let forward_dir = self.heading;
        let right = forward_dir.cross(Vec3::Y);
        let wish = forward_dir * forward + right * strafe;
        let wish = if wish.is_finite() { wish } else { Vec3::ZERO };
        let moving = wish.length_squared() > 0.0;
        let sprinting = moving && sprinting;
        let target_speed = if sprinting {
            config.sprint_speed
        } else {
            config.walk_speed
        };
        let target = wish * target_speed;
        let old_velocity = if self.velocity.is_finite() {
            self.velocity
        } else {
            Vec3::ZERO
        };
        let target_speed_magnitude = target.length();
        let current_speed = old_velocity.length();
        let slowing = target_speed_magnitude == 0.0
            || old_velocity.dot(target) < 0.0
            || target_speed_magnitude <= current_speed;
        let rate = if slowing {
            config.deceleration
        } else {
            config.acceleration
        };
        let delta = target - old_velocity;
        let delta_length = delta.length();
        let (new_velocity, displacement) = if delta_length <= f32::MIN_POSITIVE {
            (target, target * dt)
        } else {
            let time_to_target = delta_length / rate;
            if time_to_target <= dt {
                let displacement = (old_velocity + target) * (0.5 * time_to_target)
                    + target * (dt - time_to_target);
                (target, displacement)
            } else {
                let new_velocity = old_velocity + delta * (dt / time_to_target);
                let displacement = (old_velocity + new_velocity) * (0.5 * dt);
                (new_velocity, displacement)
            }
        };
        let mut new_velocity = new_velocity;
        new_velocity.y = 0.0;
        let new_velocity = if new_velocity.is_finite() {
            new_velocity
        } else {
            Vec3::ZERO
        };
        let displacement = if displacement.is_finite() {
            let mut displacement = displacement;
            displacement.y = 0.0;
            displacement
        } else {
            Vec3::ZERO
        };
        self.velocity = new_velocity;
        LocomotionStep {
            velocity: self.velocity,
            displacement,
            sprinting,
        }
    }

    /// Convenience form of [`LocomotionState::step`] that reads raw movement axes through
    /// [`crate::input::InputConfig::raw_movement_axes`].
    ///
    /// The deadzone still applies to [`crate::input::InputConfig::movement_axes`] for action
    /// detection and look vectors, but locomotion and the auto-sprint threshold use the raw
    /// forward axis exactly like `VivecraftMovementInput.java:176`.
    pub fn step_from_input(
        &mut self,
        input_config: &crate::input::InputConfig,
        frame: &crate::input::VrInputFrame,
        gaze_forward: Vec3,
        sprint_held: bool,
        config: &LocomotionConfig,
        dt: f32,
    ) -> LocomotionStep {
        let axes = input_config.raw_movement_axes(frame);
        self.step(axes, gaze_forward, sprint_held, config, dt)
    }
}

/// A world surface hit by a teleport arc.
///
/// The callback reports the real surface instead of relying on block-height snapping:
/// partial-height shapes (slabs, stairs, snow layers, water) should report their true top,
/// either by passing it in `point.y` or via [`TeleportHit::surface_y`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeleportHit {
    /// Point where the arc intersected the surface.
    pub point: Vec3,
    /// Whether the surface can receive the player (solid floor, water, ladder, ...).
    pub landable: bool,
    /// Optional real top-surface height at this column, in world coordinates.
    ///
    /// When set, the teleport lands at `(point.x, surface_y, point.z)` without re-snapping
    /// the hit point. When `None`, `point.y` is used unchanged as the landing height.
    pub surface_y: Option<f32>,
    /// Whether the player's standing AABB at the destination is free of blocks.
    pub aabb_free: bool,
}

impl TeleportHit {
    /// Creates a hit at `point` using `point.y` as the surface height and assuming the
    /// destination AABB is free (matching the original two-field API behavior).
    pub fn new(point: Vec3, landable: bool) -> Self {
        Self {
            point,
            landable,
            surface_y: None,
            aabb_free: true,
        }
    }

    /// Reports an explicit top-surface height, for example the top of a slab, stair, snow
    /// layer or water column, or the floor height when the arc hit a vertical face.
    pub fn with_surface_y(mut self, surface_y: f32) -> Self {
        self.surface_y = Some(surface_y);
        self
    }

    /// Sets whether the player AABB at the destination is free of blocks.
    pub fn with_aabb_free(mut self, aabb_free: bool) -> Self {
        self.aabb_free = aabb_free;
        self
    }
}

/// A validated teleport destination.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeleportDestination {
    /// Snapped destination in world coordinates.
    pub position: Vec3,
    /// Distance from the origin to the destination, in blocks.
    pub distance: f32,
}

/// Why a teleport request was rejected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TeleportError {
    /// Teleport locomotion is disabled in the configuration.
    Disabled,
    /// The origin, direction, limit or destination is invalid or non-finite.
    InvalidInput,
    /// The arc expired without hitting a landable floor or surface.
    NoSurface,
    /// The arc hit a surface that cannot receive the player.
    NotLandable,
    /// The destination lies beyond the maximum teleport distance.
    TooFar { distance: f32, max_distance: f32 },
}

/// Snaps a raw landing point onto the top face of the full block containing it vertically.
///
/// Horizontal coordinates are preserved; the vertical coordinate is raised to the block top
/// (`ceil(y)`, with a 1 mm tolerance so a hit on or barely above an exact face is not lifted
/// by a whole block). Partial-height surfaces (slabs, stairs, snow layers, water) cannot be
/// inferred from a bare point: already-validated hits are preserved with `snap = false` in
/// [`validate_teleport_destination`], or reported explicitly through
/// [`TeleportHit::surface_y`]. Non-finite input yields `Vec3::ZERO`.
pub fn snap_to_block_surface(point: Vec3) -> Vec3 {
    if !point.is_finite() {
        return Vec3::ZERO;
    }
    const SURFACE_TOLERANCE: f32 = 1e-3;
    let y = (point.y - SURFACE_TOLERANCE).ceil();
    let y = if y == 0.0 { 0.0 } else { y };
    Vec3::new(point.x, y, point.z)
}

/// Snaps a landing point to the centre of the block column and the top of its block.
///
/// Non-finite input yields `Vec3::ZERO`.
pub fn snap_to_block_center(point: Vec3) -> Vec3 {
    if !point.is_finite() {
        return Vec3::ZERO;
    }
    let surface = snap_to_block_surface(point);
    Vec3::new(surface.x.floor() + 0.5, surface.y, surface.z.floor() + 0.5)
}

/// Validates a proposed teleport destination against the maximum distance.
///
/// With `snap` set, the destination is first lifted to the block surface with
/// [`snap_to_block_surface`]. The distance is measured from `origin` to the final position;
/// a destination beyond `max_distance` is rejected with [`TeleportError::TooFar`].
pub fn validate_teleport_destination(
    origin: Vec3,
    destination: Vec3,
    max_distance: f32,
    snap: bool,
) -> Result<TeleportDestination, TeleportError> {
    if !origin.is_finite()
        || !destination.is_finite()
        || !max_distance.is_finite()
        || max_distance <= 0.0
    {
        return Err(TeleportError::InvalidInput);
    }
    let position = if snap {
        snap_to_block_surface(destination)
    } else {
        destination
    };
    if !position.is_finite() {
        return Err(TeleportError::InvalidInput);
    }
    let distance = (position - origin).length();
    if !distance.is_finite() {
        return Err(TeleportError::InvalidInput);
    }
    if distance > max_distance + 1e-4 {
        return Err(TeleportError::TooFar {
            distance,
            max_distance,
        });
    }
    Ok(TeleportDestination { position, distance })
}

fn resolve_teleport_hit(hit: TeleportHit) -> Result<Vec3, TeleportError> {
    if !hit.point.is_finite() {
        return Err(TeleportError::InvalidInput);
    }
    let surface_y = match hit.surface_y {
        Some(y) if y.is_finite() => y,
        Some(_) => return Err(TeleportError::InvalidInput),
        None => hit.point.y,
    };
    if !hit.landable || !hit.aabb_free {
        return Err(TeleportError::NotLandable);
    }
    Ok(Vec3::new(hit.point.x, surface_y, hit.point.z))
}

/// Computes Vivecraft's roll-corrected teleport launch axis.
///
/// `TeleportTracker.updateTeleportArc` builds `matrix4f4 = matrix4f * rotationZ(-roll)` and
/// takes `vector31 = matrix4f4.transform((0, 1, 0))`. With the aim rotation's local basis
/// columns `right` (local +X) and `up` (local +Y) in world space, this equals
/// `sin(roll) * right + cos(roll) * up`. `roll_radians` is the pose Euler roll converted to
/// radians. Non-finite basis/roll inputs are sanitized (invalid basis returns `Vec3::ZERO`,
/// non-finite roll acts as 0) and the result is normalized to a unit launch axis.
pub fn teleport_launch_axis(right: Vec3, up: Vec3, roll_radians: f32) -> Vec3 {
    if !right.is_finite() || !up.is_finite() {
        return Vec3::ZERO;
    }
    let roll = if roll_radians.is_finite() {
        roll_radians
    } else {
        0.0
    };
    let axis = right * roll.sin() + up * roll.cos();
    let length_squared = axis.length_squared();
    if axis.is_finite() && length_squared > f32::MIN_POSITIVE {
        axis / length_squared.sqrt()
    } else {
        Vec3::ZERO
    }
}

/// Traces the Vivecraft 1.17 teleport arc in world space.
///
/// Mirrors `TeleportTracker.updateTeleportArc` (`TeleportTracker.java:278-356`):
///
/// * at most 50 arc points (`origin` at index 0 plus up to 49 simulated steps),
/// * one step per 20 Hz tick (one step represents 0.05 s),
/// * launch velocity `launch_axis * 0.5` per step,
/// * acceleration `-launch_axis * 0.098` per step² added after every step, collinear
///   opposite to the launch axis (Vivecraft `vec32 = -vector31 * 0.098`, not world-down),
/// * step `j` is simulated only while `j * 4 > teleport_energy` is false, so the arc is cut
///   short when energy is insufficient (with zero energy the result is just `[origin]`).
///   As in Java, NaN or `+inf` energy never satisfies `>` and therefore simulates all 49
///   steps; `-inf` stops before the first step.
///
/// `launch_axis` is the roll-corrected axis from [`teleport_launch_axis`]
/// (`matrix4f4.transform((0, 1, 0))` in Vivecraft). No implicit floor is applied: the arc is
/// traced in full world space including negative Y. Invalid or zero axis returns `[origin]`;
/// a non-finite origin returns an empty vector.
pub fn teleport_arc_vivecraft(origin: Vec3, launch_axis: Vec3, teleport_energy: f32) -> Vec<Vec3> {
    if !origin.is_finite() {
        return Vec::new();
    }
    if !launch_axis.is_finite() || launch_axis.length_squared() <= f32::MIN_POSITIVE {
        return vec![origin];
    }
    let length = launch_axis.length();
    let axis = launch_axis / length;
    if !axis.is_finite() {
        return vec![origin];
    }
    let mut points = Vec::with_capacity(TELEPORT_ARC_MAX_STEPS);
    points.push(origin);
    let mut position = origin;
    let mut velocity = axis * TELEPORT_ARC_SPEED_PER_STEP;
    let acceleration = -axis * TELEPORT_ARC_GRAVITY_PER_STEP;
    for step in 1..TELEPORT_ARC_MAX_STEPS {
        if step as f32 * TELEPORT_ARC_ENERGY_PER_STEP > teleport_energy {
            break;
        }
        position += velocity;
        if !position.is_finite() {
            break;
        }
        points.push(position);
        velocity += acceleration;
    }
    points
}

/// Convenience form of [`teleport_arc_vivecraft`] that derives the roll-corrected launch axis
/// from the aim basis (`right`/`up`) and Euler `roll_radians` via [`teleport_launch_axis`].
pub fn teleport_arc_vivecraft_rolled(
    origin: Vec3,
    right: Vec3,
    up: Vec3,
    roll_radians: f32,
    teleport_energy: f32,
) -> Vec<Vec3> {
    teleport_arc_vivecraft(
        origin,
        teleport_launch_axis(right, up, roll_radians),
        teleport_energy,
    )
}

/// Traces the Vivecraft teleport arc and returns a validated destination at the reported surface.
///
/// The arc is [`teleport_arc_vivecraft`] (fixed 20 Hz step model, 0.5 blocks/step launch
/// velocity, `-0.098 * launch_axis` collisionless acceleration collinear to the launch axis,
/// cut by `teleport_energy`). `launch_axis` is the roll-corrected axis from
/// [`teleport_launch_axis`]. It is always ballistic and collision-driven: `collide` is called
/// for each segment `(previous, next)` in order and the first `Some(hit)` ends the arc. The
/// hit's real surface height is preserved without re-snapping: callbacks report partial-block
/// tops through `point.y` or [`TeleportHit::surface_y`]. A hit with a non-finite point or
/// surface returns [`TeleportError::InvalidInput`]; a hit that is not landable or whose
/// destination AABB is not free returns [`TeleportError::NotLandable`].
///
/// The collision callback is authoritative: if it never reports a hit (void, End, open air)
/// or the energy is too low for even one step, the plan returns [`TeleportError::NoSurface`].
/// The final destination is checked against `max_distance` with
/// [`validate_teleport_destination`] without snapping.
///
/// Vivecraft's `simulateFalling` option does not affect this function: it only controls
/// roomscale movement and roomscale trackers.
pub fn plan_teleport<F>(
    origin: Vec3,
    launch_axis: Vec3,
    max_distance: f32,
    teleport_energy: f32,
    mut collide: F,
) -> Result<TeleportDestination, TeleportError>
where
    F: FnMut(Vec3, Vec3) -> Option<TeleportHit>,
{
    if !origin.is_finite()
        || !launch_axis.is_finite()
        || launch_axis.length_squared() <= f32::MIN_POSITIVE
        || !max_distance.is_finite()
        || max_distance <= 0.0
    {
        return Err(TeleportError::InvalidInput);
    }
    let samples = teleport_arc_vivecraft(origin, launch_axis, teleport_energy);
    if samples.len() < 2 {
        return Err(TeleportError::NoSurface);
    }
    let mut landing = None;
    for pair in samples.windows(2) {
        if let Some(hit) = collide(pair[0], pair[1]) {
            landing = Some(resolve_teleport_hit(hit)?);
            break;
        }
    }
    let raw_destination = landing.ok_or(TeleportError::NoSurface)?;
    validate_teleport_destination(origin, raw_destination, max_distance, false)
}

/// Energy cost of a teleport of `distance` blocks (`distance * 4`).
pub fn teleport_energy_cost(distance: f32) -> f32 {
    if distance.is_finite() && distance > 0.0 {
        distance * TELEPORT_ENERGY_COST_PER_BLOCK
    } else {
        0.0
    }
}

/// Exhaustion added by a teleport of `distance` blocks (`distance / 16 * 1.2`).
pub fn teleport_exhaustion(distance: f32) -> f32 {
    if distance.is_finite() && distance > 0.0 {
        (distance / 16.0) * 1.2
    } else {
        0.0
    }
}

/// Rechargeable teleport energy meter.
///
/// Starts empty (`0`, matching `TeleportTracker.teleportEnergy`'s default) and recharges one
/// point per 20 Hz tick up to `100`. Vivecraft deducts `distance * 4` after a teleport without
/// clamping, so an over-budget landing can leave the meter negative until it recharges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeleportEnergy {
    energy: f32,
}

impl Default for TeleportEnergy {
    fn default() -> Self {
        Self { energy: 0.0 }
    }
}

/// Costs charged by Vivecraft's `TeleportTracker.doTeleportCallback`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeleportCost {
    /// Teleport energy deducted (`distance * 4`) or `0` when not charged.
    pub energy_spent: f32,
    /// Food exhaustion added (`distance / 16 * 1.2`) or `0` when limited survival is off.
    pub exhaustion: f32,
}

impl TeleportEnergy {
    /// Creates a meter with `energy` clamped to `0..=100`; non-finite values become `0`.
    pub fn new(energy: f32) -> Self {
        Self {
            energy: if energy.is_finite() {
                energy.clamp(0.0, TELEPORT_ENERGY_MAX)
            } else {
                0.0
            },
        }
    }

    pub fn energy(&self) -> f32 {
        self.energy
    }

    /// Remaining energy as a fraction clamped to `0..=1`.
    pub fn fraction(&self) -> f32 {
        (self.energy / TELEPORT_ENERGY_MAX).clamp(0.0, 1.0)
    }

    /// Whether the meter can pay for a teleport of `distance` blocks.
    pub fn can_afford(&self, distance: f32) -> bool {
        if !distance.is_finite() || distance < 0.0 {
            return false;
        }
        self.energy + 1e-4 >= teleport_energy_cost(distance)
    }

    /// Spends `distance * 4` energy for a valid distance, allowing the balance to go negative
    /// like Vivecraft's `teleportEnergy -= movementTeleportDistance * 4` (`apply_teleport_cost`
    /// models the same rules). Returns `false` (and changes nothing) only for a non-finite or
    /// negative distance; use [`Self::can_afford`] for a pre-check without clamping spending.
    pub fn spend(&mut self, distance: f32) -> bool {
        if !distance.is_finite() || distance < 0.0 {
            return false;
        }
        self.energy -= teleport_energy_cost(distance);
        true
    }

    /// Adds `amount` energy, capped at `100`.
    ///
    /// Negative energy left by an over-budget conservative teleport recharges toward `0..=100`
    /// rather than being clamped from below, matching Vivecraft's `if (energy < 100) ++energy`.
    pub fn recharge(&mut self, amount: f32) {
        if amount.is_finite() && amount > 0.0 {
            self.energy = (self.energy + amount).min(TELEPORT_ENERGY_MAX);
        }
    }

    /// Regenerates the 20 Hz tick recharge (`1` point) for one tick.
    pub fn recharge_tick(&mut self) {
        self.recharge(TELEPORT_ENERGY_RECHARGE_PER_TICK);
    }

    /// Regenerates energy for `dt` seconds at [`TELEPORT_ENERGY_RECHARGE_PER_S`].
    pub fn recharge_for(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            let amount = (dt * TELEPORT_ENERGY_RECHARGE_PER_S).min(TELEPORT_ENERGY_MAX);
            self.recharge(amount);
        }
    }

    /// Applies the post-teleport costs from `TeleportTracker.doTeleportCallback`:
    /// limited-survival mode adds food exhaustion `distance / 16 * 1.2`, and energy
    /// `distance * 4` is spent only when limited survival is on, the game mode has miss time
    /// (survival/adventure) and the Arc style is aiming. Returns the amounts actually applied.
    pub fn apply_teleport_cost(
        &mut self,
        distance: f32,
        limited_survival: bool,
        has_miss_time: bool,
        arc_aiming: bool,
    ) -> TeleportCost {
        if !limited_survival || !distance.is_finite() || distance <= 0.0 {
            return TeleportCost::default();
        }
        let exhaustion = teleport_exhaustion(distance);
        if has_miss_time && arc_aiming {
            let spent = teleport_energy_cost(distance);
            self.energy -= spent;
            TeleportCost {
                energy_spent: spent,
                exhaustion,
            }
        } else {
            TeleportCost {
                energy_spent: 0.0,
                exhaustion,
            }
        }
    }

    pub fn reset(&mut self) {
        self.energy = 0.0;
    }
}

/// Timestamped position history matching Vivecraft's `Vec3History` (`capacity = 450`).
///
/// Used by [`RunInPlaceTracker`] to compute `averageSpeed(0.33)` the same way
/// `RunTracker.doProcess` reads `MCVR.controllerHistory`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MotionHistory {
    samples: VecDeque<(f64, Vec3)>,
}

impl MotionHistory {
    /// Maximum number of retained samples (`Vec3History._capacity`).
    pub const CAPACITY: usize = 450;

    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a position at `time_s` seconds; non-finite samples are ignored.
    pub fn push(&mut self, time_s: f64, position: Vec3) {
        if !time_s.is_finite() || !position.is_finite() {
            return;
        }
        self.samples.push_back((time_s, position));
        if self.samples.len() > Self::CAPACITY {
            self.samples.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Latest sample position, if any.
    pub fn latest(&self) -> Option<Vec3> {
        self.samples.back().map(|&(_, position)| position)
    }

    /// Average speed over the samples within `window_s` seconds of `now_s`.
    ///
    /// Mirrors `Vec3History.averageSpeed`: walking backwards from the newest sample, stops at
    /// the first sample older than the window, then averages `distance / dt` over each
    /// consecutive pair inside the window. With fewer than two samples inside the window the
    /// result is `0`.
    pub fn average_speed(&self, now_s: f64, window_s: f32) -> f32 {
        if !now_s.is_finite() || !window_s.is_finite() || window_s < 0.0 {
            return 0.0;
        }
        let window = f64::from(window_s);
        let mut previous: Option<(f64, Vec3)> = None;
        let mut total = 0.0f64;
        let mut pairs = 0usize;
        for &(timestamp, position) in self.samples.iter().rev() {
            let age = now_s - timestamp;
            if age > window {
                break;
            }
            if age < 0.0 {
                continue;
            }
            if let Some((prev_time, prev_position)) = previous {
                let dt = prev_time - timestamp;
                if dt > 0.0 {
                    total += f64::from((prev_position - position).length()) / dt;
                    pairs += 1;
                }
            }
            previous = Some((timestamp, position));
        }
        if pairs == 0 {
            0.0
        } else {
            (total / pairs as f64) as f32
        }
    }
}

/// Output of one [`RunInPlaceTracker`] update.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunInPlaceOutput {
    /// Whether the run-in-place movement tracker is active and fed this update.
    pub active: bool,
    /// Normalized forward speed (`0` stopped, up to `1.0` full run-in-place speed).
    pub speed: f32,
    /// Movement yaw in degrees (`atan2(-direction.x, direction.z)` of the averaged hands).
    pub yaw_deg: f32,
}

/// Vivecraft `RunTracker` equivalent: run-in-place from controller swing history.
///
/// `RunTracker.doProcess` takes `controllerHistory[i].averageSpeed(0.33)` for both hands:
///
/// * when currently running, it stops if both hands average under `0.1`;
/// * when stopped, it starts only when both hands average at least `0.6`;
/// * it stops if the two hands differ by more than `0.5`;
/// * otherwise the direction is the yaw of the average of both controller directions and
///   the speed is `((d0 + d1) / 2) * 1.3`, clamped to `1.0` when above `0.1` (the Java
///   source contains a following `if (speed > 1.0) speed = 1.3` that is unreachable after
///   that clamp; this port preserves the observed `1.0` maximum).
///
/// Call [`Self::push`] with controller aim positions (timestamped, typically per 20 Hz tick)
/// and then [`Self::update`] with the current controller directions and active state.
/// The height-based [`crate::comfort::WalkInPlaceDetector`] remains as a Quest fallback.
///
/// Pending outside this pure crate: wiring `Horizon`'s game runtime to feed controller
/// position histories and select `free_move_mode` / teleport state per tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunInPlaceTracker {
    histories: [MotionHistory; 2],
    speed: f64,
    yaw_deg: f64,
}

impl RunInPlaceTracker {
    /// History window used by `RunTracker` for controller swing speed (`0.33 s`).
    pub const WINDOW_S: f32 = 0.33;
    /// Stop threshold when currently running (`both < 0.1`).
    pub const STOP_BELOW_SPEED: f64 = 0.1;
    /// Start threshold when stopped (`both < 0.6` stays stopped).
    pub const START_SPEED: f64 = 0.6;
    /// Maximum allowed hand-speed difference (`> 0.5` stops).
    pub const MAX_HAND_DIFFERENCE: f64 = 0.5;

    pub fn new() -> Self {
        Self::default()
    }

    /// Appends controller aim positions (left/first and right/second) at `time_s` seconds.
    pub fn push(&mut self, time_s: f64, left_position: Vec3, right_position: Vec3) {
        self.histories[0].push(time_s, left_position);
        self.histories[1].push(time_s, right_position);
    }

    /// Access the two controller position histories (index 0 left/first, 1 right/second).
    pub fn histories(&self) -> &[MotionHistory; 2] {
        &self.histories
    }

    /// Clears stored swing histories and speed to the initial stopped state.
    pub fn clear(&mut self) {
        self.histories[0].clear();
        self.histories[1].clear();
        self.speed = 0.0;
        self.yaw_deg = 0.0;
    }

    /// Resets run speed like `RunTracker.reset` (direction is preserved).
    pub fn reset(&mut self) {
        self.speed = 0.0;
    }

    /// Current normalized run-in-place speed (`0` stopped).
    pub fn speed(&self) -> f32 {
        self.speed as f32
    }

    /// Current movement yaw in degrees.
    pub fn yaw_deg(&self) -> f32 {
        self.yaw_deg as f32
    }

    /// Processes controller swing history and directions at `now_s`.
    ///
    /// `active` mirrors `RunTracker.isActive` (free move enabled, not seated,
    /// `vrFreeMoveMode == RUN_IN_PLACE`, alive, on ground and not climbing/aiming a bow).
    /// When inactive the speed is cleared and the tracker reports stopped.
    pub fn update(
        &mut self,
        now_s: f64,
        left_direction: Vec3,
        right_direction: Vec3,
        active: bool,
    ) -> RunInPlaceOutput {
        if !active {
            self.speed = 0.0;
            return self.output(false);
        }
        let d0 = f64::from(self.histories[0].average_speed(now_s, Self::WINDOW_S));
        let d1 = f64::from(self.histories[1].average_speed(now_s, Self::WINDOW_S));
        if self.speed > 0.0 {
            if d0 < Self::STOP_BELOW_SPEED && d1 < Self::STOP_BELOW_SPEED {
                self.speed = 0.0;
                return self.output(true);
            }
        } else if d0 < Self::START_SPEED && d1 < Self::START_SPEED {
            self.speed = 0.0;
            return self.output(true);
        }
        if (d0 - d1).abs() > Self::MAX_HAND_DIFFERENCE {
            self.speed = 0.0;
        } else {
            let average_direction = (left_direction + right_direction) * 0.5;
            if average_direction.is_finite() {
                self.yaw_deg = f64::from(
                    (-average_direction.x)
                        .atan2(average_direction.z)
                        .to_degrees(),
                );
            }
            let mut speed = (d0 + d1) / 2.0 * 1.3;
            if speed > 0.1 {
                speed = 1.0;
            }
            if speed > 1.0 {
                speed = 1.3;
            }
            self.speed = speed;
        }
        self.output(true)
    }

    fn output(&self, active: bool) -> RunInPlaceOutput {
        RunInPlaceOutput {
            active,
            speed: self.speed as f32,
            yaw_deg: self.yaw_deg as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() <= eps, "{a} != {b} (eps {eps})");
    }

    fn assert_vec_close(a: Vec3, b: Vec3, eps: f32) {
        assert!((a - b).length() <= eps, "{a:?} != {b:?} (eps {eps})");
    }

    #[test]
    fn gaze_is_projected_onto_the_horizontal_plane() {
        let yaw_90 = crate::math::look_direction(90f32.to_radians(), 0.5);
        let projected = horizontal_gaze_direction(yaw_90).expect("horizontal component");
        assert_close(projected.length(), 1.0, 1e-6);
        assert_close(projected.y, 0.0, 1e-6);
        // Yaw 90° looks west (-X).
        assert_vec_close(projected, Vec3::new(-1.0, 0.0, 0.0), 1e-6);
        // Looking straight up or down has no heading.
        assert_eq!(horizontal_gaze_direction(Vec3::Y), None);
        assert_eq!(horizontal_gaze_direction(Vec3::NEG_Y), None);
        assert_eq!(horizontal_gaze_direction(Vec3::ZERO), None);
        assert_eq!(horizontal_gaze_direction(Vec3::NAN), None);

        // Facing +Z (yaw 0): forward is +Z and strafe right is west (-X).
        let forward = planar_move_direction([0.0, 1.0], Vec3::Z);
        assert_vec_close(forward, Vec3::Z, 1e-6);
        let right = planar_move_direction([1.0, 0.0], Vec3::Z);
        assert_vec_close(right, Vec3::NEG_X, 1e-6);
        // Analog magnitude is preserved and oversized input is clamped to the unit circle.
        let analog = planar_move_direction([0.0, 0.5], Vec3::Z);
        assert_vec_close(analog, Vec3::Z * 0.5, 1e-6);
        let diagonal = planar_move_direction([1.0, 1.0], Vec3::Z);
        assert_close(diagonal.length(), 1.0, 1e-6);
        assert_eq!(planar_move_direction([0.0, 1.0], Vec3::NEG_Y), Vec3::ZERO);
        assert_eq!(planar_move_direction([f32::NAN, 1.0], Vec3::Z), Vec3::ZERO);
    }

    #[test]
    fn movement_accelerates_and_decelerates_smoothly() {
        let config = LocomotionConfig {
            walk_speed: 4.0,
            sprint_speed: 6.0,
            acceleration: 8.0,
            deceleration: 10.0,
            auto_sprint: false,
            sprint_threshold: 0.9,
            free_move_mode: FreeMoveMode::Controller,
            analog_movement: true,
        };
        let mut state = LocomotionState::new();
        let dt = 0.1;
        // First step from rest: velocity rises by accel * dt.
        let first = state.step([0.0, 1.0], Vec3::Z, false, &config, dt);
        assert_vec_close(first.velocity, Vec3::Z * 0.8, 1e-5);
        assert_vec_close(first.displacement, Vec3::Z * 0.04, 1e-5);
        assert_close(first.speed(), 0.8, 1e-5);
        // Continue accelerating until the walk speed cap.
        let mut last_speed = first.speed();
        for _ in 0..20 {
            let step = state.step([0.0, 1.0], Vec3::Z, false, &config, dt);
            assert!(step.speed() >= last_speed - 1e-5);
            assert!(step.speed() <= 4.0 + 1e-5);
            last_speed = step.speed();
        }
        assert_close(state.speed(), 4.0, 1e-4);
        // Direction follows the projected gaze: facing west (-X), forward moves -X.
        let mut west = LocomotionState::new();
        let gaze = Vec3::new(-1.0, -0.8, 0.0);
        for _ in 0..20 {
            west.step([0.0, 1.0], gaze, false, &config, dt);
        }
        assert_vec_close(west.velocity(), Vec3::new(-4.0, 0.0, 0.0), 1e-4);

        // Releasing input decelerates by decel * dt and stops exactly at rest.
        let before = state.speed();
        let slowed = state.step([0.0, 0.0], Vec3::Z, false, &config, dt);
        assert_close(slowed.speed(), before - 1.0, 1e-4);
        assert!(slowed.displacement.z > 0.0);
        for _ in 0..10 {
            state.step([0.0, 0.0], Vec3::Z, false, &config, dt);
        }
        assert_eq!(state.velocity(), Vec3::ZERO);
        // Invalid dt and stick values are safe.
        let paused = state.step([f32::NAN, 1.0], Vec3::Z, false, &config, 0.1);
        assert_eq!(paused.velocity, Vec3::ZERO);
        assert_eq!(paused.displacement, Vec3::ZERO);
        // Put the state in motion, then compare freezing on invalid dt vs decelerating on a
        // valid dt with the same input.
        let moving_step = state.step([0.0, 1.0], Vec3::Z, false, &config, dt);
        assert_close(moving_step.speed(), 0.8, 1e-5);
        let before = state.velocity();
        let heading_before = state.heading();
        let paused = state.step([0.0, 0.0], Vec3::NEG_X, false, &config, 0.0);
        assert_eq!(paused.displacement, Vec3::ZERO);
        assert_eq!(paused.velocity, before);
        assert_eq!(state.heading(), heading_before);
        for invalid_dt in [f32::NAN, -0.1, f32::NEG_INFINITY, f32::INFINITY] {
            let paused = state.step([0.0, 0.0], Vec3::NEG_X, false, &config, invalid_dt);
            assert_eq!(paused.displacement, Vec3::ZERO);
            assert_eq!(paused.velocity, before);
            assert_eq!(
                state.heading(),
                heading_before,
                "invalid dt {invalid_dt} mutated heading"
            );
        }
        // A valid step with zero input decelerates (not freezes) and updates the heading.
        let moving = state.step([0.0, 0.0], Vec3::NEG_X, false, &config, dt);
        assert!(moving.displacement.length() > 0.0);
        assert!(moving.speed() < before.length() - 1e-4);
        assert_vec_close(state.heading(), Vec3::NEG_X, 1e-6);
    }

    #[test]
    fn reversing_direction_uses_deceleration_rate() {
        let config = LocomotionConfig {
            walk_speed: 4.0,
            sprint_speed: 6.0,
            acceleration: 100.0,
            deceleration: 10.0,
            auto_sprint: false,
            sprint_threshold: 0.9,
            free_move_mode: FreeMoveMode::Controller,
            analog_movement: true,
        };
        let mut state = LocomotionState::new();
        let forward = state.step([0.0, 1.0], Vec3::Z, false, &config, 0.1);
        assert_vec_close(forward.velocity, Vec3::Z * 4.0, 1e-5);
        // Reversing from +Z 4 with backward input slows at deceleration (10), not
        // acceleration (100): speed drops by decel * dt = 1.
        let reverse = state.step([0.0, -1.0], Vec3::Z, false, &config, 0.1);
        assert_vec_close(reverse.velocity, Vec3::Z * 3.0, 1e-4);
    }

    #[test]
    fn sprint_uses_auto_threshold_or_held_binding() {
        let mut config = LocomotionConfig {
            walk_speed: 4.0,
            sprint_speed: 6.0,
            acceleration: 100.0,
            deceleration: 100.0,
            auto_sprint: true,
            sprint_threshold: 0.9,
            free_move_mode: FreeMoveMode::Controller,
            analog_movement: true,
        };
        assert!(!wants_sprint([0.0, 0.5], false, &config));
        assert!(!wants_sprint([0.0, 0.89], false, &config));
        assert!(wants_sprint([0.0, 0.9], false, &config));
        // Threshold is compared on the raw forward axis, independent of strafe magnitude.
        assert!(wants_sprint([0.9, 0.9], false, &config));
        assert!(wants_sprint([0.0, 0.2], true, &config));
        // Sprint does not apply while moving backwards.
        assert!(!wants_sprint([0.0, -1.0], true, &config));
        config.auto_sprint = false;
        assert!(!wants_sprint([0.0, 1.0], false, &config));
        assert!(wants_sprint([0.0, 1.0], true, &config));

        config.auto_sprint = true;
        let mut state = LocomotionState::new();
        for _ in 0..30 {
            state.step([0.0, 1.0], Vec3::Z, false, &config, 0.05);
        }
        assert_close(state.speed(), 6.0, 1e-4);

        // Auto-sprint at the threshold sets forwardImpulse=1.0 (full speed), not 0.9*6.
        let mut threshold_sprint = LocomotionState::new();
        for _ in 0..30 {
            let step = threshold_sprint.step([0.0, 0.9], Vec3::Z, false, &config, 0.05);
            assert!(step.sprinting);
        }
        assert_close(threshold_sprint.speed(), 6.0, 1e-4);

        // Below the threshold the analog forward impulse is divided by 0.9
        // (VivecraftMovementInput.java:184): 0.8 / 0.9 * walk_speed.
        let mut walk = LocomotionState::new();
        for _ in 0..30 {
            walk.step([0.0, 0.8], Vec3::Z, false, &config, 0.05);
        }
        assert_close(walk.speed(), 4.0 * (0.8 / 0.9), 1e-4);
        // Sprint held gives the sprint cap even with the auto-sprint off.
        config.auto_sprint = false;
        let mut held = LocomotionState::new();
        let step = held.step([0.0, 1.0], Vec3::Z, true, &config, 0.1);
        assert!(step.sprinting);
        assert_close(step.speed(), 6.0, 1e-4);

        // Digital movement mode quantizes axes by >0.5 / <-0.5 and keeps raw threshold.
        config.auto_sprint = true;
        let input_config = crate::input::InputConfig {
            deadzone: 0.15,
            ..crate::input::InputConfig::default()
        };
        let frame = crate::input::VrInputFrame {
            left_stick: [0.0, 0.9],
            ..Default::default()
        };
        let mut from_frame = LocomotionState::new();
        for _ in 0..30 {
            from_frame.step_from_input(&input_config, &frame, Vec3::Z, false, &config, 0.05);
        }
        // Deadzoned movement_axes would be ~0.882 (< 0.9), but raw axes keep the threshold
        // and auto-sprint sets forwardImpulse=1.0 for full sprint speed.
        assert_close(from_frame.speed(), 6.0, 1e-4);

        config.analog_movement = false;
        let mut digital = LocomotionState::new();
        for _ in 0..30 {
            digital.step([0.0, 0.6], Vec3::Z, false, &config, 0.05);
        }
        assert_close(digital.speed(), 4.0, 1e-4);
        let mut digital_zero = LocomotionState::new();
        for _ in 0..30 {
            digital_zero.step([0.0, 0.5], Vec3::Z, false, &config, 0.05);
        }
        assert_eq!(digital_zero.speed(), 0.0);

        let mut sanitized = LocomotionConfig {
            walk_speed: 100.0,
            sprint_speed: 0.1,
            acceleration: f32::NAN,
            deceleration: 0.0,
            auto_sprint: true,
            sprint_threshold: 9.0,
            free_move_mode: FreeMoveMode::RunInPlace,
            analog_movement: false,
        };
        sanitized.sanitize();
        assert_eq!(sanitized.walk_speed, 10.0);
        assert_eq!(sanitized.sprint_speed, 10.0);
        assert_eq!(sanitized.acceleration, DEFAULT_ACCELERATION);
        assert_eq!(sanitized.deceleration, 0.5);
        assert_eq!(sanitized.sprint_threshold, 1.0);
        assert_eq!(sanitized.max_speed(false), 10.0);
        assert_eq!(sanitized.max_speed(true), 10.0);
        assert_eq!(sanitized.free_move_mode, FreeMoveMode::RunInPlace);
        assert!(!sanitized.analog_movement);
    }

    #[test]
    fn free_move_mode_and_run_in_place_activation_match_vivecraft() {
        let config = LocomotionConfig::default();
        assert_eq!(config.free_move_mode, FreeMoveMode::Controller);
        assert!(config.analog_movement);
        assert_eq!(FreeMoveMode::default(), FreeMoveMode::Controller);
        for (raw, expected) in [
            ("controller", FreeMoveMode::Controller),
            (" CONTROLLER ", FreeMoveMode::Controller),
            ("hmd", FreeMoveMode::Hmd),
            ("run_in_place", FreeMoveMode::RunInPlace),
            ("room", FreeMoveMode::Room),
        ] {
            assert_eq!(FreeMoveMode::from_name(raw), Some(expected));
        }
        assert_eq!(FreeMoveMode::from_name("unknown"), None);
        assert_eq!(FreeMoveMode::RunInPlace.as_str(), "run_in_place");
        // Only RUN_IN_PLACE with free move enabled and not seated activates RunTracker.
        assert!(!config.run_in_place_active(true, false));
        let mut run = LocomotionConfig {
            free_move_mode: FreeMoveMode::RunInPlace,
            ..LocomotionConfig::default()
        };
        assert!(run.run_in_place_active(true, false));
        assert!(!run.run_in_place_active(false, false));
        assert!(!run.run_in_place_active(true, true));
        run.free_move_mode = FreeMoveMode::Hmd;
        assert!(!run.run_in_place_active(true, false));
        // Serde accepts snake_case names.
        let parsed: LocomotionConfig =
            serde_json::from_str(r#"{"free_move_mode":"run_in_place","analog_movement":false}"#)
                .expect("valid free move config");
        assert_eq!(parsed.free_move_mode, FreeMoveMode::RunInPlace);
        assert!(!parsed.analog_movement);
    }

    #[test]
    fn vertical_gaze_keeps_last_heading() {
        let config = LocomotionConfig {
            acceleration: 100.0,
            deceleration: 100.0,
            auto_sprint: false,
            ..LocomotionConfig::default()
        };
        let mut state = LocomotionState::new();
        // Establish a west heading, then look straight down.
        state.step([0.0, 1.0], Vec3::NEG_X, false, &config, 0.1);
        assert_vec_close(state.heading(), Vec3::NEG_X, 1e-6);
        for _ in 0..10 {
            state.step([0.0, 1.0], Vec3::NEG_Y, false, &config, 0.05);
        }
        assert_vec_close(state.heading(), Vec3::NEG_X, 1e-6);
        assert!(state.velocity().x < 0.0);
        assert_close(state.velocity().z, 0.0, 1e-6);
        state.reset();
        assert_eq!(state.velocity(), Vec3::ZERO);
        assert_eq!(state.heading(), Vec3::Z);
    }

    #[test]
    fn snap_to_block_surface_lifts_to_the_block_top() {
        assert_vec_close(
            snap_to_block_surface(Vec3::new(10.25, 63.2, -3.7)),
            Vec3::new(10.25, 64.0, -3.7),
            1e-6,
        );
        // An exact top face stays put (including tiny float overshoot).
        assert_vec_close(
            snap_to_block_surface(Vec3::new(0.0, 64.0, 0.0)),
            Vec3::new(0.0, 64.0, 0.0),
            1e-6,
        );
        assert_vec_close(
            snap_to_block_surface(Vec3::new(0.0, 64.00005, 0.0)),
            Vec3::new(0.0, 64.0, 0.0),
            1e-6,
        );
        // Slightly more than the old 1e-4 tolerance above a full face stays on that face.
        assert_vec_close(
            snap_to_block_surface(Vec3::new(0.0, 64.0002, 0.0)),
            Vec3::new(0.0, 64.0, 0.0),
            1e-6,
        );
        assert_eq!(snap_to_block_surface(Vec3::new(0.0, 0.0, 0.0)).y, 0.0);
        assert_eq!(
            snap_to_block_surface(Vec3::new(f32::NAN, 0.0, 0.0)),
            Vec3::ZERO
        );
        assert_vec_close(
            snap_to_block_center(Vec3::new(10.25, 63.2, -3.7)),
            Vec3::new(10.5, 64.0, -3.5),
            1e-6,
        );
        assert_eq!(snap_to_block_center(Vec3::NAN), Vec3::ZERO);
    }

    #[test]
    fn destination_validation_checks_distance_and_snaps() {
        let origin = Vec3::new(0.0, 64.0, 0.0);
        let dest = validate_teleport_destination(origin, Vec3::new(3.2, 63.2, 4.7), 10.0, true)
            .expect("in range");
        assert_vec_close(dest.position, Vec3::new(3.2, 64.0, 4.7), 1e-6);
        assert_close(dest.distance, (3.2f32 * 3.2 + 4.7f32 * 4.7).sqrt(), 1e-4);
        // Without snapping the raw destination and distance are kept.
        let raw = validate_teleport_destination(origin, Vec3::new(1.0, 63.2, 0.0), 10.0, false)
            .expect("in range");
        assert_eq!(raw.position, Vec3::new(1.0, 63.2, 0.0));
        // Beyond the maximum distance is rejected with the measured values.
        let error = validate_teleport_destination(origin, Vec3::new(20.0, 64.0, 0.0), 10.0, true)
            .expect_err("too far");
        match error {
            TeleportError::TooFar {
                distance,
                max_distance,
            } => {
                assert_close(distance, 20.0, 1e-4);
                assert_eq!(max_distance, 10.0);
            }
            other => panic!("unexpected error {other:?}"),
        }
        assert_eq!(
            validate_teleport_destination(origin, Vec3::NAN, 10.0, true),
            Err(TeleportError::InvalidInput)
        );
        assert_eq!(
            validate_teleport_destination(origin, origin, 0.0, true),
            Err(TeleportError::InvalidInput)
        );
    }

    #[test]
    fn teleport_launch_axis_and_collinear_gravity_match_vivecraft() {
        let right = Vec3::X;
        let up = Vec3::Y;
        // With zero roll, matrix4f * rotationZ(0) * (0,1,0) is the aim up column.
        assert_vec_close(teleport_launch_axis(right, up, 0.0), Vec3::Y, 1e-6);
        // rotationZ(-roll) * (0,1,0) = (sin(roll), cos(roll), 0).
        assert_vec_close(
            teleport_launch_axis(right, up, std::f32::consts::FRAC_PI_2),
            Vec3::X,
            1e-6,
        );
        assert_vec_close(
            teleport_launch_axis(right, up, -std::f32::consts::FRAC_PI_2),
            Vec3::NEG_X,
            1e-6,
        );
        assert_eq!(teleport_launch_axis(Vec3::NAN, up, 0.0), Vec3::ZERO);
        // Non-finite roll falls back to 0 (no roll correction).
        assert_vec_close(teleport_launch_axis(right, up, f32::NAN), Vec3::Y, 1e-6);
        // Rolled arc convenience uses the same axis.
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let direct = teleport_arc_vivecraft(
            origin,
            teleport_launch_axis(right, up, std::f32::consts::FRAC_PI_2),
            100.0,
        );
        let rolled =
            teleport_arc_vivecraft_rolled(origin, right, up, std::f32::consts::FRAC_PI_2, 100.0);
        assert_eq!(rolled, direct);
        for (a, b) in rolled.iter().zip(direct.iter()) {
            assert_vec_close(*a, *b, 1e-6);
        }

        // A horizontal launch axis keeps Y constant and decelerates along the launch axis
        // (`acceleration = -axis * 0.098`), exactly like Vivecraft's `vec32 = -vector31 * f`.
        let axis = Vec3::Z;
        let points = teleport_arc_vivecraft(origin, axis, TELEPORT_ENERGY_MAX);
        assert_eq!(points.len(), 26);
        for (index, point) in points.iter().enumerate() {
            let step = index as f32;
            let expected = 0.5 * step - 0.098 * step * (step - 1.0) / 2.0;
            assert_close(point.y, origin.y, 1e-5);
            assert_close(point.x, origin.x, 1e-5);
            assert_close(point.z, origin.z + expected, 1e-4);
        }
        // Tilted axis: gravity is collinear, so there is no orthogonal component.
        let tilted = Vec3::new(0.3, 0.8, -0.5).normalize();
        let tilted_points = teleport_arc_vivecraft(origin, tilted, 40.0);
        for (index, point) in tilted_points.iter().enumerate() {
            let step = index as f32;
            let scalar = 0.5 * step - 0.098 * step * (step - 1.0) / 2.0;
            let expected = origin + tilted * scalar;
            assert_vec_close(*point, expected, 1e-4);
        }
    }

    #[test]
    fn teleport_arc_vivecraft_matches_step_constants() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let direction = Vec3::Z;
        // Full energy (100) allows j=1..=25 because j*4 <= 100; 26 arc points including origin.
        let full = teleport_arc_vivecraft(origin, direction, TELEPORT_ENERGY_MAX);
        assert_eq!(full.len(), 26);
        assert_eq!(full[0], origin);
        // Energy gates each step before it is simulated: 4/step cutoff (j * 4 > energy).
        assert_eq!(teleport_arc_vivecraft(origin, direction, 0.0).len(), 1);
        assert_eq!(teleport_arc_vivecraft(origin, direction, 3.9).len(), 1);
        assert_eq!(teleport_arc_vivecraft(origin, direction, 4.0).len(), 2);
        assert_eq!(teleport_arc_vivecraft(origin, direction, 7.9).len(), 2);
        assert_eq!(teleport_arc_vivecraft(origin, direction, 8.0).len(), 3);
        // With plenty of energy the arc is capped at 50 points (origin + 49 steps).
        let capped = teleport_arc_vivecraft(origin, direction, 10_000.0);
        assert_eq!(capped.len(), TELEPORT_ARC_MAX_STEPS);
        let last = *capped.last().expect("capped arc");
        let expected_last = origin.z + 49.0 * 0.5 - 0.098 * 49.0 * 48.0 / 2.0;
        assert_close(last.z, expected_last, 1e-3);

        // Java's `!(j * 4 > energy)` never breaks for NaN or +inf, so all 49 steps run;
        // -inf breaks before step 1.
        assert_eq!(
            teleport_arc_vivecraft(origin, direction, f32::NAN).len(),
            TELEPORT_ARC_MAX_STEPS
        );
        assert_eq!(
            teleport_arc_vivecraft(origin, direction, f32::INFINITY).len(),
            TELEPORT_ARC_MAX_STEPS
        );
        assert_eq!(
            teleport_arc_vivecraft(origin, direction, f32::NEG_INFINITY).len(),
            1
        );

        // Vertical and invalid inputs are safe.
        let up = teleport_arc_vivecraft(origin, Vec3::Y, 100.0);
        assert!(up[1].y > origin.y);
        assert_eq!(
            teleport_arc_vivecraft(origin, Vec3::ZERO, 100.0),
            vec![origin]
        );
        assert!(teleport_arc_vivecraft(Vec3::NAN, direction, 100.0).is_empty());
    }

    #[test]
    fn teleport_plan_handles_impact_floor_and_rejection() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let direction = Vec3::Z;
        let max_distance = 10.0;
        let energy = TELEPORT_ENERGY_MAX;

        // A landable surface hit in the first segment keeps its real height.
        let plan = plan_teleport(origin, direction, max_distance, energy, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 0.4, next.z), true))
        })
        .expect("landable surface");
        assert_eq!(plan.position.y, 0.4);
        assert!(plan.position.z >= 0.5);
        assert!(plan.distance <= max_distance);

        // A non-landable hit (lava, cactus, ...) is rejected.
        let rejected = plan_teleport(origin, direction, max_distance, energy, |_, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(next, false))
        });
        assert_eq!(rejected, Err(TeleportError::NotLandable));

        // No callback hit means there is no surface; there is no implicit y = 0 floor.
        let void = plan_teleport(origin, direction, max_distance, energy, |_, _| None);
        assert_eq!(void, Err(TeleportError::NoSurface));

        // Aiming upward into empty space never reaches a surface.
        let sky = plan_teleport(
            origin,
            Vec3::new(0.0, 1.0, 1.0),
            max_distance,
            energy,
            |_, _| None,
        );
        assert_eq!(sky, Err(TeleportError::NoSurface));

        // Invalid inputs are rejected without panicking.
        assert_eq!(
            plan_teleport(origin, Vec3::ZERO, max_distance, energy, |_, _| None),
            Err(TeleportError::InvalidInput)
        );
        assert_eq!(
            plan_teleport(
                Vec3::new(f32::NAN, 0.0, 0.0),
                direction,
                max_distance,
                energy,
                |_, _| None
            ),
            Err(TeleportError::InvalidInput)
        );
        assert_eq!(
            plan_teleport(origin, direction, 0.0, energy, |_, _| None),
            Err(TeleportError::InvalidInput)
        );
    }

    #[test]
    fn teleport_plan_accepts_negative_y_and_void_returns_no_surface() {
        let origin = Vec3::new(0.0, -20.0, 0.0);
        let energy = TELEPORT_ENERGY_MAX;
        let plan = plan_teleport(origin, Vec3::Z, 10.0, energy, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, -18.5, next.z), true))
        })
        .expect("negative origin landing");
        assert_close(plan.position.y, -18.5, 1e-5);

        // Origin exactly on y = 0 and at the world bottom are both valid.
        let zero = plan_teleport(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::Z,
            5.0,
            energy,
            |_prev, next| {
                (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 0.0, next.z), true))
            },
        )
        .expect("y = 0 origin");
        assert_eq!(zero.position.y, 0.0);
        let bottom = plan_teleport(
            Vec3::new(0.0, -63.0, 0.0),
            Vec3::Z,
            5.0,
            energy,
            |_prev, next| {
                (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, -63.0, next.z), true))
            },
        )
        .expect("negative-y bedrock landing");
        assert_eq!(bottom.position.y, -63.0);

        // Void and End columns never fall back to a magic floor.
        assert_eq!(
            plan_teleport(origin, Vec3::Z, 10.0, energy, |_, _| None),
            Err(TeleportError::NoSurface)
        );
        assert_eq!(
            plan_teleport(
                Vec3::new(0.0, 5.0, 0.0),
                Vec3::NEG_Y,
                20.0,
                energy,
                |_, _| None
            ),
            Err(TeleportError::NoSurface)
        );
    }

    #[test]
    fn teleport_plan_preserves_surface_height_and_checks_aabb() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let direction = Vec3::Z;
        let max_distance = 80.0;
        let energy = TELEPORT_ENERGY_MAX;
        let cases = [
            (
                "slab",
                TeleportHit::new(Vec3::new(0.0, 0.5, 4.0), true),
                0.5,
            ),
            (
                "stairs",
                TeleportHit::new(Vec3::new(0.0, 0.5, 4.0), true),
                0.5,
            ),
            (
                "snow",
                TeleportHit::new(Vec3::new(0.0, 0.125, 4.0), true),
                0.125,
            ),
            (
                "water",
                TeleportHit::new(Vec3::new(0.0, 0.875, 4.0), true),
                0.875,
            ),
            (
                "barely above full face",
                TeleportHit::new(Vec3::new(0.0, 64.0002, 4.0), true),
                64.0002,
            ),
            (
                "explicit surface on wall hit",
                TeleportHit::new(Vec3::new(0.0, 1.2, 4.0), true).with_surface_y(1.5),
                1.5,
            ),
        ];
        for (label, hit, expected_y) in cases {
            let plan = plan_teleport(origin, direction, max_distance, energy, |_prev, next| {
                (next.z >= 0.5).then_some(hit)
            })
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
            assert_close(plan.position.y, expected_y, 1e-5);
        }

        // Non-finite hit points are invalid input even when the hit is not landable.
        for point in [
            Vec3::new(f32::NAN, 0.0, 0.5),
            Vec3::new(0.0, f32::INFINITY, 0.5),
        ] {
            let result = plan_teleport(origin, direction, max_distance, energy, |_prev, next| {
                (next.z >= 0.5).then_some(TeleportHit::new(point, false))
            });
            assert_eq!(result, Err(TeleportError::InvalidInput));
        }
        // A non-finite explicit surface is also invalid input.
        let bad_surface = plan_teleport(origin, direction, max_distance, energy, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(next, true).with_surface_y(f32::NAN))
        });
        assert_eq!(bad_surface, Err(TeleportError::InvalidInput));
        // Blocked destination AABB is rejected instead of teleporting inside blocks.
        let blocked = plan_teleport(origin, direction, max_distance, energy, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(next, true).with_aabb_free(false))
        });
        assert_eq!(blocked, Err(TeleportError::NotLandable));
    }

    #[test]
    fn teleport_plan_collides_through_steps_and_stops_at_first_hit() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let mut segments = 0usize;
        let plan = plan_teleport(origin, Vec3::Z, 20.0, TELEPORT_ENERGY_MAX, |_prev, next| {
            segments += 1;
            (next.z >= 1.2).then_some(TeleportHit::new(Vec3::new(next.x, 1.0, next.z), true))
        })
        .expect("third arc step hits the surface");
        assert_eq!(segments, 3, "collision must stop after the first hit");
        assert_close(plan.position.z, 1.206, 1e-2);
        assert_close(plan.position.y, 1.0, 1e-5);
    }

    #[test]
    fn teleport_plan_cuts_arc_when_energy_is_insufficient_and_requires_collision() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        // No energy: not even one step is simulated, so no collision is queried.
        let mut segments = 0usize;
        let empty = plan_teleport(origin, Vec3::Z, 10.0, 0.0, |_prev, _next| {
            segments += 1;
            Some(TeleportHit::new(origin, true))
        });
        assert_eq!(empty, Err(TeleportError::NoSurface));
        assert_eq!(segments, 0);
        // Energy 8 allows steps j=1 and j=2 (j*4 <= 8); no hit is NoSurface.
        let mut segments = 0usize;
        let short = plan_teleport(origin, Vec3::Z, 10.0, 8.0, |_prev, _next| {
            segments += 1;
            None
        });
        assert_eq!(short, Err(TeleportError::NoSurface));
        assert_eq!(segments, 2);
        // Energy 16 allows step j=4 (z = 1.412) where the callback lands.
        let landed = plan_teleport(origin, Vec3::Z, 10.0, 16.0, |_prev, next| {
            (next.z >= 1.4).then_some(TeleportHit::new(Vec3::new(next.x, origin.y, next.z), true))
        })
        .expect("energy reaches the surface");
        assert!(landed.position.z >= 1.4 - 1e-5);
    }

    #[test]
    fn teleport_plan_enforces_max_distance_after_surface_resolution() {
        let origin = Vec3::new(0.0, 1.6, 0.0);
        // Hit the first arc segment at a high block top, pushing 3D distance past the limit.
        let result = plan_teleport(origin, Vec3::Z, 5.0, TELEPORT_ENERGY_MAX, |_prev, next| {
            (next.z >= 0.5).then_some(TeleportHit::new(Vec3::new(next.x, 8.4, next.z), true))
        });
        assert!(
            matches!(result, Err(TeleportError::TooFar { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn teleport_energy_starts_empty_recharges_per_tick_and_spends_by_rules() {
        assert_close(teleport_energy_cost(5.0), 20.0, 1e-6);
        assert_eq!(teleport_energy_cost(-1.0), 0.0);
        assert_eq!(teleport_energy_cost(f32::NAN), 0.0);
        assert_close(teleport_exhaustion(16.0), 1.2, 1e-6);
        assert_eq!(teleport_exhaustion(-1.0), 0.0);
        assert_eq!(TELEPORT_ENERGY_RECHARGE_PER_TICK, 1.0);
        assert_eq!(TELEPORT_ENERGY_RECHARGE_PER_S, 20.0);

        let mut energy = TeleportEnergy::default();
        assert_eq!(energy.energy(), 0.0);
        assert_eq!(energy.fraction(), 0.0);
        assert!(!energy.can_afford(0.1));
        energy.recharge_tick();
        assert_close(energy.energy(), 1.0, 1e-6);
        // 20 ticks of recharge (1 second) restore 20 energy.
        for _ in 0..19 {
            energy.recharge_tick();
        }
        assert_close(energy.energy(), 20.0, 1e-4);
        energy.recharge_for(1.0);
        assert_close(energy.energy(), 40.0, 1e-4);

        let mut full = TeleportEnergy::new(100.0);
        assert_eq!(full.energy(), TELEPORT_ENERGY_MAX);
        assert_eq!(full.fraction(), 1.0);
        assert!(full.can_afford(25.0));
        assert!(!full.can_afford(25.1));
        assert!(!full.can_afford(f32::NAN));
        // spend() deducts unconditionally and can leave a negative balance, matching
        // Vivecraft's `teleportEnergy -= distance * 4` (no can_afford gate/clamp).
        assert!(full.spend(10.0));
        assert_close(full.energy(), 60.0, 1e-4);
        assert!(full.spend(20.0));
        assert_close(full.energy(), -20.0, 1e-4);
        assert!(!full.spend(f32::NAN));
        assert!(!full.spend(-1.0));
        assert_close(full.energy(), -20.0, 1e-4);
        full.recharge_for(1.0);
        assert_close(full.energy(), 0.0, 1e-4);
        // A huge dt clamps the recharge amount before it can overflow to infinity.
        let mut drained = TeleportEnergy::new(10.0);
        drained.recharge_for(f32::MAX);
        assert_eq!(drained.energy(), TELEPORT_ENERGY_MAX);
        full.recharge(1000.0);
        assert_eq!(full.energy(), TELEPORT_ENERGY_MAX);
        assert_eq!(TeleportEnergy::new(f32::NAN).energy(), 0.0);
        assert_eq!(TeleportEnergy::new(200.0).energy(), TELEPORT_ENERGY_MAX);
        full.reset();
        assert_eq!(full.energy(), 0.0);

        // doTeleportCallback rules: exhaustion only under limited survival; energy cost
        // only when limited survival && hasMissTime && arcAiming.
        let mut meter = TeleportEnergy::new(100.0);
        let cost = meter.apply_teleport_cost(5.0, true, true, true);
        assert_close(cost.energy_spent, 20.0, 1e-6);
        assert_close(cost.exhaustion, 5.0 / 16.0 * 1.2, 1e-6);
        assert_close(meter.energy(), 80.0, 1e-4);
        // Creative (no miss time) adds exhaustion but spends no energy.
        let cost = meter.apply_teleport_cost(5.0, true, false, true);
        assert_eq!(cost.energy_spent, 0.0);
        assert!(cost.exhaustion > 0.0);
        assert_close(meter.energy(), 80.0, 1e-4);
        // Non-arc style spends no energy (exhaustion still applies).
        let cost = meter.apply_teleport_cost(5.0, true, true, false);
        assert_eq!(cost.energy_spent, 0.0);
        assert!(cost.exhaustion > 0.0);
        // Limited survival off: neither cost applies.
        let cost = meter.apply_teleport_cost(5.0, false, true, true);
        assert_eq!(cost, TeleportCost::default());
        assert_close(meter.energy(), 80.0, 1e-4);
        // Invalid distances charge nothing.
        assert_eq!(
            meter.apply_teleport_cost(f32::NAN, true, true, true),
            TeleportCost::default()
        );
        assert_eq!(
            meter.apply_teleport_cost(-1.0, true, true, true),
            TeleportCost::default()
        );
        // Over-budget landings can leave Vivecraft's meter negative until recharged.
        let mut negative = TeleportEnergy::new(10.0);
        let cost = negative.apply_teleport_cost(10.0, true, true, true);
        assert_close(cost.energy_spent, 40.0, 1e-6);
        assert_close(negative.energy(), -30.0, 1e-4);
        assert_eq!(negative.fraction(), 0.0);
        negative.recharge_tick();
        assert_close(negative.energy(), -29.0, 1e-4);
        negative.recharge_for(10.0);
        assert_close(negative.energy(), 71.0, 1e-4);
        negative.recharge_for(10.0);
        assert_eq!(negative.energy(), TELEPORT_ENERGY_MAX);
    }

    #[test]
    fn motion_history_and_run_in_place_tracker_match_run_tracker() {
        // MotionHistory mirrors Vec3History.averageSpeed over a time window.
        let mut history = MotionHistory::new();
        assert_eq!(history.average_speed(1.0, 0.33), 0.0);
        assert!(history.is_empty());
        history.push(0.0, Vec3::new(0.0, 0.0, 0.0));
        history.push(0.1, Vec3::new(0.1, 0.0, 0.0));
        history.push(0.2, Vec3::new(0.2, 0.0, 0.0));
        assert_close(history.average_speed(0.2, 0.33), 1.0, 1e-5);
        assert_eq!(history.latest(), Some(Vec3::new(0.2, 0.0, 0.0)));
        // At t=0.6 the previous sample (0.2) is outside the 0.33 s window -> <2 samples.
        history.push(0.6, Vec3::new(0.6, 0.0, 0.0));
        assert_eq!(history.average_speed(0.6, 0.33), 0.0);
        // At now=0.3 the samples 0.0/0.1/0.2 are all inside the window.
        history.push(1.0, Vec3::new(1.0, 0.0, 0.0));
        assert_close(history.average_speed(0.3, 0.33), 1.0, 1e-5);
        // Future samples (t=1.0) are ignored in the same calculation.
        assert_close(history.average_speed(0.2, 0.33), 1.0, 1e-5);
        history.push(f64::NAN, Vec3::ZERO);
        history.push(1.1, Vec3::NAN);
        assert_eq!(history.len(), 5);
        for index in 0..500 {
            history.push(2.0 + f64::from(index) * 0.01, Vec3::ZERO);
        }
        assert_eq!(history.len(), MotionHistory::CAPACITY);
        history.clear();
        assert!(history.is_empty());

        let direction = Vec3::new(-1.0, 0.0, 0.0);
        let mut tracker = RunInPlaceTracker::new();
        let feed =
            |tracker: &mut RunInPlaceTracker, start: f64, left_speed: f32, right_speed: f32| {
                tracker.push(start, Vec3::ZERO, Vec3::ZERO);
                tracker.push(
                    start + 0.1,
                    Vec3::new(left_speed * 0.1, 0.0, 0.0),
                    Vec3::new(right_speed * 0.1, 0.0, 0.0),
                );
            };

        // Below 0.6 from rest stays stopped.
        feed(&mut tracker, 0.0, 0.3, 0.3);
        let out = tracker.update(0.1, direction, direction, true);
        assert!(out.active);
        assert_eq!(out.speed, 0.0);

        // Both hands above 0.6 start at the clamped full speed (1.0, not 1.3).
        tracker.clear();
        feed(&mut tracker, 0.0, 0.7, 0.7);
        let out = tracker.update(0.1, direction, direction, true);
        assert_close(out.speed, 1.0, 1e-6);
        assert_close(out.yaw_deg, 90.0, 1e-4);

        // While running, speeds between 0.1 and 0.6 keep running (no new 0.6 start gate);
        // both below 0.1 stops.
        tracker.clear();
        feed(&mut tracker, 0.0, 0.7, 0.7);
        assert_close(
            tracker.update(0.1, direction, direction, true).speed,
            1.0,
            1e-6,
        );
        tracker.push(1.0, Vec3::ZERO, Vec3::ZERO);
        tracker.push(1.1, Vec3::new(0.03, 0.0, 0.0), Vec3::new(0.03, 0.0, 0.0));
        assert_close(
            tracker.update(1.1, direction, direction, true).speed,
            1.0,
            1e-6,
        );
        tracker.push(2.0, Vec3::ZERO, Vec3::ZERO);
        tracker.push(2.1, Vec3::new(0.005, 0.0, 0.0), Vec3::new(0.005, 0.0, 0.0));
        assert_eq!(tracker.update(2.1, direction, direction, true).speed, 0.0);

        // A hand-speed difference above 0.5 stops; equal directions give yaw.
        tracker.clear();
        feed(&mut tracker, 0.0, 1.0, 0.2);
        let out = tracker.update(0.1, Vec3::Z, Vec3::Z, true);
        assert_eq!(out.speed, 0.0);
        // Inactive clears speed and reports inactive.
        tracker.clear();
        feed(&mut tracker, 0.0, 0.7, 0.7);
        let out = tracker.update(0.1, Vec3::Z, Vec3::Z, false);
        assert!(!out.active);
        assert_eq!(out.speed, 0.0);
        // Yaw from averaged controller directions: two opposite x components cancel to +Z.
        tracker.clear();
        feed(&mut tracker, 0.0, 0.7, 0.7);
        let out = tracker.update(
            0.1,
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(-1.0, 0.0, 1.0),
            true,
        );
        assert_close(out.yaw_deg, 0.0, 1e-4);
        // reset() preserves yaw but stops speed; clear() resets histories and yaw.
        tracker.reset();
        assert_eq!(tracker.speed(), 0.0);
        assert_close(tracker.yaw_deg(), 0.0, 1e-4);
    }
}
