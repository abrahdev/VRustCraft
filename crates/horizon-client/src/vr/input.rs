//! Pure frame state over [`horizon_xr::input`]: held actions, edges, movement vector and the
//! Game actions the game layer will consume (T2/T4).
//!
//! The OpenXR action adapter (`vr/actions.rs`, Android) produces a [`VrInputFrame`]; this
//! type applies the `InputConfig` mapping and analog hysteresis once per frame.

use glam::{Quat, Vec2, Vec3};
use horizon_vr_ui::{
    LaserInput, PointerButton, PointerEvent, PointerModifiers, Pose as UiPose, StarlingScreen,
};
use horizon_xr::input::{
    Edges, InputConfig, VrButton, VrHand, VrInputFrame, apply_radial_deadzone,
};
use horizon_xr::math::Pose as XrPose;
use horizon_xr::{GameAction, VrConfig};
use winit::dpi::PhysicalPosition;
use winit::event::{
    DeviceId, ElementState, Modifiers, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::keyboard::ModifiersState;

/// One controller pose (aim or grip) with an explicit tracking-validity flag.
///
/// Coordinates use the OpenXR convention (right-handed, `+Y` up, `-Z` forward, metres) in
/// the OpenXR reference space the action spaces were located in: `STAGE` when the runtime
/// offers it, or `LOCAL` fallback otherwise (the same reference space as
/// `XrFrameDriver`/`EyeFrame::pose`, documented by `vr::actions::VrActions` on Android).
/// `-Z` is the aim ray direction for an aim pose and the controller's grip axis for a grip
/// pose. To place a pose in the Minecraft game world, compose it with the rig's
/// stage-to-world transform (`VrRig::stage_world()` / `horizon_xr::math::world_from_stage`).
///
/// `position` and `orientation` are always sanitized: non-finite components become `0`,
/// coordinates are clamped to `±`[`horizon_xr::math::MAX_POSE_COORDINATE`], and a zero or
/// non-finite quaternion falls back to identity. `valid` is true only when both OpenXR
/// `POSITION_VALID` and `ORIENTATION_VALID` flags were set and the raw pose was finite and
/// non-degenerate; consumers must check it before using the pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPose {
    /// Position in metres in the OpenXR reference space.
    pub position: Vec3,
    /// Unit orientation quaternion in the same reference space.
    pub orientation: Quat,
    /// Whether the runtime reported both position and orientation as valid.
    pub valid: bool,
}

impl Default for HandPose {
    fn default() -> Self {
        Self::INVALID
    }
}

impl HandPose {
    /// Zero position, identity orientation, marked invalid.
    pub const INVALID: Self = Self {
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
        valid: false,
    };

    /// Zero position, identity orientation, marked valid (useful in tests/builders).
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        orientation: Quat::IDENTITY,
        valid: true,
    };

    /// Builds a valid sanitized pose from a position and orientation.
    pub fn new(position: Vec3, orientation: Quat) -> Self {
        Self::from_pose(
            XrPose {
                position,
                orientation,
            },
            true,
        )
    }

    /// Builds a sanitized pose from an existing [`XrPose`], with an explicit validity flag.
    pub fn from_pose(pose: XrPose, valid: bool) -> Self {
        let length_squared = pose.orientation.length_squared();
        let well_formed = pose.position.is_finite()
            && pose.orientation.is_finite()
            && length_squared.is_finite()
            && length_squared > 1e-12;
        let sanitized = XrPose::new(pose.position, pose.orientation);
        Self {
            position: sanitized.position,
            orientation: sanitized.orientation,
            valid: valid && well_formed,
        }
    }

    /// Builds a sanitized pose from OpenXR `(x, y, z, w)` quaternion and `(x, y, z)`
    /// position arrays, plus the combined `POSITION_VALID | ORIENTATION_VALID` flag result.
    ///
    /// Missing flags or non-finite/degenerate raw values make the pose invalid (`valid =
    /// false`), while the returned fields remain finite.
    pub fn from_xr_quat_pos(orientation: [f32; 4], position: [f32; 3], flags_valid: bool) -> Self {
        let pose = XrPose {
            position: Vec3::from_array(position),
            orientation: Quat::from_xyzw(
                orientation[0],
                orientation[1],
                orientation[2],
                orientation[3],
            ),
        };
        Self::from_pose(pose, flags_valid)
    }

    /// The sanitized [`XrPose`] form of this pose.
    pub fn pose(self) -> XrPose {
        XrPose::new(self.position, self.orientation)
    }

    /// The local `-Z` forward direction in the parent reference space.
    pub fn forward(self) -> Vec3 {
        self.pose().forward()
    }
}

/// Left/right controller poses for one synchronized frame: OpenXR `aim` and `grip` per hand.
///
/// Arrays are indexed by [`VrHand::index`] (`0` = left, `1` = right). All poses are in the
/// OpenXR reference space (`STAGE`, or `LOCAL` fallback) described on [`HandPose`]; each
/// pose carries its own [`HandPose::valid`] flag so a missing controller or tracking loss
/// only invalidates that pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPoses {
    /// Aim poses (ray origin/orientation, `-Z` forward), indexed by [`VrHand::index`].
    pub aim: [HandPose; 2],
    /// Grip poses (controller grip origin/orientation), indexed by [`VrHand::index`].
    pub grip: [HandPose; 2],
}

impl Default for HandPoses {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl HandPoses {
    /// Both hands' aim and grip poses invalid.
    pub const EMPTY: Self = Self {
        aim: [HandPose::INVALID; 2],
        grip: [HandPose::INVALID; 2],
    };

    /// This hand's aim pose.
    pub fn aim(&self, hand: VrHand) -> HandPose {
        self.aim[hand.index()]
    }

    /// This hand's grip pose.
    pub fn grip(&self, hand: VrHand) -> HandPose {
        self.grip[hand.index()]
    }
}

/// An invalid [`UiPose`] (non-finite position) for a frame without a tracked aim hand.
/// `LaserPointer::update` treats it as a lost ray: hover clears and captured buttons release.
pub fn invalid_ui_pose() -> UiPose {
    UiPose {
        position: Vec3::splat(f32::NAN),
        orientation: Quat::IDENTITY,
    }
}

/// The active UI laser hand's aim pose: prefers the right hand when tracked, falls back to
/// the left, and returns `None` when neither aim pose is valid.
pub fn active_aim_pose(poses: &HandPoses) -> Option<(VrHand, UiPose)> {
    for hand in [VrHand::Right, VrHand::Left] {
        let aim = poses.aim(hand);
        if aim.valid {
            let pose = UiPose::new(aim.position, aim.orientation);
            return Some((hand, pose));
        }
    }
    None
}

/// Build the [`LaserInput`] for one frame's VR UI laser from the active hand's aim pose and
/// the hand's trigger/grip/stick controls (right stick scroll passed sparingly as fractional
/// wheel detents; the laser accumulates them).
pub fn ui_laser_input(
    frame: &VrInputFrame,
    poses: &HandPoses,
    modifiers: PointerModifiers,
) -> LaserInput {
    let active = active_aim_pose(poses);
    let aim = active.map_or_else(invalid_ui_pose, |(_, pose)| pose);
    let analog = |value: f32, pressed: bool| if pressed { value.max(1.0) } else { value };
    // Vivecraft's Oculus Touch GUI bindings: right trigger = left click, A = right click,
    // right grip = middle click, left grip = Shift, right stick = scroll.
    let trigger = analog(
        frame.trigger(VrHand::Right),
        frame.is_pressed(VrHand::Right, VrButton::Trigger),
    );
    let secondary = if frame.is_pressed(VrHand::Right, VrButton::A) {
        1.0
    } else {
        0.0
    };
    let middle = analog(
        frame.grip(VrHand::Right),
        frame.is_pressed(VrHand::Right, VrButton::Grip),
    );
    let shift = frame.is_pressed(VrHand::Left, VrButton::Grip) || frame.grip(VrHand::Left) >= 0.5;
    let mut modifiers = modifiers;
    if shift {
        modifiers.shift = true;
    }
    let stick_y = if frame.right_stick[1].is_finite() {
        frame.right_stick[1]
    } else {
        0.0
    };
    let scroll = if stick_y.abs() > 0.5 {
        stick_y.signum() * 0.1
    } else {
        0.0
    };
    LaserInput {
        aim,
        trigger,
        secondary,
        middle,
        modifiers,
        scroll,
    }
}

/// Convert one laser [`PointerEvent`] (Starling GUI coordinates) into the equivalent
/// synthetic window event for `Game::handle_window_event(..., InputOrigin::Agent)`.
///
/// `Move` uses [`StarlingScreen::gui_to_window`] so the game's `interface_point` recovers the
/// same GUI cursor position. Non-finite or zero-effect events return `None`.
pub fn pointer_event_to_window_event(
    event: PointerEvent,
    screen: &StarlingScreen,
) -> Option<WindowEvent> {
    let device_id = DeviceId::dummy();
    match event {
        PointerEvent::Move { x, y } => {
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            let position = screen.gui_to_window(Vec2::new(x, y));
            if !position.is_finite() {
                return None;
            }
            Some(WindowEvent::CursorMoved {
                device_id,
                position: PhysicalPosition::new(f64::from(position.x), f64::from(position.y)),
            })
        }
        PointerEvent::Down { button } => Some(WindowEvent::MouseInput {
            device_id,
            state: ElementState::Pressed,
            button: pointer_mouse_button(button),
        }),
        PointerEvent::Up { button } => Some(WindowEvent::MouseInput {
            device_id,
            state: ElementState::Released,
            button: pointer_mouse_button(button),
        }),
        PointerEvent::Scroll { delta } => {
            if !delta.is_finite() || delta == 0.0 {
                return None;
            }
            Some(WindowEvent::MouseWheel {
                device_id,
                delta: MouseScrollDelta::LineDelta(0.0, delta),
                phase: TouchPhase::Moved,
            })
        }
        PointerEvent::ModifiersChanged(modifiers) => {
            let mut state = ModifiersState::empty();
            state.set(ModifiersState::SHIFT, modifiers.shift);
            state.set(ModifiersState::CONTROL, modifiers.ctrl);
            state.set(ModifiersState::ALT, modifiers.alt);
            Some(WindowEvent::ModifiersChanged(Modifiers::from(state)))
        }
    }
}

fn pointer_mouse_button(button: PointerButton) -> MouseButton {
    match button {
        PointerButton::Primary => MouseButton::Left,
        PointerButton::Secondary => MouseButton::Right,
        PointerButton::Middle => MouseButton::Middle,
    }
}

/// Convert a sequence of laser pointer events into synthetic window events in order.
pub fn pointer_events_to_window_events(
    events: impl IntoIterator<Item = PointerEvent>,
    screen: &StarlingScreen,
) -> Vec<WindowEvent> {
    events
        .into_iter()
        .filter_map(|event| pointer_event_to_window_event(event, screen))
        .collect()
}

/// Per-frame input state mapped through `InputConfig`.
#[derive(Clone, Debug, Default)]
pub struct VrInputState {
    edges: Edges,
    frame: VrInputFrame,
}

impl VrInputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one OpenXR frame, returning the actions that became held this frame.
    pub fn update(&mut self, config: &InputConfig, frame: VrInputFrame) -> u32 {
        let pressed = self.edges.update_actions(config, &frame);
        self.frame = frame;
        pressed
    }

    /// The latest raw frame.
    pub fn frame(&self) -> &VrInputFrame {
        &self.frame
    }

    /// Held action mask.
    pub fn held(&self) -> u32 {
        self.edges.held()
    }

    /// Actions that rose on the last update.
    pub fn just_pressed_mask(&self) -> u32 {
        self.edges.pressed()
    }

    pub fn is_held(&self, action: GameAction) -> bool {
        self.edges.is_held(action)
    }

    pub fn just_pressed(&self, action: GameAction) -> bool {
        self.edges.just_pressed(action)
    }

    pub fn just_released(&self, action: GameAction) -> bool {
        self.edges.just_released(action)
    }

    /// Deadzoned left-stick movement `[x strafe right, y forward]`.
    pub fn move_vector(&self, config: &InputConfig) -> [f32; 2] {
        config.move_vector(&self.frame)
    }

    /// Reset latches and held actions (focus loss, session stop).
    pub fn reset(&mut self) {
        self.edges.reset();
        self.frame = VrInputFrame::default();
    }
}

/// Retains the last valid OpenXR input sample across frames where `sync_and_read` fails.
///
/// The hook starts each rendered frame with [`Self::begin_sample`] and records a valid sample
/// with [`Self::sample_ok`]. [`Self::take`] returns the fresh sample or falls back to the last
/// valid one, updating `last` only with valid samples. [`Self::reset`] clears both so a failed
/// first sample after a reset does not replay stale buttons/triggers.
#[derive(Clone, Debug, Default)]
pub struct RetainedInput {
    pending: Option<VrInputFrame>,
    last: VrInputFrame,
}

impl RetainedInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start one frame's sampling (invalidates any unconsumed pending value).
    pub fn begin_sample(&mut self) {
        self.pending = None;
    }

    /// Record a valid sample for this frame.
    pub fn sample_ok(&mut self, frame: VrInputFrame) {
        self.pending = Some(frame);
    }

    /// Take this frame's sample, or the last valid one when the sample was missing/failed.
    pub fn take(&mut self) -> VrInputFrame {
        if let Some(frame) = self.pending.take() {
            self.last = frame;
        }
        self.last.clone()
    }

    /// Clear pending and last valid input (pause/resume/focus loss/release).
    pub fn reset(&mut self) {
        self.pending = None;
        self.last = VrInputFrame::default();
    }
}

/// Whether a frame must keep every VR control released after a focus loss, pause, skipped
/// frame or aborted frame. `suppress` stays armed while any control is still non-neutral and
/// clears once everything is released (returning true for that neutral frame too, so the
/// first frame after a reset always outputs zero rather than replaying a held trigger).
pub fn suppressed_frame(suppress: &mut bool, any_held: bool) -> bool {
    if !*suppress {
        return false;
    }
    if !any_held {
        *suppress = false;
    }
    true
}

/// Virtual held controls the VR adapter drives through the game's existing key/mouse routes.
pub const KEY_FORWARD: u16 = 1 << 0;
pub const KEY_BACK: u16 = 1 << 1;
pub const KEY_LEFT: u16 = 1 << 2;
pub const KEY_RIGHT: u16 = 1 << 3;
pub const KEY_JUMP: u16 = 1 << 4;
pub const KEY_SNEAK: u16 = 1 << 5;
pub const KEY_SPRINT: u16 = 1 << 6;

pub const MOUSE_ATTACK: u8 = 1 << 0;
pub const MOUSE_USE: u8 = 1 << 1;

/// One-shot actions synthesized as a press/release tap of the corresponding game key.
pub const TAP_INVENTORY: u16 = 1 << 0;
pub const TAP_DROP: u16 = 1 << 1;
pub const TAP_PAUSE: u16 = 1 << 2;
/// Menu confirm (Enter/Space) from A or right trigger on a non-gameplay screen.
pub const TAP_CONFIRM: u16 = 1 << 3;
/// Menu back/cancel (Escape) from B on a non-gameplay screen.
pub const TAP_BACK: u16 = 1 << 4;
pub const TAP_NAV_UP: u16 = 1 << 5;
pub const TAP_NAV_DOWN: u16 = 1 << 6;
pub const TAP_NAV_LEFT: u16 = 1 << 7;
pub const TAP_NAV_RIGHT: u16 = 1 << 8;
pub const TAP_HOTBAR_NEXT: u16 = 1 << 9;
pub const TAP_HOTBAR_PREV: u16 = 1 << 10;

/// Desired control state for one rendered frame, before the game adapter emits transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VrControlOutput {
    /// Held key bitmask of the `KEY_*` constants.
    pub keys: u16,
    /// Held mouse button bitmask of the `MOUSE_*` constants.
    pub mouse: u8,
    /// Press/release taps of the `TAP_*` constants.
    pub taps: u16,
}

/// Pure VR control mapping state (movement, actions, sneak ownership and one-shot taps).
///
/// The adapter keeps the previous [`VrControlOutput`] and emits key/mouse transitions through
/// the real input pipeline; this type owns only the latch that needs memory across frames.
/// Sneak has one owner: when `InputConfig::sneak_toggle` is on and the game's own
/// `toggle_crouch` is off, this latch toggles and is sent as a coherent held key; otherwise
/// the physical held state is sent and the game's toggle setting (if on) is the sole owner.
#[derive(Clone, Debug, Default)]
pub struct VrControlState {
    sneak_latched: bool,
    /// Sprint's toggle latch when the game's own `toggle_sprint` is on, mirroring the
    /// sneak latch's single-owner rule: the VR state flips it on the press edge and sends a
    /// coherent held key, so releasing the grip never leaves the game's toggle latched.
    sprint_latched: bool,
    /// Last menu navigation direction `(x, y)` (y positive is forward/up), so one stick push
    /// produces one arrow tap instead of repeating every frame.
    menu_nav: (i8, i8),
    /// Previous raw button masks, for physical A/B menu edges independent of remapping.
    frame_pressed: [u32; 2],
}

impl VrControlState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget latches (focus loss, skipped frames, leaving the game loop).
    pub fn reset(&mut self) {
        self.sneak_latched = false;
        self.sprint_latched = false;
        self.menu_nav = (0, 0);
        self.frame_pressed = [0; 2];
    }

    pub fn sneak_latched(&self) -> bool {
        self.sneak_latched
    }

    pub fn sprint_latched(&self) -> bool {
        self.sprint_latched
    }

    /// Map one sampled VR frame to the desired controls (the game's own `toggle_sprint` off).
    pub fn next(
        &mut self,
        input: &VrInputState,
        config: &VrConfig,
        game_toggle_crouch: bool,
        playing: bool,
    ) -> VrControlOutput {
        self.next_with_toggles(input, config, game_toggle_crouch, false, playing)
    }

    /// Map one sampled VR frame to the desired controls.
    ///
    /// Pause/Back is a tap on every screen. Outside gameplay the sticks navigate menus
    /// (arrows), A/right trigger confirm (Enter) and B goes back (Escape), while all held
    /// gameplay controls are released (and the sneak/sprint latches cleared). `sneak` is
    /// latched by VR only when the game's own toggle is off (the game owns `toggle_crouch`);
    /// `sprint` is latched here when `game_toggle_sprint` is on so the same press flips it
    /// coherently and the adapter can drive `toggles` as a held state without a stale latch.
    pub fn next_with_toggles(
        &mut self,
        input: &VrInputState,
        config: &VrConfig,
        game_toggle_crouch: bool,
        game_toggle_sprint: bool,
        playing: bool,
    ) -> VrControlOutput {
        let mut out = VrControlOutput::default();
        let raw = input.frame().pressed;
        let right = VrHand::Right.index();
        let a_edge = raw[right] & VrButton::A.bit() != 0
            && self.frame_pressed[right] & VrButton::A.bit() == 0;
        let b_edge = raw[right] & VrButton::B.bit() != 0
            && self.frame_pressed[right] & VrButton::B.bit() == 0;
        self.frame_pressed = raw;
        if input.just_pressed(GameAction::Pause) || input.just_pressed(GameAction::Back) {
            out.taps |= TAP_PAUSE;
        }
        if !playing {
            self.sneak_latched = false;
            self.sprint_latched = false;
            // A or a trigger confirms; B (or a stick click) goes back; X opens inventory.
            // Physical A/B stay menu semantics even when they are mapped to gameplay actions.
            let confirm = a_edge
                || input.just_pressed(GameAction::Use)
                || input.just_pressed(GameAction::Attack);
            let back = b_edge
                || input.just_pressed(GameAction::Back)
                || input.just_pressed(GameAction::Sneak);
            if confirm {
                out.taps |= TAP_CONFIRM;
            }
            if back {
                out.taps |= TAP_BACK;
            }
            if input.just_pressed(GameAction::Inventory) {
                out.taps |= TAP_INVENTORY;
            }
            let direction = menu_direction(input, config);
            if direction != self.menu_nav {
                self.menu_nav = direction;
                match direction {
                    (0, 1) => out.taps |= TAP_NAV_UP,
                    (0, -1) => out.taps |= TAP_NAV_DOWN,
                    (1, 0) => out.taps |= TAP_NAV_RIGHT,
                    (-1, 0) => out.taps |= TAP_NAV_LEFT,
                    _ => {}
                }
            }
            return out;
        }
        self.menu_nav = (0, 0);
        let [strafe, forward] = input.move_vector(&config.input);
        let raw = config.input.raw_movement_axes(input.frame());
        if forward > 0.25 {
            out.keys |= KEY_FORWARD;
        }
        if forward < -0.25 {
            out.keys |= KEY_BACK;
        }
        if strafe > 0.25 {
            out.keys |= KEY_RIGHT;
        }
        if strafe < -0.25 {
            out.keys |= KEY_LEFT;
        }
        let auto_sprint =
            config.locomotion.auto_sprint && raw[1] >= config.locomotion.sprint_threshold;
        let sprint = if game_toggle_sprint {
            if input.just_pressed(GameAction::Sprint) {
                self.sprint_latched = !self.sprint_latched;
            }
            self.sprint_latched || auto_sprint
        } else {
            self.sprint_latched = false;
            input.is_held(GameAction::Sprint) || auto_sprint
        };
        if sprint {
            out.keys |= KEY_SPRINT;
        }
        if input.is_held(GameAction::Jump) {
            out.keys |= KEY_JUMP;
        }
        let sneak = if config.input.sneak_toggle && !game_toggle_crouch {
            if input.just_pressed(GameAction::Sneak) {
                self.sneak_latched = !self.sneak_latched;
            }
            self.sneak_latched
        } else {
            input.is_held(GameAction::Sneak)
        };
        if sneak {
            out.keys |= KEY_SNEAK;
        }
        if input.is_held(GameAction::Attack) {
            out.mouse |= MOUSE_ATTACK;
        }
        if input.is_held(GameAction::Use) {
            out.mouse |= MOUSE_USE;
        }
        if input.just_pressed(GameAction::Inventory) {
            out.taps |= TAP_INVENTORY;
        }
        if input.just_pressed(GameAction::Drop) {
            out.taps |= TAP_DROP;
        }
        if input.just_pressed(GameAction::HotbarNext) {
            out.taps |= TAP_HOTBAR_NEXT;
        }
        if input.just_pressed(GameAction::HotbarPrev) {
            out.taps |= TAP_HOTBAR_PREV;
        }
        out
    }
}

/// Dominant menu navigation direction from either stick, with a high engage threshold so a
/// resting thumb does not move focus. Returns `(x, y)` with y positive forward/up, or `(0, 0)`.
fn menu_direction(input: &VrInputState, config: &VrConfig) -> (i8, i8) {
    let left = input.move_vector(&config.input);
    let right = apply_radial_deadzone(input.frame().right_stick, config.input.deadzone);
    let left_len = left[0] * left[0] + left[1] * left[1];
    let right_len = right[0] * right[0] + right[1] * right[1];
    let [x, y] = if left_len >= right_len { left } else { right };
    let threshold = 0.5;
    if x.abs() < threshold && y.abs() < threshold {
        return (0, 0);
    }
    if x.abs() >= y.abs() {
        if x > 0.0 { (1, 0) } else { (-1, 0) }
    } else if y > 0.0 {
        (0, 1)
    } else {
        (0, -1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_xr::{VrButton, VrHand};

    #[test]
    fn hand_pose_sanitizes_and_requires_valid_flags() {
        let good = HandPose::from_xr_quat_pos([0.0, 0.0, 0.0, 2.0], [1.0, -2.0, 3.5], true);
        assert!(good.valid);
        assert_eq!(good.position, Vec3::new(1.0, -2.0, 3.5));
        assert!((good.orientation.length() - 1.0).abs() < 1e-5);
        assert!((good.forward() - Vec3::NEG_Z).length() < 1e-5);

        // Missing flags make the pose invalid but leave finite fields.
        let untracked = HandPose::from_xr_quat_pos([0.0, 0.0, 0.0, 1.0], [1.0, 2.0, 3.0], false);
        assert!(!untracked.valid);
        assert!(untracked.position.is_finite() && untracked.orientation.is_finite());

        // NaN/Inf position or orientation never produce NaN poses and are invalid.
        let broken = HandPose::from_xr_quat_pos(
            [f32::NAN, 0.0, 0.0, 0.0],
            [f32::INFINITY, f32::NAN, f32::NEG_INFINITY],
            true,
        );
        assert!(!broken.valid);
        assert_eq!(broken.position, Vec3::ZERO);
        assert_eq!(broken.orientation, Quat::IDENTITY);
        assert!(broken.pose().position.is_finite());
        assert!(broken.pose().orientation.is_finite());

        // A zero/degenerate quaternion falls back to identity and is invalid.
        let zero_q = HandPose::from_xr_quat_pos([0.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0], true);
        assert!(!zero_q.valid);
        assert_eq!(zero_q.orientation, Quat::IDENTITY);

        // Huge coordinates clamp to the shared pose bound instead of overflowing.
        let huge = HandPose::new(Vec3::new(1.0e20, 0.0, 0.0), Quat::IDENTITY);
        assert!(huge.valid);
        assert_eq!(huge.position.x, horizon_xr::math::MAX_POSE_COORDINATE);
        assert!(huge.position.is_finite());

        // Rotated poses report the rotated -Z forward axis.
        let turned = HandPose::new(
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        assert!((turned.forward() - Vec3::NEG_X).length() < 1e-5);
        assert_eq!(HandPose::default(), HandPose::INVALID);
    }

    #[test]
    fn hand_poses_map_aim_and_grip_by_hand() {
        let left_aim = HandPose::new(Vec3::new(-0.2, 1.0, -0.5), Quat::IDENTITY);
        let right_aim = HandPose::new(Vec3::new(0.2, 1.0, -0.5), Quat::IDENTITY);
        let left_grip = HandPose::new(Vec3::new(-0.15, 0.9, -0.4), Quat::from_rotation_y(0.25));
        let right_grip = HandPose::new(Vec3::new(0.15, 0.9, -0.4), Quat::from_rotation_y(-0.25));
        let poses = HandPoses {
            aim: [left_aim, right_aim],
            grip: [left_grip, right_grip],
        };
        assert_eq!(VrHand::Left.index(), 0);
        assert_eq!(VrHand::Right.index(), 1);
        assert_eq!(poses.aim(VrHand::Left), left_aim);
        assert_eq!(poses.aim(VrHand::Right), right_aim);
        assert_eq!(poses.grip(VrHand::Left), left_grip);
        assert_eq!(poses.grip(VrHand::Right), right_grip);

        let empty = HandPoses::default();
        assert_eq!(empty, HandPoses::EMPTY);
        for hand in VrHand::ALL {
            assert!(!empty.aim(hand).valid, "aim {hand:?}");
            assert!(!empty.grip(hand).valid, "grip {hand:?}");
        }
    }

    #[test]
    fn mapping_and_edges_come_from_horizon_xr() {
        let config = InputConfig::default();
        let mut state = VrInputState::new();
        let frame = VrInputFrame {
            left_stick: [1.0, 0.0],
            right_trigger: 1.0,
            ..Default::default()
        };
        let pressed = state.update(&config, frame);
        assert_eq!(
            pressed,
            GameAction::Attack.bit() | GameAction::Move.bit(),
            "pressed {pressed:#x}"
        );
        assert!(state.is_held(GameAction::Attack));
        assert!(state.move_vector(&config)[0] > 0.0);

        // Holding stays held with no new edge; release reports the falling edge.
        let pressed = state.update(
            &config,
            VrInputFrame {
                right_trigger: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(pressed, 0);
        assert!(state.is_held(GameAction::Attack));
        state.update(&config, VrInputFrame::default());
        assert!(state.just_released(GameAction::Attack));
        assert!(!state.is_held(GameAction::Attack));

        state.update(
            &config,
            VrInputFrame::default().with_pressed(VrHand::Right, horizon_xr::VrButton::A),
        );
        assert!(state.just_pressed(GameAction::Radial));
        state.reset();
        assert!(!state.is_held(GameAction::Radial));
        assert_eq!(state.held(), 0);
    }

    #[test]
    fn control_state_maps_the_vr_defaults() {
        let config = VrConfig::default();
        let mut state = VrControlState::new();
        let mut input = VrInputState::new();
        // Left stick forward, right trigger break, left trigger use, B jump, left stick
        // click sprint, grips hotbar prev/next, X inventory.
        let mut frame = VrInputFrame {
            left_stick: [0.0, 1.0],
            right_trigger: 1.0,
            left_trigger: 1.0,
            left_grip: 1.0,
            right_grip: 1.0,
            ..Default::default()
        };
        frame.set_pressed(VrHand::Right, VrButton::B, true);
        frame.set_pressed(VrHand::Left, VrButton::StickClick, true);
        frame.set_pressed(VrHand::Left, VrButton::X, true);
        input.update(&config.input, frame);
        let out = state.next(&input, &config, false, true);
        assert!(out.keys & KEY_FORWARD != 0, "forward {:#x}", out.keys);
        assert!(out.keys & KEY_BACK == 0);
        assert!(out.keys & KEY_JUMP != 0, "B jumps");
        assert!(out.keys & KEY_SPRINT != 0, "stick click/auto sprint");
        assert_eq!(out.mouse, MOUSE_ATTACK | MOUSE_USE);
        assert_eq!(out.taps, TAP_INVENTORY | TAP_HOTBAR_NEXT | TAP_HOTBAR_PREV);
        // Held controls stay held with no taps next frame.
        input.update(
            &config.input,
            VrInputFrame {
                left_stick: [0.0, 1.0],
                right_trigger: 1.0,
                left_grip: 1.0,
                right_grip: 1.0,
                ..Default::default()
            },
        );
        let out = state.next(&input, &config, false, true);
        assert_eq!(out.taps, 0);
        assert_eq!(out.mouse, MOUSE_ATTACK);
        assert!(out.keys & KEY_JUMP == 0);
        assert!(out.keys & KEY_SPRINT != 0);

        // Y (Teleport) is a one-shot handled by the adapter, never a walk key.
        let mut input = VrInputState::new();
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Left, VrButton::Y),
        );
        let out = state.next(&input, &config, false, true);
        assert_eq!(out.keys & KEY_FORWARD, 0);
        assert_eq!(out.mouse, 0);
        assert_eq!(out.taps, 0);
    }

    #[test]
    fn sneak_has_one_owner_and_resets_consistently() {
        let config = VrConfig::default();
        let mut input = VrInputState::new();
        let b_down = VrInputFrame::default().with_pressed(VrHand::Right, VrButton::StickClick);
        // InputConfig::sneak_toggle is on by default; with the game's toggle_crouch off our
        // latch owns it as a coherent held state (release doesn't cancel it, second press does).
        let mut state = VrControlState::new();
        input.update(&config.input, b_down.clone());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK != 0);
        input.update(&config.input, VrInputFrame::default());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK != 0);
        input.update(&config.input, b_down.clone());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK == 0);
        input.update(&config.input, VrInputFrame::default());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK == 0);
        // Reset clears the latch and shall not keep sneak held (the caller also resets
        // the input state's edges on focus loss/skipped frames).
        input.update(&config.input, b_down.clone());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK != 0);
        state.reset();
        input.update(&config.input, VrInputFrame::default());
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK == 0);

        // With the game's own toggle_crouch enabled the game owns toggling: we send the raw
        // hold and never latch a second toggle.
        let mut state = VrControlState::new();
        input.update(&config.input, b_down.clone());
        assert!(state.next(&input, &config, true, true).keys & KEY_SNEAK != 0);
        assert!(!state.sneak_latched());
        input.update(&config.input, VrInputFrame::default());
        assert!(state.next(&input, &config, true, true).keys & KEY_SNEAK == 0);

        // Leaving gameplay releases held controls and clears the latch.
        let mut state = VrControlState::new();
        input.update(&config.input, b_down);
        assert!(state.next(&input, &config, false, true).keys & KEY_SNEAK != 0);
        input.update(&config.input, VrInputFrame::default());
        let out = state.next(&input, &config, false, false);
        assert_eq!((out.keys, out.mouse), (0, 0));
        assert!(!state.sneak_latched());
    }

    #[test]
    fn sprint_toggle_latches_and_resets_coherently() {
        let mut config = VrConfig::default();
        config.input.bindings.left_grip = Some(GameAction::Sprint);
        let mut input = VrInputState::new();
        let mut state = VrControlState::new();
        let hold = VrInputFrame {
            left_grip: 1.0,
            ..Default::default()
        };
        // With the game's toggle_sprint on, a press flips the VR latch on; releasing the
        // grip keeps it coherently held, and the second press turns it off.
        input.update(&config.input, hold.clone());
        let out = state.next_with_toggles(&input, &config, false, true, true);
        assert!(out.keys & KEY_SPRINT != 0);
        assert!(state.sprint_latched());
        input.update(&config.input, VrInputFrame::default());
        let out = state.next_with_toggles(&input, &config, false, true, true);
        assert!(out.keys & KEY_SPRINT != 0, "toggle stays on after release");
        assert!(state.sprint_latched());
        input.update(&config.input, hold.clone());
        let out = state.next_with_toggles(&input, &config, false, true, true);
        assert!(out.keys & KEY_SPRINT == 0);
        assert!(!state.sprint_latched());
        input.update(&config.input, VrInputFrame::default());
        let _ = state.next_with_toggles(&input, &config, false, true, true);

        // Toggle on, then leaving gameplay clears the latch rather than stranding it.
        input.update(&config.input, hold.clone());
        assert!(
            state
                .next_with_toggles(&input, &config, false, true, true)
                .keys
                & KEY_SPRINT
                != 0
        );
        input.update(&config.input, VrInputFrame::default());
        let out = state.next_with_toggles(&input, &config, false, true, false);
        assert_eq!((out.keys, out.mouse), (0, 0));
        assert!(!state.sneak_latched() && !state.sprint_latched());

        // Without the game toggle, sprint is a plain hold.
        let mut state = VrControlState::new();
        input.update(&config.input, hold.clone());
        assert!(
            state
                .next_with_toggles(&input, &config, false, false, true)
                .keys
                & KEY_SPRINT
                != 0
        );
        input.update(&config.input, VrInputFrame::default());
        assert!(
            state
                .next_with_toggles(&input, &config, false, false, true)
                .keys
                & KEY_SPRINT
                == 0
        );
        assert!(!state.sprint_latched());
    }

    #[test]
    fn pause_and_back_tap_even_outside_gameplay() {
        let config = VrConfig::default();
        for hand in [VrHand::Left, VrHand::Right] {
            let mut input = VrInputState::new();
            input.update(
                &config.input,
                VrInputFrame::default().with_pressed(hand, VrButton::Menu),
            );
            let mut state = VrControlState::new();
            let out = state.next(&input, &config, false, false);
            assert_eq!(out.taps, TAP_PAUSE, "{hand:?}");
            assert_eq!(out.keys, 0);
            assert_eq!(out.mouse, 0);
        }
    }

    #[test]
    fn oculus_system_button_is_reserved_and_unbound() {
        let config = VrConfig::default();
        for hand in [VrHand::Left, VrHand::Right] {
            let mut input = VrInputState::new();
            input.update(
                &config.input,
                VrInputFrame::default().with_pressed(hand, VrButton::Oculus),
            );
            let mut state = VrControlState::new();
            let out = state.next(&input, &config, false, true);
            assert_eq!((out.taps, out.keys, out.mouse), (0, 0, 0), "{hand:?}");
        }
    }

    #[test]
    fn menu_screens_navigate_confirm_and_go_back() {
        let config = VrConfig::default();
        let mut input = VrInputState::new();
        let mut state = VrControlState::new();

        // Left stick up emits one ArrowUp tap, then repeats are suppressed until neutral.
        let up = VrInputFrame {
            left_stick: [0.0, 1.0],
            ..Default::default()
        };
        input.update(&config.input, up.clone());
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_NAV_UP);
        input.update(&config.input, up);
        assert_eq!(state.next(&input, &config, false, false).taps, 0);
        input.update(&config.input, VrInputFrame::default());
        assert_eq!(state.next(&input, &config, false, false).taps, 0);
        // Down, right, left map to the matching arrow taps via either stick.
        for (stick, expected) in [
            ([0.0, -1.0], TAP_NAV_DOWN),
            ([1.0, 0.0], TAP_NAV_RIGHT),
            ([-1.0, 0.0], TAP_NAV_LEFT),
        ] {
            input.update(
                &config.input,
                VrInputFrame {
                    left_stick: stick,
                    ..Default::default()
                },
            );
            assert_eq!(
                state.next(&input, &config, false, false).taps,
                expected,
                "{stick:?}"
            );
            input.update(&config.input, VrInputFrame::default());
            let _ = state.next(&input, &config, false, false);
        }
        input.update(
            &config.input,
            VrInputFrame {
                right_stick: [0.0, 1.0],
                ..Default::default()
            },
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_NAV_UP);
        input.update(&config.input, VrInputFrame::default());
        let _ = state.next(&input, &config, false, false);

        // A (Use) and right trigger (Attack) confirm; B (Radial) goes back; X toggles the
        // inventory.
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A),
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_CONFIRM);
        input.update(&config.input, VrInputFrame::default());
        let _ = state.next(&input, &config, false, false);
        input.update(
            &config.input,
            VrInputFrame {
                right_trigger: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_CONFIRM);
        input.update(&config.input, VrInputFrame::default());
        let _ = state.next(&input, &config, false, false);
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::B),
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_BACK);
        input.update(&config.input, VrInputFrame::default());
        let _ = state.next(&input, &config, false, false);
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Left, VrButton::X),
        );
        assert_eq!(
            state.next(&input, &config, false, false).taps,
            TAP_INVENTORY
        );
        // In gameplay A opens the radial menu (handled by the adapter), not use/click.
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A),
        );
        let out = state.next(&input, &config, false, true);
        assert_eq!(out.taps, 0);
        assert_eq!(out.mouse & MOUSE_USE, 0);
    }

    #[test]
    fn reset_suppression_waits_for_neutral_and_zeroes_the_first_frame() {
        let mut suppress = true;
        assert!(
            suppressed_frame(&mut suppress, true),
            "held stays suppressed"
        );
        assert!(suppress);
        assert!(
            suppressed_frame(&mut suppress, false),
            "neutral frame still outputs zero"
        );
        assert!(!suppress);
        assert!(!suppressed_frame(&mut suppress, false));
        // A new press after neutral is not suppressed.
        assert!(!suppressed_frame(&mut suppress, true));
        // Suppression is not triggered while inactive.
        let mut off = false;
        assert!(!suppressed_frame(&mut off, true));
    }

    #[test]
    fn retained_input_keeps_last_valid_but_reset_clears_it() {
        let mut retained = RetainedInput::new();
        let held = VrInputFrame {
            right_trigger: 1.0,
            left_stick: [0.0, 0.75],
            ..Default::default()
        };
        retained.begin_sample();
        retained.sample_ok(held.clone());
        assert_eq!(retained.take(), held);

        // A failed sample (no sample_ok) reuses the last valid frame.
        retained.begin_sample();
        assert_eq!(retained.take(), held);

        // Reset clears the fallback: a failed first sample after resume/pause/focus loss
        // must not replay stale held inputs into the reset input edges.
        retained.reset();
        retained.begin_sample();
        assert_eq!(retained.take(), VrInputFrame::default());

        // The next valid sample becomes the new last frame.
        let fresh = VrInputFrame {
            pressed: [1, 0],
            ..Default::default()
        };
        retained.begin_sample();
        retained.sample_ok(fresh.clone());
        assert_eq!(retained.take(), fresh);
        retained.begin_sample();
        assert_eq!(retained.take(), fresh);
    }

    #[test]
    fn ui_laser_input_uses_vivecraft_gui_controls() {
        let left_aim = HandPose::new(Vec3::new(-0.2, 1.0, -0.5), Quat::IDENTITY);
        let right_aim = HandPose::new(Vec3::new(0.2, 1.0, -0.5), Quat::IDENTITY);
        let poses = HandPoses {
            aim: [left_aim, right_aim],
            grip: [HandPose::INVALID, HandPose::INVALID],
        };
        let mut frame = VrInputFrame {
            right_trigger: 0.75,
            right_grip: 0.5,
            left_grip: 0.8,
            right_stick: [0.0, 1.0],
            ..Default::default()
        }
        .with_pressed(VrHand::Right, VrButton::A);
        let input = ui_laser_input(&frame, &poses, PointerModifiers::CTRL);
        assert_eq!(input.aim.position, right_aim.position);
        assert!((input.trigger - 0.75).abs() < 1e-6);
        assert_eq!(input.secondary, 1.0, "A = right click");
        assert!(
            (input.middle - 0.5).abs() < 1e-6,
            "right grip = middle click"
        );
        assert!(input.scroll > 0.0 && input.scroll <= 0.1);
        assert_eq!(
            input.modifiers,
            PointerModifiers::new(true, true, false),
            "left grip = Shift"
        );

        // A digital trigger press counts as full analog even with zero analog value.
        frame.right_trigger = 0.0;
        frame.set_pressed(VrHand::Right, VrButton::Trigger, true);
        let input = ui_laser_input(&frame, &poses, PointerModifiers::NONE);
        assert_eq!(input.trigger, 1.0);

        // Right aim lost falls back to left; both lost give an invalid (non-finite) ray.
        let left_only = HandPoses {
            aim: [left_aim, HandPose::INVALID],
            grip: [HandPose::INVALID, HandPose::INVALID],
        };
        let input = ui_laser_input(&frame, &left_only, PointerModifiers::NONE);
        assert_eq!(input.aim.position, left_aim.position);
        let none = HandPoses::EMPTY;
        let input = ui_laser_input(&VrInputFrame::default(), &none, PointerModifiers::NONE);
        assert!(!input.aim.position.is_finite());
        assert!(active_aim_pose(&none).is_none());
    }

    #[test]
    fn pointer_events_convert_to_window_events_with_screen_mapping() {
        let screen = StarlingScreen::from_gui_size([400.0, 300.0], 2.0, [10.0, 5.0]);
        let move_event =
            pointer_event_to_window_event(PointerEvent::Move { x: 50.0, y: 40.0 }, &screen)
                .expect("move event");
        match move_event {
            WindowEvent::CursorMoved { position, .. } => {
                assert!((position.x - 120.0).abs() < 1e-6);
                assert!((position.y - 90.0).abs() < 1e-6);
                assert!(
                    (screen.window_to_gui(Vec2::new(position.x as f32, position.y as f32))
                        - Vec2::new(50.0, 40.0))
                    .length()
                        < 1e-4
                );
            }
            other => panic!("expected CursorMoved, got {other:?}"),
        }
        assert!(matches!(
            pointer_event_to_window_event(
                PointerEvent::Down {
                    button: PointerButton::Primary
                },
                &screen
            ),
            Some(WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            })
        ));
        assert!(matches!(
            pointer_event_to_window_event(
                PointerEvent::Up {
                    button: PointerButton::Secondary
                },
                &screen
            ),
            Some(WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            })
        ));
        assert!(matches!(
            pointer_event_to_window_event(
                PointerEvent::Down {
                    button: PointerButton::Middle
                },
                &screen
            ),
            Some(WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Middle,
                ..
            })
        ));
        match pointer_event_to_window_event(PointerEvent::Scroll { delta: 2.5 }, &screen) {
            Some(WindowEvent::MouseWheel {
                delta: MouseScrollDelta::LineDelta(x, y),
                phase: TouchPhase::Moved,
                ..
            }) => {
                assert_eq!(x, 0.0);
                assert_eq!(y, 2.5);
            }
            other => panic!("expected MouseWheel, got {other:?}"),
        }
        match pointer_event_to_window_event(
            PointerEvent::ModifiersChanged(PointerModifiers::new(true, false, true)),
            &screen,
        ) {
            Some(WindowEvent::ModifiersChanged(modifiers)) => {
                let state = modifiers.state();
                assert!(state.shift_key());
                assert!(!state.control_key());
                assert!(state.alt_key());
            }
            other => panic!("expected ModifiersChanged, got {other:?}"),
        }
        assert!(
            pointer_event_to_window_event(
                PointerEvent::Move {
                    x: f32::NAN,
                    y: 0.0
                },
                &screen
            )
            .is_none()
        );
        assert!(
            pointer_event_to_window_event(PointerEvent::Scroll { delta: 0.0 }, &screen).is_none()
        );
        let events = pointer_events_to_window_events(
            [
                PointerEvent::Move { x: 50.0, y: 40.0 },
                PointerEvent::Down {
                    button: PointerButton::Primary,
                },
                PointerEvent::Move {
                    x: f32::INFINITY,
                    y: 0.0,
                },
            ],
            &screen,
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn laser_pointer_hits_the_ui_layer_panel_and_cancel_releases_captured_buttons() {
        use crate::vr::frame::VrUiLayout;
        use horizon_vr_ui::{LaserConfig, LaserPointer, Pose as UiPanelPose};

        let layout = VrUiLayout::new([400.0, 300.0], 2.0);
        let head = UiPanelPose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let mut panel = layout.panel_for_head(head).unwrap();
        let screen = layout.starling_screen([10.0, 5.0]);
        let mut laser = LaserPointer::new(LaserConfig {
            cursor_smoothing: 1.0,
            ..LaserConfig::default()
        })
        .unwrap();
        // Aim from the head origin at the lowered head-locked panel's centre (1.5 m ahead,
        // 0.12 m below eye level).
        let panels = crate::vr::frame::VR_UI_QUAD_OFFSET;
        let aim_orientation = Quat::from_rotation_x((panels[1] / -panels[2]).atan());
        let poses = HandPoses {
            aim: [
                HandPose::INVALID,
                HandPose::new(Vec3::new(0.0, 1.6, 0.0), aim_orientation),
            ],
            grip: [HandPose::INVALID; 2],
        };
        let frame = VrInputFrame::default();
        let input = ui_laser_input(&frame, &poses, PointerModifiers::NONE);
        let events = laser.update(&mut panel, head, &screen, &input);
        assert_eq!(
            events,
            vec![PointerEvent::Move { x: 190.0, y: 145.0 }],
            "centre of the source GUI with origin (10,5)"
        );
        // The converted cursor reaches the game's local GUI cursor coordinates.
        let cursor = match pointer_event_to_window_event(events[0], &screen).unwrap() {
            WindowEvent::CursorMoved { position, .. } => {
                screen.window_to_gui(Vec2::new(position.x as f32, position.y as f32))
            }
            other => panic!("expected CursorMoved, got {other:?}"),
        };
        assert!((cursor - Vec2::new(190.0, 145.0)).length() < 1e-4);

        // Trigger down presses the captured primary button; cancel releases it; a still-held
        // trigger cannot press again until it drops.
        let pressed = VrInputFrame {
            right_trigger: 1.0,
            ..Default::default()
        };
        let input = ui_laser_input(&pressed, &poses, PointerModifiers::NONE);
        let events = laser.update(&mut panel, head, &screen, &input);
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        assert!(laser.is_dragging());
        let cancelled = laser.cancel();
        assert_eq!(
            cancelled,
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(!laser.is_dragging());
        let input = ui_laser_input(&pressed, &poses, PointerModifiers::NONE);
        assert_eq!(
            laser.update(&mut panel, head, &screen, &input),
            vec![PointerEvent::Move { x: 190.0, y: 145.0 }],
            "cancel snaps the cursor back and waits for release before pressing again"
        );

        // Losing the tracked aim releases a drag through the invalid pose path.
        let released = VrInputFrame::default();
        let input = ui_laser_input(&released, &poses, PointerModifiers::NONE);
        assert!(laser.update(&mut panel, head, &screen, &input).is_empty());
        let input = ui_laser_input(&pressed, &poses, PointerModifiers::NONE);
        let events = laser.update(&mut panel, head, &screen, &input);
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        let lost = HandPoses::EMPTY;
        let input = ui_laser_input(&pressed, &lost, PointerModifiers::NONE);
        assert_eq!(
            laser.update(&mut panel, head, &screen, &input),
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
    }
}
