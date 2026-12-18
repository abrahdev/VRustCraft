//! Locomotion: gaze-relative movement, smooth acceleration, sprint and teleport policies.
//!
//! This module is written clean-room from the public behavior documented in
//! `docs/vr/VIVECRAFT-REFERENCE.md`; it uses only pure math and callbacks so the game layer
//! can query blocks and reroute movement through its existing routes.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::comfort::teleport_arc_world;

/// Default walking speed in blocks per second (vanilla walking speed).
pub const DEFAULT_WALK_SPEED: f32 = 4.317;
/// Default sprinting speed in blocks per second (vanilla sprint speed).
pub const DEFAULT_SPRINT_SPEED: f32 = 5.612;
/// Default smoothing acceleration in blocks per second squared.
pub const DEFAULT_ACCELERATION: f32 = 16.0;
/// Default smoothing deceleration in blocks per second squared.
pub const DEFAULT_DECELERATION: f32 = 24.0;
/// Default forward stick deflection that triggers auto-sprint.
pub const DEFAULT_SPRINT_THRESHOLD: f32 = 0.9;

/// Maximum teleport energy reserve.
pub const TELEPORT_ENERGY_MAX: f32 = 100.0;
/// Energy spent per block crossed by a teleport.
pub const TELEPORT_ENERGY_COST_PER_BLOCK: f32 = 4.0;
/// Energy regenerated per second while not teleporting.
pub const TELEPORT_ENERGY_RECHARGE_PER_S: f32 = 20.0;
/// Exhaustion gained per block crossed by a teleport (`distance / 16 * 1.2`).
pub const TELEPORT_EXHAUSTION_PER_BLOCK: f32 = 1.2 / 16.0;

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
    /// Trigger sprint automatically when the stick is pushed fully forward.
    pub auto_sprint: bool,
    /// Forward stick deflection at which auto-sprint engages.
    pub sprint_threshold: f32,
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
/// and the forward deflection reaches `sprint_threshold`.
pub fn wants_sprint(input: [f32; 2], sprint_held: bool, config: &LocomotionConfig) -> bool {
    let mut config = *config;
    config.sanitize();
    let forward = sanitize_stick(input)[1];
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
    /// `input` is the deadzoned stick reading `[strafe right, forward]`. Its direction is
    /// rotated into the horizontal gaze frame and its magnitude scales the target speed.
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
        let input = sanitize_stick(input);
        let forward = self.heading;
        let right = forward.cross(Vec3::Y);
        let wish = forward * input[1] + right * input[0];
        let wish = if wish.is_finite() { wish } else { Vec3::ZERO };
        let moving = wish.length_squared() > 0.0;
        let sprinting = moving && wants_sprint(input, sprint_held, &config);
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

/// Traces a teleport arc and returns a validated destination at the reported surface.
///
/// The arc is sampled in world space with [`crate::comfort::teleport_arc_world`] (no implicit
/// `y = 0` floor, so origins below sea level including negative Y are valid) and the `collide`
/// callback is called for each segment `(previous, next)` in order; the first `Some(hit)` ends
/// the arc. The hit's real surface height is preserved without re-snapping: callbacks report
/// partial-block tops through `point.y` or [`TeleportHit::surface_y`]. A hit with a non-finite
/// point or surface returns [`TeleportError::InvalidInput`]; a hit that is not landable or
/// whose destination AABB is not free returns [`TeleportError::NotLandable`].
///
/// The collision callback is authoritative: if it never reports a hit (void, End, open air)
/// the plan returns [`TeleportError::NoSurface`]. The final destination is checked against
/// `max_distance` with [`validate_teleport_destination`] without snapping.
pub fn plan_teleport<F>(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    gravity: f32,
    dt: f32,
    mut collide: F,
) -> Result<TeleportDestination, TeleportError>
where
    F: FnMut(Vec3, Vec3) -> Option<TeleportHit>,
{
    if !origin.is_finite()
        || !direction.is_finite()
        || direction.length_squared() <= f32::MIN_POSITIVE
        || !max_distance.is_finite()
        || max_distance <= 0.0
    {
        return Err(TeleportError::InvalidInput);
    }
    let gravity = if gravity.is_finite() && gravity > 0.0 {
        gravity
    } else {
        9.8
    };
    let samples = teleport_arc_world(origin, direction, max_distance, gravity, dt);
    if samples.len() < 2 {
        return Err(TeleportError::InvalidInput);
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

/// Traces a horizontal teleport ray with no gravity or floor requirement.
///
/// Used by [`crate::config::ComfortConfig::teleport_plan`] when `simulate_falling` is off:
/// `direction` is projected onto the horizontal plane, the ray runs at `origin.y` for
/// `max_distance`, and the callback is called for each segment. When the callback reports a
/// hit its validation rules match [`plan_teleport`] (the flat destination still keeps
/// `origin.y`); when it reports none, the endpoint at `max_distance` is validated. A vertical
/// direction has no horizontal projection and returns [`TeleportError::InvalidInput`].
pub(crate) fn plan_flat_teleport<F>(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    dt: f32,
    mut collide: F,
) -> Result<TeleportDestination, TeleportError>
where
    F: FnMut(Vec3, Vec3) -> Option<TeleportHit>,
{
    if !origin.is_finite() || !max_distance.is_finite() || max_distance <= 0.0 {
        return Err(TeleportError::InvalidInput);
    }
    let Some(flat) = horizontal_gaze_direction(direction) else {
        return Err(TeleportError::InvalidInput);
    };
    let samples = teleport_arc_world(origin, flat, max_distance, 0.0, dt);
    if samples.len() < 2 {
        return Err(TeleportError::InvalidInput);
    }
    let mut landing = None;
    for pair in samples.windows(2) {
        if let Some(hit) = collide(pair[0], pair[1]) {
            let resolved = resolve_teleport_hit(hit)?;
            landing = Some(Vec3::new(resolved.x, origin.y, resolved.z));
            break;
        }
    }
    let destination = if let Some(position) = landing {
        position
    } else {
        let last = *samples.last().expect("checked at least two samples");
        Vec3::new(last.x, origin.y, last.z)
    };
    validate_teleport_destination(origin, destination, max_distance, false)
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

/// Rechargeable teleport energy meter (`0..=100`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeleportEnergy {
    energy: f32,
}

impl Default for TeleportEnergy {
    fn default() -> Self {
        Self {
            energy: TELEPORT_ENERGY_MAX,
        }
    }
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

    /// Remaining energy as a fraction `0..=1`.
    pub fn fraction(&self) -> f32 {
        self.energy / TELEPORT_ENERGY_MAX
    }

    /// Whether the meter can pay for a teleport of `distance` blocks.
    pub fn can_afford(&self, distance: f32) -> bool {
        if !distance.is_finite() || distance < 0.0 {
            return false;
        }
        self.energy + 1e-4 >= teleport_energy_cost(distance)
    }

    /// Spends the teleport cost, returning `false` (and changing nothing) if it is too costly.
    pub fn spend(&mut self, distance: f32) -> bool {
        if !self.can_afford(distance) {
            return false;
        }
        self.energy = (self.energy - teleport_energy_cost(distance)).max(0.0);
        true
    }

    /// Adds `amount` energy, clamped to `0..=100`.
    pub fn recharge(&mut self, amount: f32) {
        if amount.is_finite() && amount > 0.0 {
            self.energy = (self.energy + amount).clamp(0.0, TELEPORT_ENERGY_MAX);
        }
    }

    /// Regenerates energy for `dt` seconds at [`TELEPORT_ENERGY_RECHARGE_PER_S`].
    pub fn recharge_for(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            let amount = (dt * TELEPORT_ENERGY_RECHARGE_PER_S).min(TELEPORT_ENERGY_MAX);
            self.recharge(amount);
        }
    }

    pub fn reset(&mut self) {
        self.energy = TELEPORT_ENERGY_MAX;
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
        };
        assert!(!wants_sprint([0.0, 0.5], false, &config));
        assert!(!wants_sprint([0.0, 0.89], false, &config));
        assert!(wants_sprint([0.0, 0.9], false, &config));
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
        // Below the threshold walks at walk speed.
        let mut walk = LocomotionState::new();
        for _ in 0..30 {
            walk.step([0.0, 0.8], Vec3::Z, false, &config, 0.05);
        }
        assert_close(walk.speed(), 3.2, 1e-4);
        // Sprint held gives the sprint cap even with the auto-sprint off.
        config.auto_sprint = false;
        let mut held = LocomotionState::new();
        let step = held.step([0.0, 1.0], Vec3::Z, true, &config, 0.1);
        assert!(step.sprinting);
        assert_close(step.speed(), 6.0, 1e-4);

        let mut sanitized = LocomotionConfig {
            walk_speed: 100.0,
            sprint_speed: 0.1,
            acceleration: f32::NAN,
            deceleration: 0.0,
            auto_sprint: true,
            sprint_threshold: 9.0,
        };
        sanitized.sanitize();
        assert_eq!(sanitized.walk_speed, 10.0);
        assert_eq!(sanitized.sprint_speed, 10.0);
        assert_eq!(sanitized.acceleration, DEFAULT_ACCELERATION);
        assert_eq!(sanitized.deceleration, 0.5);
        assert_eq!(sanitized.sprint_threshold, 1.0);
        assert_eq!(sanitized.max_speed(false), 10.0);
        assert_eq!(sanitized.max_speed(true), 10.0);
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
    fn teleport_plan_handles_impact_floor_and_rejection() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let direction = Vec3::Z;
        let max_distance = 10.0;
        let gravity = 9.8;
        let dt = 1.0 / 60.0;

        // A landable surface hit in the first segment at/after z = 4 keeps its real height.
        let plan = plan_teleport(
            origin,
            direction,
            max_distance,
            gravity,
            dt,
            |_prev, next| {
                (next.z >= 4.0).then_some(TeleportHit::new(Vec3::new(next.x, 0.4, next.z), true))
            },
        )
        .expect("landable surface");
        assert_eq!(plan.position.y, 0.4);
        assert!(plan.position.z >= 4.0);
        assert!(plan.distance <= max_distance);

        // A non-landable hit (lava, cactus, ...) is rejected.
        let rejected = plan_teleport(origin, direction, max_distance, gravity, dt, |_, next| {
            (next.z >= 2.0).then_some(TeleportHit::new(next, false))
        });
        assert_eq!(rejected, Err(TeleportError::NotLandable));

        // No callback hit means there is no surface; there is no implicit y = 0 floor.
        let void = plan_teleport(origin, direction, max_distance, gravity, dt, |_, _| None);
        assert_eq!(void, Err(TeleportError::NoSurface));

        // Aiming upward into empty space never reaches a surface.
        let sky = plan_teleport(
            origin,
            Vec3::new(0.0, 1.0, 1.0),
            max_distance,
            gravity,
            dt,
            |_, _| None,
        );
        assert_eq!(sky, Err(TeleportError::NoSurface));

        // Invalid inputs are rejected without panicking.
        assert_eq!(
            plan_teleport(origin, Vec3::ZERO, max_distance, gravity, dt, |_, _| None),
            Err(TeleportError::InvalidInput)
        );
        assert_eq!(
            plan_teleport(
                Vec3::new(f32::NAN, 0.0, 0.0),
                direction,
                max_distance,
                gravity,
                dt,
                |_, _| None
            ),
            Err(TeleportError::InvalidInput)
        );
        assert_eq!(
            plan_teleport(origin, direction, 0.0, gravity, dt, |_, _| None),
            Err(TeleportError::InvalidInput)
        );
    }

    #[test]
    fn teleport_plan_accepts_negative_y_and_void_returns_no_surface() {
        let origin = Vec3::new(0.0, -20.0, 0.0);
        let plan = plan_teleport(origin, Vec3::Z, 10.0, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z >= 3.0).then_some(TeleportHit::new(Vec3::new(next.x, -18.5, next.z), true))
        })
        .expect("negative origin landing");
        assert_close(plan.position.y, -18.5, 1e-5);
        assert!(plan.position.z >= 3.0);

        // Origin exactly on y = 0 and at the world bottom are both valid.
        let zero = plan_teleport(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::Z,
            5.0,
            9.8,
            1.0 / 60.0,
            |_prev, next| {
                (next.z >= 1.0).then_some(TeleportHit::new(Vec3::new(next.x, 0.0, next.z), true))
            },
        )
        .expect("y = 0 origin");
        assert_eq!(zero.position.y, 0.0);
        let bottom = plan_teleport(
            Vec3::new(0.0, -63.0, 0.0),
            Vec3::Z,
            5.0,
            9.8,
            1.0 / 60.0,
            |_prev, next| {
                (next.z >= 1.0).then_some(TeleportHit::new(Vec3::new(next.x, -63.0, next.z), true))
            },
        )
        .expect("negative-y bedrock landing");
        assert_eq!(bottom.position.y, -63.0);

        // Void and End columns never fall back to a magic floor.
        assert_eq!(
            plan_teleport(origin, Vec3::Z, 10.0, 9.8, 1.0 / 60.0, |_, _| None),
            Err(TeleportError::NoSurface)
        );
        assert_eq!(
            plan_teleport(
                Vec3::new(0.0, 5.0, 0.0),
                Vec3::NEG_Y,
                20.0,
                9.8,
                1.0 / 60.0,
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
        let gravity = 9.8;
        let dt = 1.0 / 60.0;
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
            let plan = plan_teleport(
                origin,
                direction,
                max_distance,
                gravity,
                dt,
                |_prev, next| (next.z >= 4.0).then_some(hit),
            )
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
            assert_close(plan.position.y, expected_y, 1e-5);
        }

        // Non-finite hit points are invalid input even when the hit is not landable.
        for point in [
            Vec3::new(f32::NAN, 0.0, 4.0),
            Vec3::new(0.0, f32::INFINITY, 4.0),
        ] {
            let result = plan_teleport(
                origin,
                direction,
                max_distance,
                gravity,
                dt,
                |_prev, next| (next.z >= 4.0).then_some(TeleportHit::new(point, false)),
            );
            assert_eq!(result, Err(TeleportError::InvalidInput));
        }
        // A non-finite explicit surface is also invalid input.
        let bad_surface = plan_teleport(
            origin,
            direction,
            max_distance,
            gravity,
            dt,
            |_prev, next| {
                (next.z >= 4.0).then_some(TeleportHit::new(next, true).with_surface_y(f32::NAN))
            },
        );
        assert_eq!(bad_surface, Err(TeleportError::InvalidInput));
        // Blocked destination AABB is rejected instead of teleporting inside blocks.
        let blocked = plan_teleport(
            origin,
            direction,
            max_distance,
            gravity,
            dt,
            |_prev, next| {
                (next.z >= 4.0).then_some(TeleportHit::new(next, true).with_aabb_free(false))
            },
        );
        assert_eq!(blocked, Err(TeleportError::NotLandable));
    }

    #[test]
    fn teleport_plan_with_tiny_dt_does_not_skip_arc_collisions() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        let plan = plan_teleport(origin, Vec3::Z, 12.0, 9.8, 1e-7, |_prev, next| {
            (next.z >= 4.0 && next.z <= 4.1)
                .then_some(TeleportHit::new(Vec3::new(next.x, 1.0, next.z), true))
        })
        .expect("tiny-dt arc finds the intermediate surface");
        assert!(plan.position.z >= 4.0 - 1e-4);
        assert!(plan.position.z <= 4.1 + 1e-2);
        assert_eq!(plan.position.y, 1.0);
    }

    #[test]
    fn teleport_plan_keeps_tiny_and_millimeter_scale_segments() {
        let origin = Vec3::new(0.0, 2.0, 0.0);
        // With a 1 mm arc and tiny dt, adjacent segments are ~1e-7 blocks; the intermediate
        // collision must still be visited instead of being deduplicated away.
        let plan = plan_teleport(origin, Vec3::Z, 1e-3, 9.8, 1e-9, |_prev, next| {
            (next.z >= 1.05e-7 && next.z <= 3.0e-7)
                .then_some(TeleportHit::new(Vec3::new(next.x, origin.y, next.z), true))
        })
        .expect("dense millimeter-scale arc finds the intermediate collision");
        assert!(plan.position.z >= 1.05e-7 && plan.position.z <= 3.0e-7);

        // A tiny max distance still produces a multi-sample arc: no hit is NoSurface and a
        // hit lands instead of returning InvalidInput.
        let missing = plan_teleport(
            Vec3::new(0.0, 1.6, 0.0),
            Vec3::Z,
            1e-9,
            9.8,
            1.0 / 60.0,
            |_, _| None,
        );
        assert_eq!(missing, Err(TeleportError::NoSurface));
        let hit = plan_teleport(origin, Vec3::Z, 1e-9, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z > 0.0).then_some(TeleportHit::new(Vec3::new(next.x, origin.y, next.z), true))
        })
        .expect("tiny max distance landing");
        assert!(hit.position.z > 0.0 && hit.position.z <= 1e-9);
    }

    #[test]
    fn teleport_plan_enforces_max_distance_after_surface_resolution() {
        let origin = Vec3::new(0.0, 1.6, 0.0);
        // Aim upward so the arc reaches its horizontal range limit before falling.
        let direction = Vec3::new(0.0, 1.0, 1.0);
        // Hit near the end at a high block top, pushing 3D distance past the limit.
        let result = plan_teleport(origin, direction, 5.0, 9.8, 1.0 / 60.0, |_prev, next| {
            (next.z >= 3.5).then_some(TeleportHit::new(Vec3::new(next.x, 8.4, next.z), true))
        });
        assert!(
            matches!(result, Err(TeleportError::TooFar { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn teleport_energy_and_exhaustion() {
        assert_close(teleport_energy_cost(5.0), 20.0, 1e-6);
        assert_eq!(teleport_energy_cost(-1.0), 0.0);
        assert_eq!(teleport_energy_cost(f32::NAN), 0.0);
        assert_close(teleport_exhaustion(16.0), 1.2, 1e-6);
        assert_eq!(teleport_exhaustion(-1.0), 0.0);

        let mut energy = TeleportEnergy::default();
        assert_eq!(energy.energy(), TELEPORT_ENERGY_MAX);
        assert_eq!(energy.fraction(), 1.0);
        assert!(energy.can_afford(25.0));
        assert!(!energy.can_afford(25.1));
        assert!(!energy.can_afford(f32::NAN));
        assert!(energy.spend(10.0));
        assert_close(energy.energy(), 60.0, 1e-4);
        assert!(!energy.spend(20.0));
        assert_close(energy.energy(), 60.0, 1e-4);
        energy.recharge_for(1.0);
        assert_close(energy.energy(), 80.0, 1e-4);
        // A huge dt clamps the recharge amount before it can overflow to infinity.
        let mut drained = TeleportEnergy::new(10.0);
        drained.recharge_for(f32::MAX);
        assert_eq!(drained.energy(), TELEPORT_ENERGY_MAX);
        energy.recharge(1000.0);
        assert_eq!(energy.energy(), TELEPORT_ENERGY_MAX);
        assert_eq!(TeleportEnergy::new(f32::NAN).energy(), 0.0);
        assert_eq!(TeleportEnergy::new(200.0).energy(), TELEPORT_ENERGY_MAX);
        energy.reset();
        assert_eq!(energy.energy(), TELEPORT_ENERGY_MAX);
    }
}
