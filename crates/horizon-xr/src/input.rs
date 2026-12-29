//! Pure mapping of Meta Quest Touch Plus controllers (as OpenXR exposes them) to game
//! actions.
//!
//! The types here intentionally do not depend on `horizon-client-input` or its `PadState`:
//! an adapter in the game builds [`VrInputFrame`] from OpenXR actions and consumes
//! [`action_bits`], [`move_vector`], [`look_delta`], [`Edges`] and [`snap_requested`].
//!
//! # Default layout
//!
//! | Control | Action |
//! |---|---|
//! Defaults follow Vivecraft's Oculus Touch profile:
//!
//! | Control | Action |
//! |---|---|
//! | left stick | [`GameAction::Move`] (auto-sprint at full forward) |
//! | right stick | [`GameAction::Turn`] (comfort's snap/smooth policy decides how) |
//! | right trigger | [`GameAction::Attack`] (mine / attack) |
//! | left trigger | [`GameAction::Teleport`] (walk forward when teleport is disabled) |
//! | right grip | [`GameAction::HotbarNext`] |
//! | left grip | [`GameAction::HotbarPrev`] |
//! | A (right) | [`GameAction::Use`] (use / place) |
//! | B (right) | [`GameAction::Radial`] |
//! | X (left) | [`GameAction::Inventory`] |
//! | Y (left) | [`GameAction::Pause`] (in-game menu) |
//! | Menu (either) | [`GameAction::Pause`] |
//! | Oculus (either) | [`GameAction::Back`] |
//! | right stick click | [`GameAction::Sneak`] (latch with [`Edges`] when `sneak_toggle` is set) |
//! | left stick click | [`GameAction::Jump`] |
//! | both stick clicks | [`GameAction::Radial`] (takes priority over the single clicks) |
//!
//! [`resolve_input`] combines [`action_bits`], [`movement_axes`] and [`look_axes`] into one
//! [`ResolvedInput`] sample per frame. All bindings live in serde-serializable
//! [`InputConfig`] and can be overridden or disabled (`null`) from JSON.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use crate::comfort::SnapTurnState;

/// A Touch Plus controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VrHand {
    Left = 0,
    Right = 1,
}

impl VrHand {
    pub const ALL: [VrHand; 2] = [VrHand::Left, VrHand::Right];

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A digital Touch Plus control.
///
/// Triggers and grips are also available as analog values on [`VrInputFrame`]; their bits
/// here let a caller forward a digital OpenXR action or synthesize one from the analog
/// value. `ThumbRest` is exposed for input layers that use it and has no default binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VrButton {
    Trigger = 0,
    Grip = 1,
    StickClick = 2,
    A = 3,
    B = 4,
    X = 5,
    Y = 6,
    Menu = 7,
    Oculus = 8,
    ThumbRest = 9,
}

impl VrButton {
    pub const COUNT: usize = 10;
    pub const ALL: [VrButton; 10] = [
        VrButton::Trigger,
        VrButton::Grip,
        VrButton::StickClick,
        VrButton::A,
        VrButton::B,
        VrButton::X,
        VrButton::Y,
        VrButton::Menu,
        VrButton::Oculus,
        VrButton::ThumbRest,
    ];

    /// The bit this button uses in a [`VrInputFrame`]'s `pressed` mask.
    pub const fn bit(self) -> u32 {
        1u32 << (self as u8)
    }
}

/// One frame of Touch Plus input in a layout independent of any engine pad type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VrInputFrame {
    /// Left stick: x right, y up (forward), each `-1..=1`.
    pub left_stick: [f32; 2],
    /// Right stick: x right, y up, each `-1..=1`.
    pub right_stick: [f32; 2],
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_grip: f32,
    pub right_grip: f32,
    /// Per-hand bitmasks of [`VrButton::bit`], indexed by [`VrHand::index`].
    pub pressed: [u32; 2],
}

impl VrInputFrame {
    pub fn is_pressed(&self, hand: VrHand, button: VrButton) -> bool {
        self.pressed[hand.index()] & button.bit() != 0
    }

    pub fn set_pressed(&mut self, hand: VrHand, button: VrButton, down: bool) {
        let mask = &mut self.pressed[hand.index()];
        if down {
            *mask |= button.bit();
        } else {
            *mask &= !button.bit();
        }
    }

    /// Builder form of [`VrInputFrame::set_pressed`] with `down = true`.
    pub fn with_pressed(mut self, hand: VrHand, button: VrButton) -> Self {
        self.set_pressed(hand, button, true);
        self
    }

    pub fn stick(&self, hand: VrHand) -> [f32; 2] {
        match hand {
            VrHand::Left => self.left_stick,
            VrHand::Right => self.right_stick,
        }
    }

    /// Analog trigger value clamped to `0..=1` (non-finite is `0`).
    pub fn trigger(&self, hand: VrHand) -> f32 {
        sanitize_analog(match hand {
            VrHand::Left => self.left_trigger,
            VrHand::Right => self.right_trigger,
        })
    }

    /// Analog grip value clamped to `0..=1` (non-finite is `0`).
    pub fn grip(&self, hand: VrHand) -> f32 {
        sanitize_analog(match hand {
            VrHand::Left => self.left_grip,
            VrHand::Right => self.right_grip,
        })
    }
}

fn sanitize_analog(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A game action a VR control can drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameAction {
    Move,
    Turn,
    Attack,
    Use,
    Sprint,
    Jump,
    Sneak,
    Inventory,
    Menu,
    Pause,
    Drop,
    Back,
    Teleport,
    Radial,
    HotbarNext,
    HotbarPrev,
}

impl GameAction {
    pub const COUNT: usize = 16;
    pub const ALL: [GameAction; 16] = [
        GameAction::Move,
        GameAction::Turn,
        GameAction::Attack,
        GameAction::Use,
        GameAction::Sprint,
        GameAction::Jump,
        GameAction::Sneak,
        GameAction::Inventory,
        GameAction::Menu,
        GameAction::Pause,
        GameAction::Drop,
        GameAction::Back,
        GameAction::Teleport,
        GameAction::Radial,
        GameAction::HotbarNext,
        GameAction::HotbarPrev,
    ];

    /// The bit this action uses in the action masks returned by [`action_bits`] and
    /// [`Edges`].
    pub const fn bit(self) -> u32 {
        1u32 << (self as u8)
    }

    /// The canonical snake_case name, matching the serde representation.
    pub const fn name(self) -> &'static str {
        match self {
            GameAction::Move => "move",
            GameAction::Turn => "turn",
            GameAction::Attack => "attack",
            GameAction::Use => "use",
            GameAction::Sprint => "sprint",
            GameAction::Jump => "jump",
            GameAction::Sneak => "sneak",
            GameAction::Inventory => "inventory",
            GameAction::Menu => "menu",
            GameAction::Pause => "pause",
            GameAction::Drop => "drop",
            GameAction::Back => "back",
            GameAction::Teleport => "teleport",
            GameAction::Radial => "radial",
            GameAction::HotbarNext => "hotbar_next",
            GameAction::HotbarPrev => "hotbar_prev",
        }
    }

    /// Parses a name case-insensitively, trimming surrounding whitespace.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.name() == lower)
    }
}

impl fmt::Display for GameAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Error returned when parsing an unknown [`GameAction`] name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseGameActionError {
    input: String,
}

impl ParseGameActionError {
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl fmt::Display for ParseGameActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unknown game action {:?} (expected one of: move, turn, attack, use, sprint, jump, sneak, inventory, menu, pause, drop, back, teleport, radial, hotbar_next, hotbar_prev)",
            self.input
        )
    }
}

impl std::error::Error for ParseGameActionError {}

impl FromStr for GameAction {
    type Err = ParseGameActionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_name(s).ok_or_else(|| ParseGameActionError {
            input: s.to_string(),
        })
    }
}

/// What each physical control does. `None` disables a control.
///
/// Missing JSON fields keep their defaults, so a config only lists overrides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionBindings {
    pub left_stick: Option<GameAction>,
    pub right_stick: Option<GameAction>,
    pub right_trigger: Option<GameAction>,
    pub left_trigger: Option<GameAction>,
    pub right_grip: Option<GameAction>,
    pub left_grip: Option<GameAction>,
    pub a: Option<GameAction>,
    pub b: Option<GameAction>,
    pub x: Option<GameAction>,
    pub y: Option<GameAction>,
    pub menu: Option<GameAction>,
    pub oculus: Option<GameAction>,
    pub right_stick_click: Option<GameAction>,
    pub left_stick_click: Option<GameAction>,
    pub both_stick_clicks: Option<GameAction>,
}

impl Default for ActionBindings {
    fn default() -> Self {
        Self {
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
        }
    }
}

/// Default radial deadzone for both sticks (`VivecraftMovementInput` applies `0.05` to
/// analog impulse axes; kept configurable for Quest stick drift).
pub const DEFAULT_DEADZONE: f32 = 0.05;
/// Digital movement threshold (`VivecraftMovementInput.axisToDigitalMovement`: `> 0.5` / `< -0.5`).
pub const DIGITAL_AXIS_THRESHOLD: f32 = 0.5;

/// Serde configuration for Touch Plus input mapping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Radial deadzone for both sticks, `0..=0.9` (default `0.05`, matching Vivecraft's
    /// `VivecraftMovementInput` axis/key deadzone).
    pub deadzone: f32,
    /// Analog trigger/grip press threshold, `0.01..=1.0` (default `0.5`).
    pub trigger_threshold: f32,
    /// When true, the game should latch Sneak on B's rising edge (instead of holding it
    /// while B is down). [`Edges`] supplies that edge.
    pub sneak_toggle: bool,
    pub bindings: ActionBindings,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            deadzone: DEFAULT_DEADZONE,
            trigger_threshold: 0.5,
            sneak_toggle: true,
            bindings: ActionBindings::default(),
        }
    }
}

impl InputConfig {
    /// Clamps deadzone and trigger threshold into their supported ranges.
    pub fn sanitize(&mut self) {
        self.deadzone = sanitize_range(self.deadzone, DEFAULT_DEADZONE, 0.0, 0.9);
        self.trigger_threshold = sanitize_range(self.trigger_threshold, 0.5, 0.01, 1.0);
    }

    pub fn action_bits(&self, frame: &VrInputFrame) -> u32 {
        action_bits(self, frame)
    }

    pub fn move_vector(&self, frame: &VrInputFrame) -> [f32; 2] {
        self.movement_axes(frame)
    }

    /// Deadzoned movement axes `[strafe right, forward]` after applying the bindings.
    pub fn movement_axes(&self, frame: &VrInputFrame) -> [f32; 2] {
        movement_axes(self, frame)
    }

    /// Raw movement axes `[strafe right, forward]` before applying `deadzone`.
    ///
    /// Locomotion and Vivecraft's auto-sprint threshold use these raw axes so the deadzone
    /// rescaling cannot shift the threshold (`VivecraftMovementInput.java:176`).
    pub fn raw_movement_axes(&self, frame: &VrInputFrame) -> [f32; 2] {
        raw_movement_axes(self, frame)
    }

    /// Deadzoned look axes `[yaw, pitch]` after applying the bindings.
    pub fn look_axes(&self, frame: &VrInputFrame) -> [f32; 2] {
        look_axes(self, frame)
    }

    /// Raw look axes `[yaw right, pitch up]` before applying `deadzone`.
    ///
    /// Snap turning compares the raw horizontal axis with a strict `> 0.5` test
    /// (`MCVR.java:1066`) and smooth turning scales `10 * axis` from the raw axis
    /// (`MCVR.java:1052`), so camera turning uses these raw axes instead of [`Self::look_axes`].
    pub fn raw_look_axes(&self, frame: &VrInputFrame) -> [f32; 2] {
        raw_look_axes(self, frame)
    }

    pub fn look_delta(&self, frame: &VrInputFrame, speed_rad_s: f32, dt: f32) -> [f32; 2] {
        if !speed_rad_s.is_finite() || !dt.is_finite() || speed_rad_s <= 0.0 || dt <= 0.0 {
            return [0.0, 0.0];
        }
        let look = self.look_axes(frame);
        let delta = [look[0] * speed_rad_s * dt, look[1] * speed_rad_s * dt];
        if delta[0].is_finite() && delta[1].is_finite() {
            delta
        } else {
            [0.0, 0.0]
        }
    }

    /// Resolves actions and axes for one frame in a single call.
    pub fn resolve(&self, frame: &VrInputFrame) -> ResolvedInput {
        resolve_input(self, frame)
    }
}

fn sanitize_range(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// Applies a radial deadzone and rescales the remaining travel to `0..=1`.
///
/// Inside (or on) the deadzone the result is `[0.0, 0.0]`. Direction is preserved, values
/// outside the unit circle are clamped to unit length, and invalid inputs produce zero.
pub fn apply_radial_deadzone(stick: [f32; 2], deadzone: f32) -> [f32; 2] {
    if !stick[0].is_finite() || !stick[1].is_finite() || !deadzone.is_finite() || deadzone >= 1.0 {
        return [0.0, 0.0];
    }
    let deadzone = deadzone.max(0.0);
    let length = (stick[0] * stick[0] + stick[1] * stick[1]).sqrt();
    if !length.is_finite() || length <= deadzone {
        return [0.0, 0.0];
    }
    let rescaled = ((length - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
    let scale = rescaled / length;
    [stick[0] * scale, stick[1] * scale]
}

/// Applies Vivecraft's `Utils.applyDeadzone` to a single axis.
///
/// Inside the deadzone the result is zero; outside it the remaining travel is rescaled to
/// `0..=1` with the sign preserved. Non-finite input yields `0`.
pub fn apply_axis_deadzone(axis: f32, deadzone: f32) -> f32 {
    if !axis.is_finite() || !deadzone.is_finite() || deadzone >= 1.0 {
        return 0.0;
    }
    let deadzone = deadzone.max(0.0);
    let magnitude = axis.abs();
    if magnitude <= deadzone {
        return 0.0;
    }
    let rescaled = ((magnitude - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
    rescaled.copysign(axis)
}

/// Maps one raw axis to a digital movement impulse (`VivecraftMovementInput.axisToDigitalMovement`).
///
/// Values above `0.5` become `1.0`, values below `-0.5` become `-1.0`, everything else `0.0`.
pub fn axis_to_digital_movement(value: f32) -> f32 {
    if !value.is_finite() {
        0.0
    } else if value > DIGITAL_AXIS_THRESHOLD {
        1.0
    } else if value < -DIGITAL_AXIS_THRESHOLD {
        -1.0
    } else {
        0.0
    }
}

/// Left-stick movement vector ([x] strafe right, [y] forward) with a radial deadzone.
pub fn move_vector(left_stick: [f32; 2], deadzone: f32) -> [f32; 2] {
    apply_radial_deadzone(left_stick, deadzone)
}

/// Right-stick look delta `[yaw, pitch]` in radians for this frame.
///
/// Both axes use the same radial deadzone as movement, then scale by `speed_rad_s * dt`.
/// Positive yaw turns right in this crate's yaw convention and positive pitch looks up;
/// match [`crate::math::look_yaw_pitch`]. Non-positive `speed_rad_s` or `dt` yields zero.
pub fn look_delta(right_stick: [f32; 2], deadzone: f32, speed_rad_s: f32, dt: f32) -> [f32; 2] {
    if !speed_rad_s.is_finite() || !dt.is_finite() || speed_rad_s <= 0.0 || dt <= 0.0 {
        return [0.0, 0.0];
    }
    let stick = apply_radial_deadzone(right_stick, deadzone);
    let yaw = stick[0] * speed_rad_s * dt;
    let pitch = stick[1] * speed_rad_s * dt;
    if yaw.is_finite() && pitch.is_finite() {
        [yaw, pitch]
    } else {
        [0.0, 0.0]
    }
}

#[derive(Clone, Copy)]
enum AnalogControl {
    LeftTrigger,
    LeftGrip,
    RightTrigger,
    RightGrip,
}

const ANALOG_CONTROLS: [AnalogControl; 4] = [
    AnalogControl::LeftTrigger,
    AnalogControl::LeftGrip,
    AnalogControl::RightTrigger,
    AnalogControl::RightGrip,
];

fn analog_reading(frame: &VrInputFrame, control: AnalogControl) -> (f32, bool) {
    match control {
        AnalogControl::LeftTrigger => (
            frame.trigger(VrHand::Left),
            frame.is_pressed(VrHand::Left, VrButton::Trigger),
        ),
        AnalogControl::LeftGrip => (
            frame.grip(VrHand::Left),
            frame.is_pressed(VrHand::Left, VrButton::Grip),
        ),
        AnalogControl::RightTrigger => (
            frame.trigger(VrHand::Right),
            frame.is_pressed(VrHand::Right, VrButton::Trigger),
        ),
        AnalogControl::RightGrip => (
            frame.grip(VrHand::Right),
            frame.is_pressed(VrHand::Right, VrButton::Grip),
        ),
    }
}

fn trigger_down(frame: &VrInputFrame, hand: VrHand, threshold: f32) -> bool {
    frame.trigger(hand) >= threshold || frame.is_pressed(hand, VrButton::Trigger)
}

fn grip_down(frame: &VrInputFrame, hand: VrHand, threshold: f32) -> bool {
    frame.grip(hand) >= threshold || frame.is_pressed(hand, VrButton::Grip)
}

fn or_action(bits: &mut u32, action: Option<GameAction>, held: bool) {
    if held && let Some(action) = action {
        *bits |= action.bit();
    }
}

fn action_bits_with_analog(
    config: &InputConfig,
    frame: &VrInputFrame,
    analog_down: [bool; ANALOG_CONTROLS.len()],
) -> u32 {
    let deadzone = sanitize_range(config.deadzone, DEFAULT_DEADZONE, 0.0, 0.9);
    let bindings = &config.bindings;
    let mut bits = 0u32;

    let left_stick = apply_radial_deadzone(frame.left_stick, deadzone);
    let right_stick = apply_radial_deadzone(frame.right_stick, deadzone);
    let left_action = bindings.left_stick;
    let right_action = bindings.right_stick;
    if let Some(action) = left_action {
        let held = if right_action == Some(action) {
            let combined = combine_sticks(left_stick, right_stick);
            combined[0] != 0.0 || combined[1] != 0.0
        } else {
            left_stick[0] != 0.0 || left_stick[1] != 0.0
        };
        or_action(&mut bits, Some(action), held);
    }
    if let Some(action) = right_action
        && right_action != left_action
    {
        let held = right_stick[0] != 0.0 || right_stick[1] != 0.0;
        or_action(&mut bits, Some(action), held);
    }

    or_action(&mut bits, bindings.left_trigger, analog_down[0]);
    or_action(&mut bits, bindings.left_grip, analog_down[1]);
    or_action(&mut bits, bindings.right_trigger, analog_down[2]);
    or_action(&mut bits, bindings.right_grip, analog_down[3]);

    or_action(
        &mut bits,
        bindings.a,
        frame.is_pressed(VrHand::Right, VrButton::A),
    );
    or_action(
        &mut bits,
        bindings.b,
        frame.is_pressed(VrHand::Right, VrButton::B),
    );
    or_action(
        &mut bits,
        bindings.x,
        frame.is_pressed(VrHand::Left, VrButton::X),
    );
    or_action(
        &mut bits,
        bindings.y,
        frame.is_pressed(VrHand::Left, VrButton::Y),
    );
    or_action(
        &mut bits,
        bindings.menu,
        frame.is_pressed(VrHand::Left, VrButton::Menu)
            || frame.is_pressed(VrHand::Right, VrButton::Menu),
    );
    or_action(
        &mut bits,
        bindings.oculus,
        frame.is_pressed(VrHand::Left, VrButton::Oculus)
            || frame.is_pressed(VrHand::Right, VrButton::Oculus),
    );
    let left_click = frame.is_pressed(VrHand::Left, VrButton::StickClick);
    let right_click = frame.is_pressed(VrHand::Right, VrButton::StickClick);
    if left_click && right_click && bindings.both_stick_clicks.is_some() {
        or_action(&mut bits, bindings.both_stick_clicks, true);
    } else {
        or_action(&mut bits, bindings.left_stick_click, left_click);
        or_action(&mut bits, bindings.right_stick_click, right_click);
    }

    bits
}

/// The held game actions as a bitmask of [`GameAction::bit`] values.
///
/// Sticks contribute their bound action whenever the deadzoned stick is deflected. Triggers
/// and grips count as down at `trigger_threshold` or when their digital button bit is set.
/// A/B are read from the right controller, X/Y from the left, Menu and Oculus from either.
/// This function is stateless: a `sneak_toggle` latch or snap-turn hysteresis belongs in the
/// caller (see [`Edges`] and [`snap_requested`]).
pub fn action_bits(config: &InputConfig, frame: &VrInputFrame) -> u32 {
    let threshold = sanitize_range(config.trigger_threshold, 0.5, 0.01, 1.0);
    let analog_down = [
        trigger_down(frame, VrHand::Left, threshold),
        grip_down(frame, VrHand::Left, threshold),
        trigger_down(frame, VrHand::Right, threshold),
        grip_down(frame, VrHand::Right, threshold),
    ];
    action_bits_with_analog(config, frame, analog_down)
}

/// Sums two stick readings and clamps the result to the unit circle.
fn combine_sticks(first: [f32; 2], second: [f32; 2]) -> [f32; 2] {
    let sum = [first[0] + second[0], first[1] + second[1]];
    if !sum[0].is_finite() || !sum[1].is_finite() {
        return [0.0, 0.0];
    }
    let length_squared = sum[0] * sum[0] + sum[1] * sum[1];
    if length_squared > 1.0 {
        let length = length_squared.sqrt();
        [sum[0] / length, sum[1] / length]
    } else {
        sum
    }
}

fn raw_stick(stick: [f32; 2]) -> [f32; 2] {
    let axis = |value: f32| {
        if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    [axis(stick[0]), axis(stick[1])]
}

fn bound_stick_raw(
    config: &InputConfig,
    frame: &VrInputFrame,
    action: GameAction,
) -> Option<[f32; 2]> {
    let left_bound = config.bindings.left_stick == Some(action);
    let right_bound = config.bindings.right_stick == Some(action);
    match (left_bound, right_bound) {
        (false, false) => None,
        (true, false) => Some(raw_stick(frame.left_stick)),
        (false, true) => Some(raw_stick(frame.right_stick)),
        (true, true) => Some(combine_sticks(
            raw_stick(frame.left_stick),
            raw_stick(frame.right_stick),
        )),
    }
}

fn bound_stick(config: &InputConfig, frame: &VrInputFrame, action: GameAction) -> Option<[f32; 2]> {
    let deadzone = sanitize_range(config.deadzone, DEFAULT_DEADZONE, 0.0, 0.9);
    let left_bound = config.bindings.left_stick == Some(action);
    let right_bound = config.bindings.right_stick == Some(action);
    match (left_bound, right_bound) {
        (false, false) => None,
        (true, false) => Some(apply_radial_deadzone(frame.left_stick, deadzone)),
        (false, true) => Some(apply_radial_deadzone(frame.right_stick, deadzone)),
        (true, true) => Some(combine_sticks(
            apply_radial_deadzone(frame.left_stick, deadzone),
            apply_radial_deadzone(frame.right_stick, deadzone),
        )),
    }
}

/// Raw movement axes `[strafe right, forward]` for the stick(s) bound to [`GameAction::Move`]
/// before applying the deadzone.
///
/// Auto-sprint compares the raw forward axis against its threshold and analog movement reads
/// the raw magnitude, so callers feed these axes to [`crate::locomotion::LocomotionState`]
/// while [`movement_axes`] remains the deadzoned vector for action detection. Both sticks
/// bound to Move are summed and clamped to the unit circle exactly like [`movement_axes`].
pub fn raw_movement_axes(config: &InputConfig, frame: &VrInputFrame) -> [f32; 2] {
    bound_stick_raw(config, frame, GameAction::Move).unwrap_or([0.0, 0.0])
}

/// Deadzoned movement axes `[strafe right, forward]` for the stick(s) bound to
/// [`GameAction::Move`].
///
/// When both sticks are bound to Move their deadzoned readings are summed and clamped to the
/// unit circle; `action_bits` uses the same combined rule, so either stick alone moves at full
/// range and opposite equal deflections cancel coherently. Returns `[0.0, 0.0]` when neither
/// stick is bound to Move. Locomotion and auto-sprint should use [`raw_movement_axes`] so the
/// deadzone rescale does not move the sprint threshold.
pub fn movement_axes(config: &InputConfig, frame: &VrInputFrame) -> [f32; 2] {
    bound_stick(config, frame, GameAction::Move).unwrap_or([0.0, 0.0])
}

/// Deadzoned look axes `[yaw right, pitch up]` for the stick(s) bound to
/// [`GameAction::Turn`].
///
/// Follows the same combined-stick rule as [`movement_axes`]. Returns `[0.0, 0.0]` when
/// neither stick is bound to Turn. Camera turning should use [`raw_look_axes`] so the
/// deadzone rescale does not shift Vivecraft's strict `> 0.5` snap threshold or smooth
/// `10 * axis` scale.
pub fn look_axes(config: &InputConfig, frame: &VrInputFrame) -> [f32; 2] {
    bound_stick(config, frame, GameAction::Turn).unwrap_or([0.0, 0.0])
}

/// Raw look axes `[yaw right, pitch up]` for the stick(s) bound to [`GameAction::Turn`]
/// before applying the deadzone.
///
/// Both sticks bound to Turn are combined and clamped to the unit circle exactly like
/// [`look_axes`]. Returns `[0.0, 0.0]` when neither stick is bound to Turn. Use
/// `raw_look_axes(config, frame)[0]` for the raw horizontal turn axis consumed by
/// [`crate::comfort::SnapTurnState`] and [`crate::math::smooth_turn`].
pub fn raw_look_axes(config: &InputConfig, frame: &VrInputFrame) -> [f32; 2] {
    bound_stick_raw(config, frame, GameAction::Turn).unwrap_or([0.0, 0.0])
}

/// Actions and axes resolved from one [`VrInputFrame`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResolvedInput {
    /// Held actions as a bitmask of [`GameAction::bit`] values.
    pub actions: u32,
    /// Deadzoned movement axes `[strafe right, forward]`, magnitude `0..=1`.
    pub movement: [f32; 2],
    /// Deadzoned look axes `[yaw right, pitch up]`, magnitude `0..=1`.
    pub look: [f32; 2],
}

impl ResolvedInput {
    /// Whether the resolved actions include `action`.
    pub fn is_pressed(&self, action: GameAction) -> bool {
        self.actions & action.bit() != 0
    }
}

/// Resolves [`VrInputFrame`] through `config` into actions and deadzoned axes.
pub fn resolve_input(config: &InputConfig, frame: &VrInputFrame) -> ResolvedInput {
    ResolvedInput {
        actions: action_bits(config, frame),
        movement: movement_axes(config, frame),
        look: look_axes(config, frame),
    }
}

/// Per-control analog trigger/grip hysteresis state.
///
/// The release threshold is stored as `f32` bits so [`Edges`] keeps its `Eq` implementation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AnalogHysteresis {
    held: bool,
    release_threshold_bits: u32,
}

impl AnalogHysteresis {
    fn release_threshold(self) -> f32 {
        f32::from_bits(self.release_threshold_bits)
    }

    fn set_release_threshold(&mut self, threshold: f32) {
        self.release_threshold_bits = threshold.to_bits();
    }
}

/// Rising/falling edges of held action masks across updates.
///
/// Feed [`Edges::update`] with the result of [`action_bits`] (or use
/// [`Edges::update_actions`]); read the masks or the per-action helpers for the transition
/// that update observed.
///
/// [`Edges::update_actions`] adds release hysteresis for analog triggers and grips: each
/// control stores its own release threshold `max(trigger_threshold * 0.8, 0.01)` and stays
/// held until its analog value falls below that threshold (or its digital bit is released),
/// so a value hovering around the press threshold cannot chatter into repeated flanks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    held: u32,
    pressed: u32,
    released: u32,
    analog: [AnalogHysteresis; ANALOG_CONTROLS.len()],
}

impl Edges {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a new held mask and returns the actions that became held this update.
    pub fn update(&mut self, held: u32) -> u32 {
        self.pressed = held & !self.held;
        self.released = self.held & !held;
        self.held = held;
        self.pressed
    }

    /// Evaluates `config`/`frame` and advances the edges.
    ///
    /// Analog triggers and grips use per-control release hysteresis at
    /// `max(trigger_threshold * 0.8, 0.01)`.
    pub fn update_actions(&mut self, config: &InputConfig, frame: &VrInputFrame) -> u32 {
        let press_threshold = sanitize_range(config.trigger_threshold, 0.5, 0.01, 1.0);
        let release_threshold = (press_threshold * 0.8).max(0.01);
        let mut analog_down = [false; ANALOG_CONTROLS.len()];
        for (index, control) in ANALOG_CONTROLS.into_iter().enumerate() {
            let (value, digital) = analog_reading(frame, control);
            let hysteresis = &mut self.analog[index];
            hysteresis.set_release_threshold(release_threshold);
            let held = if digital {
                true
            } else if hysteresis.held {
                value >= hysteresis.release_threshold()
            } else {
                value >= press_threshold
            };
            hysteresis.held = held;
            analog_down[index] = held;
        }
        let held = action_bits_with_analog(config, frame, analog_down);
        self.update(held)
    }

    /// Held action mask after the last update.
    pub fn held(&self) -> u32 {
        self.held
    }

    /// Actions that rose on the last update.
    pub fn pressed(&self) -> u32 {
        self.pressed
    }

    /// Actions that fell on the last update.
    pub fn released(&self) -> u32 {
        self.released
    }

    pub fn is_held(&self, action: GameAction) -> bool {
        self.held & action.bit() != 0
    }

    pub fn just_pressed(&self, action: GameAction) -> bool {
        self.pressed & action.bit() != 0
    }

    pub fn just_released(&self, action: GameAction) -> bool {
        self.released & action.bit() != 0
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Right-stick snap-turn request with hysteresis, returning the turn direction.
///
/// Returns `Some(1.0)` for a right push and `Some(-1.0)` for a left push at most once per
/// push; the state stays disarmed (also across a threshold crossing in a new direction)
/// until the stick returns within `release` of centre. Multiply the direction by the snap
/// step in radians.
pub fn snap_requested(
    state: &mut SnapTurnState,
    stick_x: f32,
    threshold: f32,
    release: f32,
) -> Option<f32> {
    state.snap_turn_direction(stick_x, threshold, release)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() <= eps, "{a} != {b} (eps {eps})");
    }

    #[test]
    fn default_bindings_map_every_touch_plus_control() {
        let config = InputConfig::default();
        assert_eq!(config.deadzone, DEFAULT_DEADZONE);
        assert_eq!(config.deadzone, 0.05);
        assert_eq!(config.trigger_threshold, 0.5);
        assert!(config.sneak_toggle);
        let bindings = &config.bindings;
        assert_eq!(bindings.left_stick, Some(GameAction::Move));
        assert_eq!(bindings.right_stick, Some(GameAction::Turn));
        assert_eq!(bindings.right_trigger, Some(GameAction::Attack));
        assert_eq!(bindings.left_trigger, Some(GameAction::Teleport));
        assert_eq!(bindings.right_grip, Some(GameAction::HotbarNext));
        assert_eq!(bindings.left_grip, Some(GameAction::HotbarPrev));
        assert_eq!(bindings.a, Some(GameAction::Use));
        assert_eq!(bindings.b, Some(GameAction::Radial));
        assert_eq!(bindings.x, Some(GameAction::Inventory));
        assert_eq!(bindings.y, Some(GameAction::Pause));
        assert_eq!(bindings.menu, Some(GameAction::Pause));
        assert_eq!(bindings.oculus, Some(GameAction::Back));
        assert_eq!(bindings.right_stick_click, Some(GameAction::Sneak));
        assert_eq!(bindings.left_stick_click, Some(GameAction::Jump));
        assert_eq!(bindings.both_stick_clicks, Some(GameAction::Radial));

        let bits = |frame: VrInputFrame| action_bits(&config, &frame);
        assert_eq!(bits(VrInputFrame::default()), 0);
        assert_eq!(
            bits(VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            }),
            GameAction::Move.bit()
        );
        assert_eq!(
            bits(VrInputFrame {
                right_stick: [0.0, 1.0],
                ..Default::default()
            }),
            GameAction::Turn.bit()
        );
        assert_eq!(
            bits(VrInputFrame {
                right_trigger: 1.0,
                ..Default::default()
            }),
            GameAction::Attack.bit()
        );
        assert_eq!(
            bits(VrInputFrame {
                left_trigger: 1.0,
                ..Default::default()
            }),
            GameAction::Teleport.bit()
        );
        assert_eq!(
            bits(VrInputFrame {
                right_grip: 1.0,
                ..Default::default()
            }),
            GameAction::HotbarNext.bit()
        );
        assert_eq!(
            bits(VrInputFrame {
                left_grip: 1.0,
                ..Default::default()
            }),
            GameAction::HotbarPrev.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A)),
            GameAction::Use.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::B)),
            GameAction::Radial.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::X)),
            GameAction::Inventory.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Y)),
            GameAction::Pause.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Menu)),
            GameAction::Pause.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::Menu)),
            GameAction::Pause.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Oculus)),
            GameAction::Back.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::Oculus)),
            GameAction::Back.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::StickClick)),
            GameAction::Sneak.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::StickClick)),
            GameAction::Jump.bit()
        );
        assert_eq!(
            bits(
                VrInputFrame::default()
                    .with_pressed(VrHand::Left, VrButton::StickClick)
                    .with_pressed(VrHand::Right, VrButton::StickClick)
            ),
            GameAction::Radial.bit()
        );
        // Digital trigger/grip bits mirror the analog inputs.
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::Trigger)),
            GameAction::Attack.bit()
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Grip)),
            GameAction::HotbarPrev.bit()
        );
        // Hand-specific buttons don't fire from the wrong controller.
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Left, VrButton::A)),
            0
        );
        assert_eq!(
            bits(VrInputFrame::default().with_pressed(VrHand::Right, VrButton::ThumbRest)),
            0
        );
    }

    #[test]
    fn config_overrides_and_unbinds_bindings() {
        let config: InputConfig = serde_json::from_str(
            r#"{
                "deadzone": 0.3,
                "bindings": {
                    "a": "use",
                    "right_trigger": null,
                    "right_stick_click": "radial"
                }
            }"#,
        )
        .expect("valid partial input config");
        assert_eq!(config.deadzone, 0.3);
        assert_eq!(config.trigger_threshold, 0.5);
        assert!(config.sneak_toggle);
        assert_eq!(config.bindings.a, Some(GameAction::Use));
        assert_eq!(config.bindings.left_stick, Some(GameAction::Move));
        assert_eq!(config.bindings.right_trigger, None);
        assert_eq!(config.bindings.right_stick_click, Some(GameAction::Radial));
        assert_eq!(
            action_bits(
                &config,
                &VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A)
            ),
            GameAction::Use.bit()
        );
        assert_eq!(
            action_bits(
                &config,
                &VrInputFrame {
                    right_trigger: 1.0,
                    ..Default::default()
                }
            ),
            0
        );
        assert_eq!(
            action_bits(
                &config,
                &VrInputFrame::default().with_pressed(VrHand::Right, VrButton::StickClick)
            ),
            GameAction::Radial.bit()
        );
        // The overridden deadzone also applies to the stick->action threshold.
        assert_eq!(
            action_bits(
                &config,
                &VrInputFrame {
                    left_stick: [0.25, 0.0],
                    ..Default::default()
                }
            ),
            0
        );
        assert_eq!(
            action_bits(
                &config,
                &VrInputFrame {
                    left_stick: [0.8, 0.0],
                    ..Default::default()
                }
            ),
            GameAction::Move.bit()
        );

        // Round-trip through serde.
        let json = serde_json::to_string(&config).expect("serialize input config");
        let back: InputConfig = serde_json::from_str(&json).expect("deserialize input config");
        assert_eq!(back, config);
        let mut sanitized = config;
        sanitized.deadzone = 5.0;
        sanitized.trigger_threshold = f32::NAN;
        sanitized.sanitize();
        assert_eq!(sanitized.deadzone, 0.9);
        assert_eq!(sanitized.trigger_threshold, 0.5);
    }

    #[test]
    fn raw_movement_axes_ignore_deadzone_and_keep_auto_sprint_threshold() {
        let config = InputConfig {
            deadzone: 0.15,
            ..InputConfig::default()
        };
        let frame = VrInputFrame {
            left_stick: [0.0, 0.9],
            ..Default::default()
        };
        // The deadzoned action vector is rescaled down to ~0.882, but the raw axis stays 0.9.
        let deadzoned = config.movement_axes(&frame);
        assert_close(deadzoned[1], (0.9 - 0.15) / 0.85, 1e-6);
        let raw = config.raw_movement_axes(&frame);
        assert_close(raw[1], 0.9, 1e-6);
        assert_eq!(raw, raw_movement_axes(&config, &frame));
        // The raw forward axis at the threshold drives a real full sprint through
        // step_from_input (forwardImpulse=1.0, not 0.9 * sprint speed).
        let locomotion = crate::locomotion::LocomotionConfig::default();
        let mut state = crate::locomotion::LocomotionState::new();
        let mut last = crate::locomotion::LocomotionStep::default();
        for _ in 0..60 {
            last = state.step_from_input(&config, &frame, glam::Vec3::Z, false, &locomotion, 0.05);
        }
        assert!(last.sprinting);
        assert_close(state.speed(), locomotion.max_speed(true), 1e-3);
        // A full 1.0 raw forward still reaches full sprint speed.
        let full_frame = VrInputFrame {
            left_stick: [0.0, 1.0],
            ..Default::default()
        };
        assert_eq!(config.raw_movement_axes(&full_frame), [0.0, 1.0]);
        // Raw values are clamped component-wise (no radial normalize before threshold compare).
        let diagonal = VrInputFrame {
            left_stick: [0.9, 0.9],
            ..Default::default()
        };
        assert_eq!(config.raw_movement_axes(&diagonal), [0.9, 0.9]);
        // Binding/combine rules match movement_axes.
        let both = InputConfig {
            deadzone: 0.0,
            bindings: ActionBindings {
                right_stick: Some(GameAction::Move),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        let combined = VrInputFrame {
            left_stick: [0.0, 0.8],
            right_stick: [0.0, 0.8],
            ..Default::default()
        };
        assert_close(both.raw_movement_axes(&combined)[1], 1.0, 1e-6);
        let unbound = InputConfig {
            bindings: ActionBindings {
                left_stick: None,
                right_stick: Some(GameAction::Turn),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        assert_eq!(unbound.raw_movement_axes(&frame), [0.0, 0.0]);
        let invalid = VrInputFrame {
            left_stick: [f32::NAN, f32::INFINITY],
            ..Default::default()
        };
        assert_eq!(config.raw_movement_axes(&invalid), [0.0, 0.0]);
    }

    #[test]
    fn raw_look_axes_ignore_deadzone_and_use_strict_snap_threshold() {
        let config = InputConfig {
            deadzone: 0.15,
            ..InputConfig::default()
        };
        let frame = VrInputFrame {
            right_stick: [0.5, 0.0],
            ..Default::default()
        };
        // Deadzoned look axis is rescaled to 0.41/0.85, while the raw turn axis stays 0.5.
        let deadzoned = config.look_axes(&frame);
        assert_close(deadzoned[0], (0.5 - 0.15) / 0.85, 1e-6);
        let raw = config.raw_look_axes(&frame);
        assert_close(raw[0], 0.5, 1e-6);
        assert_eq!(raw, raw_look_axes(&config, &frame));
        // Vivecraft's strict > 0.5 snap test: exactly 0.5 does not snap, 0.51 does.
        let mut snap = SnapTurnState::new();
        assert_eq!(
            snap_requested(&mut snap, raw[0], 0.5, 0.25),
            None,
            "exactly 0.5 must not snap"
        );
        let pushed = VrInputFrame {
            right_stick: [0.51, 0.0],
            ..Default::default()
        };
        let raw_pushed = config.raw_look_axes(&pushed);
        assert_close(raw_pushed[0], 0.51, 1e-6);
        assert_eq!(
            snap_requested(&mut snap, raw_pushed[0], 0.5, 0.25),
            Some(1.0)
        );
        // Negative exact threshold also does not snap after re-arming.
        snap.reset();
        assert_eq!(snap_requested(&mut snap, -0.5, 0.5, 0.25), None);
        assert_eq!(snap_requested(&mut snap, -0.51, 0.5, 0.25), Some(-1.0));
        // Analog magnitude on the raw axis is not radially normalized/shifted.
        let diagonal = VrInputFrame {
            right_stick: [0.5, 0.9],
            ..Default::default()
        };
        assert_eq!(config.raw_look_axes(&diagonal), [0.5, 0.9]);
        // Unbound turn returns zero; combined sticks match look_axes rules.
        let unbound = InputConfig {
            bindings: ActionBindings {
                right_stick: None,
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        assert_eq!(unbound.raw_look_axes(&frame), [0.0, 0.0]);
        let invalid = VrInputFrame {
            right_stick: [f32::INFINITY, f32::NAN],
            ..Default::default()
        };
        assert_eq!(config.raw_look_axes(&invalid), [0.0, 0.0]);
    }

    #[test]
    fn axis_deadzone_and_digital_threshold_match_vivecraft() {
        // Utils.applyDeadzone: 0.05 default rescales outside the deadzone.
        assert_eq!(apply_axis_deadzone(0.05, 0.05), 0.0);
        assert_eq!(apply_axis_deadzone(-0.04, 0.05), 0.0);
        assert_close(apply_axis_deadzone(0.5, 0.05), 0.45 / 0.95, 1e-6);
        assert_close(apply_axis_deadzone(-0.5, 0.05), -(0.45 / 0.95), 1e-6);
        assert_close(apply_axis_deadzone(1.0, 0.05), 1.0, 1e-6);
        assert_eq!(apply_axis_deadzone(f32::NAN, 0.05), 0.0);
        assert_eq!(apply_axis_deadzone(0.5, 1.0), 0.0);
        // axisToDigitalMovement: >0.5 -> 1, <-0.5 -> -1, otherwise 0.
        assert_eq!(axis_to_digital_movement(0.5), 0.0);
        assert_eq!(axis_to_digital_movement(0.51), 1.0);
        assert_eq!(axis_to_digital_movement(-0.5), 0.0);
        assert_eq!(axis_to_digital_movement(-0.51), -1.0);
        assert_eq!(axis_to_digital_movement(f32::NAN), 0.0);
        assert_eq!(DIGITAL_AXIS_THRESHOLD, 0.5);
    }

    #[test]
    fn deadzone_shapes_move_and_look_vectors() {
        let dz = 0.2;
        assert_eq!(move_vector([0.1, 0.1], dz), [0.0, 0.0]);
        assert_eq!(move_vector([0.2, 0.0], dz), [0.0, 0.0]);
        assert_eq!(move_vector([f32::NAN, 0.0], dz), [0.0, 0.0]);
        assert_eq!(move_vector([1.0, 0.0], 1.0), [0.0, 0.0]);
        let moved = move_vector([0.5, 0.0], dz);
        assert_close(moved[0], 0.375, 1e-6);
        assert_eq!(moved[1], 0.0);
        let negative = move_vector([-0.6, 0.0], dz);
        assert_close(negative[0], -0.5, 1e-6);
        let diagonal = move_vector([1.0, 1.0], dz);
        assert_close(
            (diagonal[0] * diagonal[0] + diagonal[1] * diagonal[1]).sqrt(),
            1.0,
            1e-6,
        );
        assert_close(diagonal[0], diagonal[1], 1e-6);
        assert_eq!(move_vector([-0.5, 0.0], -1.0), [-0.5, 0.0]);

        let rate = 90f32.to_radians();
        let turn = look_delta([1.0, 0.0], dz, rate, 0.5);
        assert_close(turn[0], rate * 0.5, 1e-6);
        assert_eq!(turn[1], 0.0);
        let up = look_delta([0.0, 1.0], dz, rate, 0.5);
        assert_eq!(up[0], 0.0);
        assert_close(up[1], rate * 0.5, 1e-6);
        assert_eq!(look_delta([0.1, 0.1], dz, rate, 0.5), [0.0, 0.0]);
        assert_eq!(look_delta([1.0, 0.0], dz, rate, 0.0), [0.0, 0.0]);
        assert_eq!(look_delta([1.0, 0.0], dz, rate, -0.5), [0.0, 0.0]);
        assert_eq!(look_delta([1.0, 0.0], dz, -rate, 0.5), [0.0, 0.0]);

        let config = InputConfig::default();
        let frame = VrInputFrame {
            left_stick: [1.0, 0.0],
            right_stick: [0.0, -1.0],
            ..Default::default()
        };
        assert!(config.move_vector(&frame)[0] > 0.0);
        assert!(config.look_delta(&frame, rate, 0.25)[1] < 0.0);
    }

    #[test]
    fn config_move_and_look_sanitize_deadzone() {
        let mut config = InputConfig {
            deadzone: 2.0,
            ..Default::default()
        };
        let frame = VrInputFrame {
            left_stick: [1.0, 0.0],
            right_stick: [0.0, 1.0],
            ..Default::default()
        };
        let rate = 90f32.to_radians();
        // Deadzone 2.0 clamps to 0.9 just like action_bits, so full deflection still moves.
        assert_eq!(config.move_vector(&frame), [1.0, 0.0]);
        let looked = config.look_delta(&frame, rate, 0.5);
        assert_close(looked[0], 0.0, 1e-6);
        assert_close(looked[1], rate * 0.5, 1e-6);

        config.deadzone = -1.0;
        assert_eq!(config.move_vector(&frame), [1.0, 0.0]);
        assert_close(config.look_delta(&frame, rate, 0.5)[1], rate * 0.5, 1e-6);
        assert_close(move_vector([1.0, 0.0], 0.9)[0], 1.0, 1e-6);

        config.deadzone = f32::NAN;
        let rest = VrInputFrame::default();
        assert_eq!(config.move_vector(&rest), [0.0, 0.0]);
        assert_eq!(config.look_delta(&rest, rate, 0.5), [0.0, 0.0]);
    }

    #[test]
    fn edges_hysteresis_prevents_chatter_around_analog_thresholds() {
        let config = InputConfig {
            bindings: ActionBindings {
                left_grip: Some(GameAction::Sprint),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        }; // threshold 0.5, release 0.4
        for (button, use_grip) in [(GameAction::Attack, false), (GameAction::Sprint, true)] {
            let frame_with = |value: f32| VrInputFrame {
                right_trigger: if use_grip { 0.0 } else { value },
                left_grip: if use_grip { value } else { 0.0 },
                ..Default::default()
            };
            let mut edges = Edges::new();
            assert_eq!(
                edges.update_actions(&config, &frame_with(0.7)),
                button.bit()
            );
            assert!(edges.just_pressed(button));
            assert!(edges.is_held(button));
            // Fluctuating around the press threshold stays inside hysteresis: no flanks.
            for value in [0.49, 0.51, 0.48, 0.52, 0.45, 0.55, 0.41, 0.59] {
                assert_eq!(
                    edges.update_actions(&config, &frame_with(value)),
                    0,
                    "{button} at {value}"
                );
                assert!(edges.is_held(button), "{button} dropped at {value}");
                assert!(!edges.just_pressed(button));
                assert!(!edges.just_released(button));
            }
            // Dropping below release (0.4) releases exactly once.
            assert_eq!(edges.update_actions(&config, &frame_with(0.39)), 0);
            assert!(edges.just_released(button));
            assert!(!edges.is_held(button));
            // Below the press threshold after release does not press again.
            assert_eq!(edges.update_actions(&config, &frame_with(0.45)), 0);
            assert!(!edges.is_held(button));
            assert!(!edges.just_pressed(button));
            // Crossing the press threshold presses exactly once again.
            assert_eq!(
                edges.update_actions(&config, &frame_with(0.51)),
                button.bit()
            );
            assert!(edges.just_pressed(button));
            assert!(edges.is_held(button));
        }
    }

    #[test]
    fn edges_release_threshold_is_per_control_and_resets() {
        let config = InputConfig {
            bindings: ActionBindings {
                left_grip: Some(GameAction::Sprint),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        let mut edges = Edges::new();
        let mut frame = VrInputFrame {
            right_trigger: 0.7,
            left_grip: 0.7,
            ..Default::default()
        };
        assert_eq!(
            edges.update_actions(&config, &frame),
            GameAction::Attack.bit() | GameAction::Sprint.bit()
        );
        // Releasing the grip below its own hysteresis threshold only drops Sprint.
        frame.left_grip = 0.3;
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(edges.just_released(GameAction::Sprint));
        assert!(!edges.just_released(GameAction::Attack));
        assert!(edges.is_held(GameAction::Attack));
        // Reset clears both held masks and analog hysteresis state.
        edges.reset();
        frame.right_trigger = 0.0;
        frame.left_grip = 0.45;
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(!edges.is_held(GameAction::Sprint));
        assert!(!edges.is_held(GameAction::Attack));
    }

    #[test]
    fn edges_detect_trigger_and_click_flanks() {
        let config = InputConfig::default();
        let mut edges = Edges::new();
        let mut frame = VrInputFrame::default();
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(!edges.just_pressed(GameAction::Attack));

        // Analog trigger rising through the threshold is a single flank.
        frame.right_trigger = 0.4;
        assert_eq!(edges.update_actions(&config, &frame), 0);
        frame.right_trigger = 0.7;
        assert_eq!(
            edges.update_actions(&config, &frame),
            GameAction::Attack.bit()
        );
        assert!(edges.just_pressed(GameAction::Attack));
        assert!(edges.is_held(GameAction::Attack));
        assert!(!edges.just_pressed(GameAction::Jump));
        frame.right_trigger = 0.9;
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(!edges.just_pressed(GameAction::Attack));
        // Releasing drops the action and reports the falling edge.
        frame.right_trigger = 0.0;
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(edges.just_released(GameAction::Attack));
        assert!(!edges.is_held(GameAction::Attack));

        // Digital click A (Vivecraft Use): pressed once, held, released, pressed again.
        frame = VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A);
        assert_eq!(edges.update_actions(&config, &frame), GameAction::Use.bit());
        assert!(edges.just_pressed(GameAction::Use));
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(!edges.just_pressed(GameAction::Use));
        frame.set_pressed(VrHand::Right, VrButton::A, false);
        assert_eq!(edges.update_actions(&config, &frame), 0);
        assert!(edges.just_released(GameAction::Use));
        frame.set_pressed(VrHand::Right, VrButton::A, true);
        assert_eq!(edges.update_actions(&config, &frame), GameAction::Use.bit());
        assert!(edges.just_pressed(GameAction::Use));
        // Masks match the helpers.
        assert_eq!(edges.held(), GameAction::Use.bit());
        assert_eq!(edges.pressed(), GameAction::Use.bit());
        assert_eq!(edges.released(), 0);
        edges.reset();
        assert_eq!(edges.held(), 0);
    }

    #[test]
    fn snap_requested_fires_once_per_push_until_released() {
        let mut state = SnapTurnState::new();
        assert_eq!(snap_requested(&mut state, 0.3, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, 0.6, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, 0.7, 0.6, 0.25), Some(1.0));
        // Holding or pushing harder does not repeat the snap.
        assert_eq!(snap_requested(&mut state, 0.9, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, 0.4, 0.6, 0.25), None);
        // Returning to release re-arms silently.
        assert_eq!(snap_requested(&mut state, 0.2, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, 0.7, 0.6, 0.25), Some(1.0));
        assert_eq!(snap_requested(&mut state, 0.0, 0.6, 0.25), None);
        // Left push gives the opposite sign.
        assert_eq!(snap_requested(&mut state, -0.8, 0.6, 0.25), Some(-1.0));
        assert_eq!(snap_requested(&mut state, -0.9, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, -0.1, 0.6, 0.25), None);
        assert_eq!(snap_requested(&mut state, 0.65, 0.6, 0.25), Some(1.0));
    }

    #[test]
    fn game_action_round_trips_name_and_serde() {
        for action in GameAction::ALL {
            let name = action.to_string();
            assert_eq!(name, action.name());
            assert_eq!(name.parse::<GameAction>(), Ok(action));
            let json = serde_json::to_string(&action).expect("serialize action");
            assert_eq!(json, format!("\"{name}\""));
            let parsed: GameAction = serde_json::from_str(&json).expect("deserialize action");
            assert_eq!(parsed, action);
        }
        assert_eq!("  Attack ".parse::<GameAction>(), Ok(GameAction::Attack));
        let error = "warp".parse::<GameAction>().expect_err("unknown action");
        assert_eq!(error.input(), "warp");
        assert!(error.to_string().contains("warp"));
    }

    #[test]
    fn stick_clicks_map_to_jump_sneak_and_radial_chord() {
        let config = InputConfig::default();
        let left = VrInputFrame::default().with_pressed(VrHand::Left, VrButton::StickClick);
        let right = VrInputFrame::default().with_pressed(VrHand::Right, VrButton::StickClick);
        let both = VrInputFrame::default()
            .with_pressed(VrHand::Left, VrButton::StickClick)
            .with_pressed(VrHand::Right, VrButton::StickClick);
        assert_eq!(action_bits(&config, &left), GameAction::Jump.bit());
        assert_eq!(action_bits(&config, &right), GameAction::Sneak.bit());
        // Both clicks fire only the chord action, not Jump | Sneak.
        assert_eq!(action_bits(&config, &both), GameAction::Radial.bit());

        // Clearing the chord falls back to the individual click bindings.
        let fallback: InputConfig =
            serde_json::from_str(r#"{"bindings": {"both_stick_clicks": null}}"#)
                .expect("valid override");
        assert_eq!(fallback.bindings.both_stick_clicks, None);
        assert_eq!(fallback.bindings.left_stick_click, Some(GameAction::Jump));
        assert_eq!(
            action_bits(&fallback, &both),
            GameAction::Jump.bit() | GameAction::Sneak.bit()
        );
        // A custom single binding can replace teleport.
        let custom: InputConfig =
            serde_json::from_str(r#"{"bindings": {"left_stick_click": "inventory"}}"#)
                .expect("valid override");
        assert_eq!(action_bits(&custom, &left), GameAction::Inventory.bit());
    }

    #[test]
    fn axes_and_resolve_follow_bindings_and_deadzone() {
        let config = InputConfig {
            deadzone: 0.2,
            ..InputConfig::default()
        };
        let frame = VrInputFrame {
            left_stick: [0.6, 0.0],
            right_stick: [0.0, -0.5],
            right_trigger: 0.8,
            ..Default::default()
        };
        let movement = movement_axes(&config, &frame);
        assert_close(movement[0], 0.5, 1e-6);
        assert_eq!(movement[1], 0.0);
        let look = look_axes(&config, &frame);
        assert_eq!(look[0], 0.0);
        assert_close(look[1], -0.375, 1e-6);
        assert_eq!(config.movement_axes(&frame), movement);
        assert_eq!(config.look_axes(&frame), look);
        // Methods delegate to the same bound axes.
        assert_eq!(config.move_vector(&frame), movement);
        let delta = config.look_delta(&frame, 90f32.to_radians(), 0.5);
        assert_close(delta[1], -0.375 * 90f32.to_radians() * 0.5, 1e-6);

        let resolved = resolve_input(&config, &frame);
        assert_eq!(resolved, config.resolve(&frame));
        assert_eq!(
            resolved.actions,
            GameAction::Move.bit() | GameAction::Turn.bit() | GameAction::Attack.bit()
        );
        assert!(resolved.is_pressed(GameAction::Attack));
        assert!(!resolved.is_pressed(GameAction::Jump));
        assert_eq!(resolved.movement, movement);
        assert_eq!(resolved.look, look);

        // Swapping bindings swaps which stick feeds each axis.
        let swapped = InputConfig {
            bindings: ActionBindings {
                left_stick: Some(GameAction::Turn),
                right_stick: Some(GameAction::Move),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        let swapped_move = swapped.movement_axes(&frame);
        assert_close(swapped_move[1], -(0.5 - 0.05) / 0.95, 1e-6);
        let swapped_look = swapped.look_axes(&frame);
        assert_close(swapped_look[0], (0.6 - 0.05) / 0.95, 1e-6);
        assert_eq!(swapped.look_axes(&frame)[1], 0.0);

        // Unbinding both sticks disables both axes and actions.
        let unbound: InputConfig =
            serde_json::from_str(r#"{"bindings": {"left_stick": null, "right_stick": null}}"#)
                .expect("valid override");
        assert_eq!(unbound.movement_axes(&frame), [0.0, 0.0]);
        assert_eq!(unbound.look_axes(&frame), [0.0, 0.0]);
        assert_eq!(unbound.look_delta(&frame, 1.0, 0.1), [0.0, 0.0]);
        assert_eq!(action_bits(&unbound, &frame), GameAction::Attack.bit());
        // Invalid inputs collapse to zero axes instead of NaN.
        let broken = VrInputFrame {
            left_stick: [f32::NAN, 1.0],
            right_stick: [f32::INFINITY, 0.0],
            ..Default::default()
        };
        assert_eq!(movement_axes(&config, &broken), [0.0, 0.0]);
        assert_eq!(look_axes(&config, &broken), [0.0, 0.0]);
        assert_eq!(config.look_delta(&broken, f32::NAN, 0.1), [0.0, 0.0]);
    }

    #[test]
    fn both_sticks_bound_to_move_combine_and_match_action_bits() {
        let config = InputConfig {
            deadzone: 0.0,
            bindings: ActionBindings {
                right_stick: Some(GameAction::Move),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        // Deflecting only the right stick moves and marks Move, matching movement_axes.
        let right_only = VrInputFrame {
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        assert_eq!(config.movement_axes(&right_only), [1.0, 0.0]);
        assert_eq!(action_bits(&config, &right_only), GameAction::Move.bit());
        let left_only = VrInputFrame {
            left_stick: [0.0, 0.5],
            ..Default::default()
        };
        assert_eq!(config.movement_axes(&left_only), [0.0, 0.5]);
        assert_eq!(action_bits(&config, &left_only), GameAction::Move.bit());
        // Summed sticks clamp to the unit circle instead of exceeding stick range.
        let both = VrInputFrame {
            left_stick: [0.0, 0.8],
            right_stick: [0.0, 0.8],
            ..Default::default()
        };
        let movement = config.movement_axes(&both);
        assert_close(movement[0], 0.0, 1e-6);
        assert_close(movement[1], 1.0, 1e-6);
        assert_eq!(action_bits(&config, &both), GameAction::Move.bit());
        // Opposite equal deflections cancel in both axes and action bits coherently.
        let opposite = VrInputFrame {
            left_stick: [0.5, 0.0],
            right_stick: [-0.5, 0.0],
            ..Default::default()
        };
        assert_eq!(config.movement_axes(&opposite), [0.0, 0.0]);
        assert_eq!(action_bits(&config, &opposite), 0);
        // The same rule applies to Turn when both sticks are bound there.
        let turn_both = InputConfig {
            deadzone: 0.0,
            bindings: ActionBindings {
                left_stick: Some(GameAction::Turn),
                right_stick: Some(GameAction::Turn),
                ..ActionBindings::default()
            },
            ..InputConfig::default()
        };
        assert_eq!(turn_both.look_axes(&right_only), [1.0, 0.0]);
        assert_eq!(action_bits(&turn_both, &right_only), GameAction::Turn.bit());
        assert_eq!(turn_both.movement_axes(&right_only), [0.0, 0.0]);
    }
}
