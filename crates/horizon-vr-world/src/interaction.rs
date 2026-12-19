//! VR world-interaction state machine.
//!
//! [`InteractMachine`] turns the active hand's analog trigger/grip values into a small
//! state machine (`Idle`, `Placing`, `Breaking`, `Using`) with hysteresis, placement and
//! break cooldowns, adjacent-face placement (`block + normal`), simple AABB overlap
//! checks against the player and entities, and held use/placement repetition. It emits
//! at most one [`WorldAction`] per tick for the gameplay adapter to translate into
//! `Game` calls.
//!
//! # T4 MVP mining model
//!
//! This crate intentionally models mining as a fixed, configurable
//! [`InteractConfig::break_hold_time`] hold followed by a single [`WorldAction::Break`]
//! and a configurable [`InteractConfig::break_cooldown`] before another trigger press
//! may start breaking. It does not simulate vanilla per-block hardness, tools, cracks or
//! continuous multi-block mining; the gameplay adapter translates each `Break` through
//! `Game`'s vanilla-aware block-breaking path (hardness, harvest checks, protection and
//! networking) and can set `break_hold_time` from the targeted block if desired. Holding
//! the trigger after a break does not auto-repeat; releasing and pressing again after
//! the cooldown starts a fresh hold.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::raycast::RayHit;

/// Default analog press threshold for trigger/grip.
pub const DEFAULT_PRESS_THRESHOLD: f32 = 0.5;
/// Default analog release threshold for trigger/grip.
pub const DEFAULT_RELEASE_THRESHOLD: f32 = 0.4;
/// Default T4 MVP seconds the trigger must be held before a [`WorldAction::Break`] is
/// emitted. This is a configurable hold-time proxy, not vanilla block hardness.
pub const DEFAULT_BREAK_HOLD_TIME: f32 = 0.25;
/// Default cooldown in seconds after a successful block placement (vanilla right-click
/// delay is four ticks, about 0.2 s).
pub const DEFAULT_PLACE_COOLDOWN: f32 = 0.2;
/// Default interval in seconds between repeated item/block uses while grip is held
/// (vanilla right-click delay is four ticks, about 0.2 s).
pub const DEFAULT_USE_INTERVAL: f32 = 0.2;
/// Default cooldown in seconds after a successful block break before another trigger
/// press may start breaking again.
pub const DEFAULT_BREAK_COOLDOWN: f32 = 0.35;

const COOLDOWN_EPSILON: f32 = 1.0e-6;
/// Smallest release threshold so a threshold clamped to zero still releases on 0.
const MIN_RELEASE_THRESHOLD: f32 = 1.0e-3;

/// State of the active-hand interaction machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractState {
    #[default]
    Idle,
    Placing,
    Breaking,
    Using,
}

/// A world mutation/use the gameplay adapter should execute.
///
/// * `Use(block)` targets an existing block from the raycast.
/// * `UseItem` uses the held item in the air when there is no block target (eating,
///   bow, shield, etc.).
///
/// `block` for [`WorldAction::Place`] is always the targeted block position from the
/// raycast. For [`WorldAction::Place`], `pos` is the adjacent cell computed as
/// `block + normal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldAction {
    Break([i32; 3]),
    Place { block: [i32; 3], pos: [i32; 3] },
    Use([i32; 3]),
    UseItem,
}

/// Analog trigger and grip values for the active hand (`0..=1`; invalid values count as 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GestureInput {
    pub trigger: f32,
    pub grip: f32,
}

impl GestureInput {
    pub fn new(trigger: f32, grip: f32) -> Self {
        Self { trigger, grip }
    }
}

/// Edges and resulting held state from one hysteresis update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GestureEdges {
    pub pressed: bool,
    pub released: bool,
    pub held: bool,
}

/// Press/release hysteresis for one analog button (trigger or grip).
///
/// A value at or above the press threshold latches `held`; while held, the value must
/// drop below the release threshold to release. Values between the two thresholds
/// therefore keep the previous state without chattering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GestureHysteresis {
    held: bool,
}

impl GestureHysteresis {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn reset(&mut self) {
        self.held = false;
    }

    /// Feeds one analog sample and returns the edge/held result.
    ///
    /// `value` is clamped to `0..=1` (non-finite is 0). The press threshold is clamped to
    /// `0.01..=1` and the release threshold to `0.001..=press * 0.9`, so release stays
    /// strictly positive and below press, and a value resting on the press threshold cannot
    /// alternate.
    pub fn update(
        &mut self,
        value: f32,
        press_threshold: f32,
        release_threshold: f32,
    ) -> GestureEdges {
        let value = sanitize_analog(value);
        let (press, release) = sanitize_thresholds(press_threshold, release_threshold);
        let was_held = self.held;
        self.held = if was_held {
            value >= release
        } else {
            value >= press
        };
        GestureEdges {
            pressed: !was_held && self.held,
            released: was_held && !self.held,
            held: self.held,
        }
    }
}

/// Configuration for [`InteractMachine`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractConfig {
    pub press_threshold: f32,
    pub release_threshold: f32,
    /// T4 MVP fixed hold duration before emitting [`WorldAction::Break`], in seconds.
    pub break_hold_time: f32,
    /// Cooldown in seconds between placements while grip is held (also gates a fresh
    /// grip press after a placement).
    pub place_cooldown: f32,
    /// Interval in seconds between uses while grip is held (also gates a fresh grip
    /// press after a use).
    pub use_interval: f32,
    /// Whether grip with no block target emits [`WorldAction::UseItem`] (using the held
    /// item in the air, e.g. eating or drawing a bow). Disable to require a block target.
    pub allow_item_use: bool,
    /// Cooldown in seconds after a successful break before another trigger press may
    /// start breaking.
    pub break_cooldown: f32,
}

impl Default for InteractConfig {
    fn default() -> Self {
        Self {
            press_threshold: DEFAULT_PRESS_THRESHOLD,
            release_threshold: DEFAULT_RELEASE_THRESHOLD,
            break_hold_time: DEFAULT_BREAK_HOLD_TIME,
            place_cooldown: DEFAULT_PLACE_COOLDOWN,
            use_interval: DEFAULT_USE_INTERVAL,
            allow_item_use: true,
            break_cooldown: DEFAULT_BREAK_COOLDOWN,
        }
    }
}

impl InteractConfig {
    /// Clamps thresholds and replaces invalid durations with safe defaults.
    pub fn sanitize(&mut self) {
        let (press, release) = sanitize_thresholds(self.press_threshold, self.release_threshold);
        self.press_threshold = press;
        self.release_threshold = release;
        self.break_hold_time = sanitize_non_negative(self.break_hold_time, DEFAULT_BREAK_HOLD_TIME);
        self.place_cooldown = sanitize_non_negative(self.place_cooldown, DEFAULT_PLACE_COOLDOWN);
        self.use_interval = sanitize_non_negative(self.use_interval, DEFAULT_USE_INTERVAL);
        self.break_cooldown = sanitize_non_negative(self.break_cooldown, DEFAULT_BREAK_COOLDOWN);
    }

    /// Sanitized copy of this configuration.
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }
}

/// Axis-aligned bounding box in world space (blocks/metres), stored in `f64` so blocks
/// beyond `2^24` keep their unit extent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Aabb {
    /// Builds a finite axis-aligned box from two opposite corners (order is normalized).
    pub fn new(a: impl Into<DVec3>, b: impl Into<DVec3>) -> Self {
        let a = sanitize_dvec3(a.into());
        let b = sanitize_dvec3(b.into());
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    /// The full unit cube of a block position.
    pub fn block(pos: [i32; 3]) -> Self {
        let min = DVec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]));
        Self {
            min,
            max: min + DVec3::ONE,
        }
    }

    /// A player/entity box standing on `feet` with horizontal `width` and vertical `height`.
    ///
    /// Invalid dimensions fall back to the vanilla player defaults (width `0.6`, height
    /// `1.8`). The box is centered horizontally on `feet` and extends upward. Arithmetic is
    /// done in `f64` so finite `f32` inputs near `f32::MAX` cannot overflow to infinity.
    pub fn player(feet: impl Into<DVec3>, width: f32, height: f32) -> Self {
        let feet = sanitize_dvec3(feet.into());
        let width = if width.is_finite() && width >= 0.0 {
            width
        } else {
            0.6
        };
        let height = if height.is_finite() && height >= 0.0 {
            height
        } else {
            1.8
        };
        let half = f64::from(width) * 0.5;
        let height = f64::from(height);
        Self {
            min: feet - DVec3::new(half, 0.0, half),
            max: feet + DVec3::new(half, height, half),
        }
    }

    /// Strict overlap test: boxes touching only on a boundary do not intersect.
    pub fn intersects(&self, other: &Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
            && self.min.z < other.max.z
            && self.max.z > other.min.z
    }

    /// Whether this box overlaps the unit cube of `pos`.
    pub fn overlaps_block(&self, pos: [i32; 3]) -> bool {
        self.intersects(&Self::block(pos))
    }
}

/// Reason a placement target was rejected before reaching the world.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlacementError {
    #[error("ray hit normal {0:?} is not a unit cardinal direction")]
    InvalidNormal([i32; 3]),
    #[error("placement position overflows block coordinates for target {block:?}")]
    OutOfRange { block: [i32; 3] },
    #[error("placement at {pos:?} overlaps blocker {blocker_index}")]
    Overlap { pos: [i32; 3], blocker_index: usize },
}

/// Whether `normal` is one of the six unit cardinal directions.
pub fn is_unit_cardinal(normal: [i32; 3]) -> bool {
    matches!(
        normal,
        [1, 0, 0] | [-1, 0, 0] | [0, 1, 0] | [0, -1, 0] | [0, 0, 1] | [0, 0, -1]
    )
}

/// Computes the adjacent placement position `block + normal` for a ray hit.
pub fn placement_position(hit: &RayHit) -> Result<[i32; 3], PlacementError> {
    if !is_unit_cardinal(hit.normal) {
        return Err(PlacementError::InvalidNormal(hit.normal));
    }
    let out_of_range = || PlacementError::OutOfRange { block: hit.block };
    Ok([
        hit.block[0]
            .checked_add(hit.normal[0])
            .ok_or_else(out_of_range)?,
        hit.block[1]
            .checked_add(hit.normal[1])
            .ok_or_else(out_of_range)?,
        hit.block[2]
            .checked_add(hit.normal[2])
            .ok_or_else(out_of_range)?,
    ])
}

/// Validates placing a block against the targeted face and AABB blockers.
///
/// Returns the adjacent placement position (`block + normal`) when the face normal is a
/// unit cardinal direction, the coordinate sum does not overflow, and the unit cube at
/// the placement position does not strictly overlap any blocker (the player box and
/// entity boxes). A blocker that only touches the cube face is allowed.
pub fn validate_placement(hit: &RayHit, blockers: &[Aabb]) -> Result<[i32; 3], PlacementError> {
    let pos = placement_position(hit)?;
    let cube = Aabb::block(pos);
    for (blocker_index, blocker) in blockers.iter().enumerate() {
        if cube.intersects(blocker) {
            return Err(PlacementError::Overlap { pos, blocker_index });
        }
    }
    Ok(pos)
}

/// World context for one interaction update.
#[derive(Clone, Copy, Debug, Default)]
pub struct InteractionFrame<'a> {
    /// Current block selected by the hand/head raycast.
    pub target: Option<RayHit>,
    /// Whether the held item places a block (grip -> [`WorldAction::Place`]) or uses the
    /// held item / targeted block (grip -> [`WorldAction::Use`], or
    /// [`WorldAction::UseItem`] when no block is targeted and item use is allowed).
    pub placing: bool,
    /// Player and entity boxes that a placement must not overlap.
    pub blockers: &'a [Aabb],
}

impl<'a> InteractionFrame<'a> {
    pub fn new(target: Option<RayHit>, placing: bool, blockers: &'a [Aabb]) -> Self {
        Self {
            target,
            placing,
            blockers,
        }
    }
}

/// Active-hand VR block interaction state machine.
///
/// * **Trigger** (press): starts [`InteractState::Breaking`] when a target block exists
///   and the break cooldown is ready. The press tick's `dt` counts toward the hold time;
///   once `break_hold_time` has elapsed
///   [`WorldAction::Break`] is emitted once and arms the break cooldown; releasing returns
///   to [`InteractState::Idle`]. A short click that releases before `break_hold_time` emits
///   nothing. Trigger has priority over grip if both are pressed in the same update; a
///   requested trigger is consumed even when the cooldown or missing target blocks it,
///   and grip does not start in that tick. Releasing one gesture and pressing the other
///   in the same update is evaluated in that same tick.
/// * **Grip** (press): when `placing` is true, validates `block + normal` against the
///   blockers and, if valid and the place cooldown is ready, emits [`WorldAction::Place`]
///   immediately and enters [`InteractState::Placing`]; an invalid/overlapping placement
///   emits nothing and stays idle. When `placing` is false, emits [`WorldAction::Use`]
///   for the targeted block (or [`WorldAction::UseItem`] with no block target when
///   `allow_item_use` is true) and enters [`InteractState::Using`]. Both states return
///   to idle on grip release. While grip stays held, `Use`/`UseItem` repeats every
///   `use_interval` (default 0.2 s, vanilla's four-tick use delay) and `Place` repeats
///   every `place_cooldown` (default 0.2 s), unless a trigger press is pending (trigger
///   priority) or no valid action is available. A fresh grip press is also gated by the
///   same cooldown/interval.
/// * Both gestures use [`GestureHysteresis`], and cooldowns are ticked down by the `dt`
///   passed to [`InteractMachine::update`]. Presses while a cooldown is active are
///   ignored (they do not queue); release and press again once the cooldown has expired.
///
/// The T4 MVP mining model is a fixed `break_hold_time` hold plus a `break_cooldown`;
/// see the module documentation for why real block hardness and continuous mining stay
/// in the gameplay adapter.
#[derive(Clone, Debug)]
pub struct InteractMachine {
    config: InteractConfig,
    state: InteractState,
    trigger: GestureHysteresis,
    grip: GestureHysteresis,
    active_block: Option<[i32; 3]>,
    hold_time: f32,
    break_emitted: bool,
    pending_trigger: bool,
    pending_grip: bool,
    place_cooldown: f32,
    use_cooldown: f32,
    break_cooldown: f32,
}

impl Default for InteractMachine {
    fn default() -> Self {
        Self::new(InteractConfig::default())
    }
}

impl InteractMachine {
    pub fn new(mut config: InteractConfig) -> Self {
        config.sanitize();
        Self {
            config,
            state: InteractState::Idle,
            trigger: GestureHysteresis::new(),
            grip: GestureHysteresis::new(),
            active_block: None,
            hold_time: 0.0,
            break_emitted: false,
            pending_trigger: false,
            pending_grip: false,
            place_cooldown: 0.0,
            use_cooldown: 0.0,
            break_cooldown: 0.0,
        }
    }

    pub fn config(&self) -> InteractConfig {
        self.config
    }

    /// Replaces the configuration (sanitized); the current state and cooldowns remain.
    pub fn set_config(&mut self, mut config: InteractConfig) {
        config.sanitize();
        self.config = config;
    }

    pub fn state(&self) -> InteractState {
        self.state
    }

    /// Block locked by the current `Breaking`, `Placing` or `Using` state.
    pub fn active_block(&self) -> Option<[i32; 3]> {
        self.active_block
    }

    pub fn place_cooldown_remaining(&self) -> f32 {
        self.place_cooldown
    }

    /// Seconds left before a repeated or fresh use action is accepted.
    pub fn use_cooldown_remaining(&self) -> f32 {
        self.use_cooldown
    }

    pub fn break_cooldown_remaining(&self) -> f32 {
        self.break_cooldown
    }

    pub fn trigger_held(&self) -> bool {
        self.trigger.is_held()
    }

    pub fn grip_held(&self) -> bool {
        self.grip.is_held()
    }

    /// Returns to idle, clears the gesture latches and clears cooldowns. The
    /// configuration is kept; a value still held on the next update is treated as a fresh
    /// press.
    pub fn reset(&mut self) {
        self.state = InteractState::Idle;
        self.trigger.reset();
        self.grip.reset();
        self.clear_active();
        self.pending_trigger = false;
        self.pending_grip = false;
        self.place_cooldown = 0.0;
        self.use_cooldown = 0.0;
        self.break_cooldown = 0.0;
    }

    /// Advances the state machine by `dt` seconds and returns at most one action.
    ///
    /// Invalid or negative `dt` counts as zero. Cooldowns tick down at the start of the
    /// update, so a press on the update where the cooldown reaches zero is accepted.
    pub fn update(
        &mut self,
        dt: f32,
        input: GestureInput,
        frame: InteractionFrame<'_>,
    ) -> Option<WorldAction> {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        self.place_cooldown = tick_cooldown(self.place_cooldown, dt);
        self.use_cooldown = tick_cooldown(self.use_cooldown, dt);
        self.break_cooldown = tick_cooldown(self.break_cooldown, dt);

        let config = self.config;
        let trigger = self.trigger.update(
            input.trigger,
            config.press_threshold,
            config.release_threshold,
        );
        let grip = self
            .grip
            .update(input.grip, config.press_threshold, config.release_threshold);

        if !trigger.held {
            self.pending_trigger = false;
        }
        if !grip.held {
            self.pending_grip = false;
        }

        match self.state {
            InteractState::Idle => self.start_from_idle(dt, trigger, grip, frame),
            InteractState::Breaking => {
                // The mined block is locked while holding trigger: abort to Idle if the
                // target disappears or changes to another block before the break fires.
                let target_matches = matches!(
                    (self.active_block, frame.target),
                    (Some(block), Some(target)) if block == target.block
                );
                if !target_matches {
                    self.clear_active();
                    self.pending_grip = false;
                    return None;
                }
                if grip.pressed {
                    self.pending_grip = true;
                }
                if !trigger.held {
                    self.clear_active();
                    return self.start_from_idle(dt, trigger, grip, frame);
                }
                if !self.break_emitted {
                    self.hold_time += dt;
                    if self.hold_time >= config.break_hold_time {
                        return self.emit_break();
                    }
                }
                None
            }
            InteractState::Using | InteractState::Placing => {
                if trigger.pressed {
                    self.pending_trigger = true;
                }
                if !grip.held {
                    self.clear_active();
                    return self.start_from_idle(dt, trigger, grip, frame);
                }
                // A pending trigger dominates grip until grip releases; do not repeat
                // the grip action while trigger has priority.
                if self.pending_trigger {
                    return None;
                }
                // The held item may change while grip stays down, so dispatch by the
                // current frame rather than the state entered on the first press.
                if frame.placing {
                    if self.place_cooldown > 0.0 {
                        return None;
                    }
                    return self.emit_place(frame);
                }
                // No block target and item use disabled: there is no valid action, so
                // drop any stale Using/active_block state instead of keeping it alive.
                if !self.config.allow_item_use && frame.target.is_none() {
                    self.clear_active();
                    return None;
                }
                if self.use_cooldown > 0.0 {
                    return None;
                }
                match self.emit_use(frame) {
                    Some(action) => Some(action),
                    None => {
                        self.clear_active();
                        None
                    }
                }
            }
        }
    }

    fn start_from_idle(
        &mut self,
        dt: f32,
        trigger: GestureEdges,
        grip: GestureEdges,
        frame: InteractionFrame<'_>,
    ) -> Option<WorldAction> {
        let trigger_requested = self.pending_trigger || trigger.pressed;
        let grip_requested = self.pending_grip || grip.pressed;
        self.pending_trigger = false;
        if trigger_requested {
            if self.break_cooldown <= 0.0
                && let Some(target) = frame.target
            {
                // A grip press during the trigger action stays pending until the trigger
                // is released, then starts the grip action (which repeats while held
                // according to the place cooldown or use interval).
                self.pending_grip = grip_requested && grip.held;
                self.state = InteractState::Breaking;
                self.active_block = Some(target.block);
                self.hold_time = dt;
                self.break_emitted = false;
                if self.hold_time >= self.config.break_hold_time {
                    return self.emit_break();
                }
                return None;
            }
            // Trigger was requested but blocked by its cooldown or a missing target.
            // Consume the request and do not fall through to grip in the same tick.
            self.pending_grip = false;
            return None;
        }
        self.pending_grip = false;
        if grip_requested {
            return self.start_grip(frame);
        }
        None
    }

    fn start_grip(&mut self, frame: InteractionFrame<'_>) -> Option<WorldAction> {
        if frame.placing {
            if self.place_cooldown > 0.0 {
                return None;
            }
            self.emit_place(frame)
        } else {
            if self.use_cooldown > 0.0 {
                return None;
            }
            self.emit_use(frame)
        }
    }

    fn emit_place(&mut self, frame: InteractionFrame<'_>) -> Option<WorldAction> {
        let target = frame.target?;
        let pos = validate_placement(&target, frame.blockers).ok()?;
        self.state = InteractState::Placing;
        self.active_block = Some(target.block);
        self.place_cooldown = self.config.place_cooldown;
        Some(WorldAction::Place {
            block: target.block,
            pos,
        })
    }

    fn emit_use(&mut self, frame: InteractionFrame<'_>) -> Option<WorldAction> {
        let (action, block) = match frame.target {
            Some(target) => (WorldAction::Use(target.block), Some(target.block)),
            None if self.config.allow_item_use => (WorldAction::UseItem, None),
            None => return None,
        };
        self.state = InteractState::Using;
        self.active_block = block;
        self.use_cooldown = self.config.use_interval;
        Some(action)
    }

    fn emit_break(&mut self) -> Option<WorldAction> {
        let block = self.active_block?;
        self.break_emitted = true;
        self.break_cooldown = self.config.break_cooldown;
        Some(WorldAction::Break(block))
    }

    fn clear_active(&mut self) {
        self.state = InteractState::Idle;
        self.active_block = None;
        self.hold_time = 0.0;
        self.break_emitted = false;
    }
}

fn tick_cooldown(remaining: f32, dt: f32) -> f32 {
    let next = (remaining - dt).max(0.0);
    if next <= COOLDOWN_EPSILON { 0.0 } else { next }
}

fn sanitize_analog(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_thresholds(press: f32, release: f32) -> (f32, f32) {
    let press = if press.is_finite() {
        press.clamp(0.01, 1.0)
    } else {
        DEFAULT_PRESS_THRESHOLD
    };
    let release = if release.is_finite() {
        release.clamp(MIN_RELEASE_THRESHOLD, press * 0.9)
    } else {
        press * 0.8
    };
    (press, release)
}

fn sanitize_non_negative(value: f32, default: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        default
    }
}

fn sanitize_dvec3(value: DVec3) -> DVec3 {
    DVec3::new(
        if value.x.is_finite() { value.x } else { 0.0 },
        if value.y.is_finite() { value.y } else { 0.0 },
        if value.z.is_finite() { value.z } else { 0.0 },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raycast::BlockFace;
    use glam::Vec3;

    fn hit(block: [i32; 3], normal: [i32; 3]) -> RayHit {
        RayHit {
            block,
            normal,
            distance: 2.0,
            face: BlockFace::from_normal(normal).expect("cardinal test normal"),
        }
    }

    fn assert_close(a: f32, b: f32, eps: f32, what: &str) {
        assert!((a - b).abs() <= eps, "{what}: {a} != {b} (eps {eps})");
    }

    #[test]
    fn placement_validates_face_and_aabb_overlap() {
        let top_hit = hit([1, 64, 2], [0, 1, 0]);
        assert_eq!(placement_position(&top_hit), Ok([1, 65, 2]));

        // A player standing on the target block overlaps the cell above it.
        let player = Aabb::player(Vec3::new(1.5, 64.0, 2.5), 0.6, 1.8);
        let error = validate_placement(&top_hit, &[player]).expect_err("player overlap");
        assert_eq!(
            error,
            PlacementError::Overlap {
                pos: [1, 65, 2],
                blocker_index: 0
            }
        );
        assert!(error.to_string().contains("[1, 65, 2]"));

        // Another block touching the placement cube only on a face is allowed.
        let touching = Aabb::block([2, 65, 2]);
        assert_eq!(validate_placement(&top_hit, &[touching]), Ok([1, 65, 2]));

        // A blocker further away is also allowed; the blocker index is reported.
        let far = Aabb::block([1, 66, 2]);
        let near = Aabb::player(Vec3::new(1.5, 65.0, 2.5), 0.6, 1.8);
        let error = validate_placement(&top_hit, &[far, near]).expect_err("second blocker");
        assert_eq!(
            error,
            PlacementError::Overlap {
                pos: [1, 65, 2],
                blocker_index: 1
            }
        );

        // Non-cardinal normals and coordinate overflow are rejected.
        let bad_normal = RayHit {
            block: [0, 0, 0],
            normal: [1, 1, 0],
            distance: 1.0,
            face: BlockFace::East,
        };
        assert_eq!(
            placement_position(&bad_normal),
            Err(PlacementError::InvalidNormal([1, 1, 0]))
        );
        let overflow = hit([i32::MAX, 0, 0], [1, 0, 0]);
        assert_eq!(
            placement_position(&overflow),
            Err(PlacementError::OutOfRange {
                block: [i32::MAX, 0, 0]
            })
        );

        // AABB boundaries and sanitization.
        let cube = Aabb::block([0, 0, 0]);
        assert!(cube.intersects(&Aabb::block([0, 0, 0])));
        assert!(cube.intersects(&Aabb::new(
            Vec3::new(0.9, 0.9, 0.9),
            Vec3::new(1.5, 1.5, 1.5)
        )));
        assert!(!cube.intersects(&Aabb::block([1, 0, 0])));
        assert!(!cube.intersects(&Aabb::new(
            Vec3::new(0.5, 1.0, 0.5),
            Vec3::new(0.6, 1.8, 0.6)
        )));
        assert!(cube.overlaps_block([0, 0, 0]));
        let reversed = Aabb::new(Vec3::new(2.0, 2.0, 2.0), Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(reversed.min, DVec3::ONE);
        assert_eq!(reversed.max, DVec3::splat(2.0));
    }

    #[test]
    fn gesture_hysteresis_latches_between_thresholds() {
        let mut gesture = GestureHysteresis::new();
        assert_eq!(
            gesture.update(0.0, 0.5, 0.4),
            GestureEdges {
                pressed: false,
                released: false,
                held: false
            }
        );
        assert_eq!(
            gesture.update(0.49, 0.5, 0.4),
            GestureEdges {
                pressed: false,
                released: false,
                held: false
            }
        );
        assert_eq!(
            gesture.update(0.5, 0.5, 0.4),
            GestureEdges {
                pressed: true,
                released: false,
                held: true
            }
        );
        // Inside the hysteresis band the gesture stays held with no new edge.
        for value in [0.42, 0.48, 0.40] {
            assert_eq!(
                gesture.update(value, 0.5, 0.4),
                GestureEdges {
                    pressed: false,
                    released: false,
                    held: true
                },
                "value {value}"
            );
        }
        assert_eq!(
            gesture.update(0.39, 0.5, 0.4),
            GestureEdges {
                pressed: false,
                released: true,
                held: false
            }
        );
        assert_eq!(
            gesture.update(0.49, 0.5, 0.4),
            GestureEdges {
                pressed: false,
                released: false,
                held: false
            }
        );
        assert_eq!(
            gesture.update(f32::NAN, 0.5, 0.4),
            GestureEdges {
                pressed: false,
                released: false,
                held: false
            }
        );
        // Release is clamped below press to prevent chatter at the threshold.
        let mut clamped = GestureHysteresis::new();
        assert!(clamped.update(1.0, 0.5, 0.9).pressed);
        // Release threshold clamps to 0.5 * 0.9 = 0.45, so 0.5 stays held.
        assert!(clamped.update(0.5, 0.5, 0.9).held);
        let released = clamped.update(0.44, 0.5, 0.9);
        assert!(released.released && !released.held);
    }

    #[test]
    fn trigger_click_does_not_break_but_hold_does() {
        let config = InteractConfig {
            break_hold_time: 0.25,
            break_cooldown: 0.4,
            ..Default::default()
        };
        let mut machine = InteractMachine::new(config);
        let target = Some(hit([4, 64, -1], [0, 0, 1]));
        let frame = InteractionFrame::new(target, true, &[]);

        // Short click: press then release before the hold time.
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(machine.active_block(), Some([4, 64, -1]));
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);

        // Hold: the press tick's dt counts and the action fires once the hold time is reached.
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.15, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([4, 64, -1]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_close(
            machine.break_cooldown_remaining(),
            0.4,
            1e-6,
            "break cooldown",
        );
        // Still holding does not emit another break.
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_close(
            machine.break_cooldown_remaining(),
            0.3,
            1e-6,
            "cooldown ticking",
        );

        // Release then press during cooldown is ignored.
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_close(
            machine.break_cooldown_remaining(),
            0.25,
            1e-6,
            "cooldown after release",
        );
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        // Holding through the end of the cooldown does not retroactively break.
        assert_eq!(
            machine.update(0.5, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 0.0), frame),
            None
        );

        // Once the cooldown is over, press and hold breaks again.
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.15, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([4, 64, -1]))
        );

        // A press with no target does nothing.
        machine.reset();
        let empty = InteractionFrame::default();
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
    }

    #[test]
    fn grip_places_on_adjacent_face_with_cooldown_and_overlap_checks() {
        let config = InteractConfig {
            place_cooldown: 0.25,
            ..Default::default()
        };
        let mut machine = InteractMachine::new(config);
        let target = hit([1, 64, 2], [1, 0, 0]);
        let frame = InteractionFrame::new(Some(target), true, &[]);

        // Press places on the adjacent face and enters Placing.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Place {
                block: [1, 64, 2],
                pos: [2, 64, 2]
            })
        );
        assert_eq!(machine.state(), InteractState::Placing);
        assert_eq!(machine.active_block(), Some([1, 64, 2]));
        assert_close(
            machine.place_cooldown_remaining(),
            0.25,
            1e-6,
            "place cooldown",
        );
        // Holding grip does not repeat before the place cooldown expires.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Placing);
        assert_close(
            machine.place_cooldown_remaining(),
            0.15,
            1e-6,
            "cooldown ticking",
        );
        // Releasing returns to idle.
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        // Re-press during the cooldown is ignored.
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 0.0), frame),
            None
        );

        // After the cooldown an overlapping player blocks the placement and does not
        // consume the cooldown.
        assert!(machine.place_cooldown_remaining() == 0.0);
        let player = Aabb::player(Vec3::new(2.5, 64.0, 2.5), 0.6, 1.8);
        let blockers = [player];
        let blocked_frame = InteractionFrame::new(Some(target), true, &blockers);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), blocked_frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.place_cooldown_remaining(), 0.0);
        // Releasing and pressing with no blocker places again.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), blocked_frame),
            None
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Place {
                block: [1, 64, 2],
                pos: [2, 64, 2]
            })
        );
    }

    #[test]
    fn grip_uses_block_when_not_placing_and_hysteresis_holds_state() {
        let mut machine = InteractMachine::default();
        let target = hit([7, 70, 3], [0, -1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);

        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.6), frame),
            Some(WorldAction::Use([7, 70, 3]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(machine.active_block(), Some([7, 70, 3]));
        // Dipping into the hysteresis band stays Using.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.42), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert!(machine.grip_held());
        // Dropping below the release threshold returns to Idle.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.39), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
        // Pressing again after the 0.2 s use interval has elapsed uses again.
        assert_eq!(machine.use_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.6), frame),
            Some(WorldAction::Use([7, 70, 3]))
        );
    }

    #[test]
    fn trigger_has_priority_over_grip_and_reset_clears_latches() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.0,
            ..Default::default()
        });
        let target = hit([1, 2, 3], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), true, &[]);

        // Both pressed on the same update: trigger starts a break, not a placement.
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 1.0), frame),
            Some(WorldAction::Break([1, 2, 3]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        // Reset clears state, cooldowns and gesture latches; held values on the next
        // update count as a fresh press.
        machine.reset();
        assert_eq!(machine.state(), InteractState::Idle);
        assert!(!machine.trigger_held());
        assert!(!machine.grip_held());
        assert_eq!(machine.place_cooldown_remaining(), 0.0);
        assert_eq!(machine.break_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 1.0), frame),
            Some(WorldAction::Break([1, 2, 3]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        // After releasing the trigger, the state returns to idle.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);

        // Config sanitization clamps thresholds and invalid durations.
        let mut config = InteractConfig {
            press_threshold: 5.0,
            release_threshold: 5.0,
            break_hold_time: f32::NAN,
            place_cooldown: -1.0,
            use_interval: f32::NAN,
            allow_item_use: true,
            break_cooldown: f32::INFINITY,
        };
        config.sanitize();
        assert_eq!(config.press_threshold, 1.0);
        assert_close(config.release_threshold, 0.9, 1e-6, "clamped release");
        assert_eq!(config.break_hold_time, DEFAULT_BREAK_HOLD_TIME);
        assert_eq!(config.place_cooldown, DEFAULT_PLACE_COOLDOWN);
        assert_eq!(config.use_interval, DEFAULT_USE_INTERVAL);
        assert!(config.allow_item_use);
        assert_eq!(config.break_cooldown, DEFAULT_BREAK_COOLDOWN);
    }

    #[test]
    fn zero_release_threshold_still_releases() {
        let mut gesture = GestureHysteresis::new();
        let pressed = gesture.update(1.0, 0.5, 0.0);
        assert!(pressed.pressed && pressed.held);
        let released = gesture.update(0.0, 0.5, 0.0);
        assert!(released.released && !released.held && !released.pressed);

        let mut config = InteractConfig {
            press_threshold: 0.5,
            release_threshold: 0.0,
            ..Default::default()
        };
        config.sanitize();
        assert!(config.release_threshold > 0.0);
        assert!(config.release_threshold < config.press_threshold);
        let mut machine = InteractMachine::new(config);
        let target = hit([1, 64, 2], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert!(!machine.grip_held());
    }

    #[test]
    fn releasing_one_gesture_and_pressing_other_same_tick_keeps_edge() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            ..Default::default()
        });
        let target = hit([2, 64, 3], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);

        // Start Holding trigger in Breaking.
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);

        // Release trigger and press grip in the same tick: Use starts immediately.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([2, 64, 3]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(machine.active_block(), Some([2, 64, 3]));

        // Release grip and press trigger in the same tick: Breaking starts immediately and
        // the press tick's dt counts toward the break hold time.
        assert_eq!(
            machine.update(0.25, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([2, 64, 3]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(machine.active_block(), Some([2, 64, 3]));
        assert_close(
            machine.break_cooldown_remaining(),
            DEFAULT_BREAK_COOLDOWN,
            1e-6,
            "break cooldown after same-tick press",
        );
    }

    #[test]
    fn high_coordinate_blocks_keep_exact_bounds_and_reject_overlap() {
        let base = 1 << 24;
        let pos = [base, 64, -base];
        let cube = Aabb::block(pos);
        assert_eq!(
            cube.min,
            DVec3::new(f64::from(base), 64.0, f64::from(-base))
        );
        assert_eq!(
            cube.max,
            DVec3::new(f64::from(base + 1), 65.0, f64::from(-base + 1))
        );
        assert!(cube.overlaps_block(pos));
        assert!(!cube.overlaps_block([base + 1, 64, -base]));
        assert!(!Aabb::block([base - 1, 64, -base]).intersects(&cube));

        let high_hit = hit([base - 1, 64, -base], [1, 0, 0]);
        assert_eq!(validate_placement(&high_hit, &[]), Ok(pos));
        assert_eq!(
            validate_placement(&high_hit, &[cube]),
            Err(PlacementError::Overlap {
                pos,
                blocker_index: 0
            })
        );
        let explicit = Aabb::new(
            DVec3::new(f64::from(base), 64.0, f64::from(-base)),
            DVec3::new(f64::from(base + 1), 65.0, f64::from(-base + 1)),
        );
        assert_eq!(
            validate_placement(&high_hit, &[explicit]),
            Err(PlacementError::Overlap {
                pos,
                blocker_index: 0
            })
        );

        // Player boxes near f32::MAX stay finite instead of overflowing to infinity.
        let huge = Aabb::player(Vec3::new(f32::MAX, f32::MAX, f32::MAX), f32::MAX, f32::MAX);
        assert!(huge.min.is_finite() && huge.max.is_finite());
        assert!(huge.min.x <= huge.max.x);
        assert!(huge.min.y <= huge.max.y);
        assert!(huge.min.z <= huge.max.z);

        // Non-finite corners sanitize to zero before ordering.
        let sanitized = Aabb::new(
            DVec3::new(f64::NAN, 1.0, f64::INFINITY),
            DVec3::new(2.0, f64::NEG_INFINITY, 3.0),
        );
        assert_eq!(sanitized.min, DVec3::new(0.0, 0.0, 0.0));
        assert_eq!(sanitized.max, DVec3::new(2.0, 1.0, 3.0));
    }

    #[test]
    fn pending_grip_activates_when_dominant_trigger_releases() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            ..Default::default()
        });
        let target = hit([3, 64, 4], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);

        // Grip pressed while trigger stays held: no action yet, but the edge is retained.
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);

        // Releasing trigger activates the pending grip in that same tick.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([3, 64, 4]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        // Holding grip remains silent inside the 0.2 s use interval, then repeats Use.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([3, 64, 4]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);

        // Same sequence with a placing item emits Place on the trigger-release tick.
        let mut placing = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            ..Default::default()
        });
        let placing_frame = InteractionFrame::new(Some(target), true, &[]);
        assert_eq!(
            placing.update(0.0, GestureInput::new(1.0, 0.0), placing_frame),
            None
        );
        assert_eq!(
            placing.update(0.0, GestureInput::new(1.0, 1.0), placing_frame),
            None
        );
        assert_eq!(placing.state(), InteractState::Breaking);
        assert_eq!(
            placing.update(0.0, GestureInput::new(0.0, 1.0), placing_frame),
            Some(WorldAction::Place {
                block: [3, 64, 4],
                pos: [3, 65, 4]
            })
        );
        assert_eq!(placing.state(), InteractState::Placing);
        assert_eq!(
            placing.update(0.1, GestureInput::new(0.0, 1.0), placing_frame),
            None
        );
        assert_eq!(placing.state(), InteractState::Placing);
        // After the 0.2 s place cooldown the held grip places again.
        assert_eq!(
            placing.update(0.1, GestureInput::new(0.0, 1.0), placing_frame),
            Some(WorldAction::Place {
                block: [3, 64, 4],
                pos: [3, 65, 4]
            })
        );
        assert_eq!(placing.state(), InteractState::Placing);
    }

    #[test]
    fn pending_trigger_activates_when_grip_releases_and_cancels_on_release() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            ..Default::default()
        });
        let target = hit([5, 70, 2], [0, -1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);

        // Start Using with grip held.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([5, 70, 2]))
        );
        assert_eq!(machine.state(), InteractState::Using);

        // Trigger pressed while grip stays held: no action yet.
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Using);

        // Releasing grip starts Breaking in the same tick and the tick's dt counts.
        assert_eq!(
            machine.update(0.25, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([5, 70, 2]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        // Holding trigger does not repeat.
        assert_eq!(
            machine.update(0.1, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);

        // If the pending trigger is released before the dominant grip, it is cancelled.
        machine.reset();
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([5, 70, 2]))
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 1.0), frame),
            None
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(
            machine.update(0.3, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
    }

    #[test]
    fn blocked_trigger_is_consumed_and_does_not_start_grip_same_tick() {
        let target = hit([2, 64, 1], [0, 1, 0]);

        // Break cooldown blocks the trigger; a simultaneous grip must not fall through
        // to placing in that tick.
        let mut placing = InteractMachine::new(InteractConfig {
            break_hold_time: 0.0,
            break_cooldown: 0.5,
            place_cooldown: 0.0,
            ..Default::default()
        });
        let placing_frame = InteractionFrame::new(Some(target), true, &[]);
        assert_eq!(
            placing.update(0.0, GestureInput::new(1.0, 0.0), placing_frame),
            Some(WorldAction::Break([2, 64, 1]))
        );
        assert_eq!(
            placing.update(0.0, GestureInput::new(0.0, 0.0), placing_frame),
            None
        );
        assert_eq!(placing.state(), InteractState::Idle);
        assert_close(
            placing.break_cooldown_remaining(),
            0.5,
            1e-6,
            "trigger blocked by cooldown",
        );
        assert_eq!(
            placing.update(0.0, GestureInput::new(1.0, 1.0), placing_frame),
            None
        );
        assert_eq!(placing.state(), InteractState::Idle);
        assert_eq!(placing.active_block(), None);
        // Release, let the cooldown expire, then a fresh grip press places normally.
        assert_eq!(
            placing.update(0.4, GestureInput::new(0.0, 0.0), placing_frame),
            None
        );
        assert_eq!(
            placing.update(0.1, GestureInput::new(0.0, 0.0), placing_frame),
            None
        );
        assert_eq!(
            placing.update(0.0, GestureInput::new(0.0, 1.0), placing_frame),
            Some(WorldAction::Place {
                block: [2, 64, 1],
                pos: [2, 65, 1]
            })
        );

        // The same priority hold applies to Use: cooldown-blocked trigger must not emit
        // Use for the held grip.
        let mut using = InteractMachine::new(InteractConfig {
            break_hold_time: 0.0,
            break_cooldown: 0.5,
            ..Default::default()
        });
        let use_frame = InteractionFrame::new(Some(target), false, &[]);
        assert_eq!(
            using.update(0.0, GestureInput::new(1.0, 0.0), use_frame),
            Some(WorldAction::Break([2, 64, 1]))
        );
        assert_eq!(
            using.update(0.0, GestureInput::new(0.0, 0.0), use_frame),
            None
        );
        assert_eq!(
            using.update(0.0, GestureInput::new(1.0, 1.0), use_frame),
            None
        );
        assert_eq!(using.state(), InteractState::Idle);

        // With no target the trigger is also blocked; grip must not fall through to
        // UseItem in the same tick.
        let mut no_target = InteractMachine::default();
        let empty = InteractionFrame::default();
        assert_eq!(
            no_target.update(0.0, GestureInput::new(1.0, 1.0), empty),
            None
        );
        assert_eq!(no_target.state(), InteractState::Idle);
        assert_eq!(no_target.active_block(), None);
        assert_eq!(
            no_target.update(0.0, GestureInput::new(0.0, 0.0), empty),
            None
        );
        assert_eq!(
            no_target.update(0.0, GestureInput::new(0.0, 1.0), empty),
            Some(WorldAction::UseItem)
        );
    }

    #[test]
    fn held_grip_repeats_use_and_use_item_on_use_interval() {
        assert_eq!(DEFAULT_USE_INTERVAL, 0.2);
        let mut machine = InteractMachine::new(InteractConfig {
            use_interval: 0.2,
            ..Default::default()
        });
        let target = hit([1, 64, 2], [0, 1, 0]);
        let block_frame = InteractionFrame::new(Some(target), false, &[]);
        let empty = InteractionFrame::default();

        // First press emits Use for the targeted block and arms the use interval.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), block_frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_close(
            machine.use_cooldown_remaining(),
            0.2,
            1e-6,
            "use cooldown after press",
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), block_frame),
            None
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), block_frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_close(
            machine.use_cooldown_remaining(),
            0.2,
            1e-6,
            "use cooldown after repeat",
        );

        // Still holding grip with no block target repeats UseItem instead.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), empty),
            None
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 1.0), empty),
            Some(WorldAction::UseItem)
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(machine.active_block(), None);

        // Release and re-press inside the interval is ignored, not queued.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_close(
            machine.use_cooldown_remaining(),
            0.1,
            1e-6,
            "use cooldown persists after release",
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        // Finish releasing and wait out the interval, then a fresh press works.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), empty),
            None
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.0), empty),
            None
        );
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), empty),
            Some(WorldAction::UseItem)
        );
    }

    #[test]
    fn item_use_without_block_can_be_disabled() {
        let mut machine = InteractMachine::new(InteractConfig {
            allow_item_use: false,
            ..Default::default()
        });
        let empty = InteractionFrame::default();
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), empty),
            None
        );

        // Targeting a block still emits Use.
        let target = hit([1, 64, 2], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
    }

    #[test]
    fn held_grip_repeats_placement_on_place_cooldown() {
        assert_eq!(DEFAULT_PLACE_COOLDOWN, 0.2);
        let mut machine = InteractMachine::default();
        let target = hit([1, 64, 2], [1, 0, 0]);
        let frame = InteractionFrame::new(Some(target), true, &[]);
        let expected = WorldAction::Place {
            block: [1, 64, 2],
            pos: [2, 64, 2],
        };

        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.6), frame),
            Some(expected)
        );
        assert_eq!(machine.state(), InteractState::Placing);
        assert_close(
            machine.place_cooldown_remaining(),
            0.2,
            1e-6,
            "place cooldown after press",
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.6), frame),
            None
        );
        assert_close(
            machine.place_cooldown_remaining(),
            0.1,
            1e-6,
            "place cooldown mid-interval",
        );
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.6), frame),
            Some(expected)
        );
        assert_close(
            machine.place_cooldown_remaining(),
            0.2,
            1e-6,
            "place cooldown after repeat",
        );

        // An overlapping repeat emits nothing and does not consume the cooldown.
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.6), frame),
            None
        );
        let blocker = Aabb::block([2, 64, 2]);
        let blockers = [blocker];
        let blocked = InteractionFrame::new(Some(target), true, &blockers);
        assert_eq!(
            machine.update(0.1, GestureInput::new(0.0, 0.6), blocked),
            None
        );
        assert_eq!(machine.state(), InteractState::Placing);
        assert_eq!(machine.place_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), blocked),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
    }

    #[test]
    fn mining_hold_and_cooldown_follow_t4_mvp_model_without_instant_break() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            break_cooldown: 0.35,
            ..Default::default()
        });
        let target = hit([8, 64, 8], [0, 1, 0]);
        let frame = InteractionFrame::new(Some(target), false, &[]);

        // Break needs the full hold time; a press alone never breaks instantly.
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([8, 64, 8]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_close(
            machine.break_cooldown_remaining(),
            0.35,
            1e-6,
            "break cooldown armed",
        );

        // Holding trigger emits one Break per hold; the cooldown ticks while held.
        assert_eq!(
            machine.update(0.20, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_close(
            machine.break_cooldown_remaining(),
            0.15,
            1e-6,
            "cooldown ticks while held",
        );

        // Release; a new press during the cooldown is ignored (not queued).
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(
            machine.update(0.0, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_close(
            machine.break_cooldown_remaining(),
            0.15,
            1e-6,
            "ignored press keeps cooldown",
        );

        // Release, let the cooldown expire, then press again: a full new hold is needed.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(
            machine.update(0.15, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(machine.break_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([8, 64, 8]))
        );
    }

    #[test]
    fn held_grip_dispatches_repetition_from_current_placing_flag() {
        let mut machine = InteractMachine::default();
        let target = hit([1, 64, 2], [1, 0, 0]);
        let placing_frame = InteractionFrame::new(Some(target), true, &[]);
        let use_frame = InteractionFrame::new(Some(target), false, &[]);

        // Start with a block item held: grip places and enters Placing.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), placing_frame),
            Some(WorldAction::Place {
                block: [1, 64, 2],
                pos: [2, 64, 2]
            })
        );
        assert_eq!(machine.state(), InteractState::Placing);

        // Swap to a non-block item while grip stays held: repeat must be Use, not Place.
        assert_eq!(
            machine.update(0.2, GestureInput::new(0.0, 1.0), use_frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(machine.active_block(), Some([1, 64, 2]));

        // Swap back to a block item while grip stays held: repeat must be Place, not Use.
        assert_eq!(
            machine.update(0.2, GestureInput::new(0.0, 1.0), placing_frame),
            Some(WorldAction::Place {
                block: [1, 64, 2],
                pos: [2, 64, 2]
            })
        );
        assert_eq!(machine.state(), InteractState::Placing);
    }

    #[test]
    fn breaking_aborts_when_target_disappears_or_changes_block() {
        let mut machine = InteractMachine::new(InteractConfig {
            break_hold_time: 0.25,
            ..Default::default()
        });
        let target = hit([4, 64, -1], [0, 0, 1]);
        let other = hit([5, 64, -1], [0, 0, 1]);
        let frame = InteractionFrame::new(Some(target), false, &[]);
        let other_frame = InteractionFrame::new(Some(other), false, &[]);
        let empty = InteractionFrame::default();

        // The target vanishes mid-hold: abort without emitting Break.
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
        // Continuing to hold trigger does not restart or emit a late Break.
        assert_eq!(
            machine.update(0.20, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.break_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );

        // The target changes to another block mid-hold: abort without Break.
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.15, GestureInput::new(1.0, 0.0), other_frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
        assert_eq!(machine.break_cooldown_remaining(), 0.0);
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), other_frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);

        // Release and press again on a valid target still breaks normally.
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 0.0), frame),
            None
        );
        assert_eq!(
            machine.update(0.10, GestureInput::new(1.0, 0.0), frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        assert_eq!(
            machine.update(0.15, GestureInput::new(1.0, 0.0), frame),
            Some(WorldAction::Break([4, 64, -1]))
        );
        assert_eq!(machine.state(), InteractState::Breaking);
        // Changing target after the break still releases the stale Breaking lock.
        assert_eq!(
            machine.update(0.05, GestureInput::new(1.0, 0.0), other_frame),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
    }

    #[test]
    fn failed_held_use_clears_active_block_and_returns_to_idle() {
        let mut machine = InteractMachine::new(InteractConfig {
            allow_item_use: false,
            ..Default::default()
        });
        let target = hit([1, 64, 2], [0, 1, 0]);
        let block_frame = InteractionFrame::new(Some(target), false, &[]);
        let empty = InteractionFrame::default();

        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), block_frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_eq!(machine.state(), InteractState::Using);
        assert_eq!(machine.active_block(), Some([1, 64, 2]));

        // Losing the target with item use disabled leaves no valid action: clear state.
        assert_eq!(
            machine.update(0.2, GestureInput::new(0.0, 1.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);

        // The stale state is also cleared immediately if the target is lost inside the
        // use interval.
        machine.reset();
        assert_eq!(
            machine.update(0.0, GestureInput::new(0.0, 1.0), block_frame),
            Some(WorldAction::Use([1, 64, 2]))
        );
        assert_eq!(
            machine.update(0.05, GestureInput::new(0.0, 1.0), empty),
            None
        );
        assert_eq!(machine.state(), InteractState::Idle);
        assert_eq!(machine.active_block(), None);
    }
}
