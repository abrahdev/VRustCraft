//! Pure frame state over [`horizon_xr::input`]: held actions, edges, movement vector and the
//! Game actions the game layer will consume (T2/T4).
//!
//! The OpenXR action adapter (`vr/actions.rs`, Android) produces a [`VrInputFrame`]; this
//! type applies the `InputConfig` mapping and analog hysteresis once per frame.

use horizon_xr::input::{Edges, InputConfig, VrInputFrame, apply_radial_deadzone};
use horizon_xr::{GameAction, VrConfig};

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
    /// Last menu navigation direction `(x, y)` (y positive is forward/up), so one stick push
    /// produces one arrow tap instead of repeating every frame.
    menu_nav: (i8, i8),
}

impl VrControlState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget latches (focus loss, skipped frames, leaving the game loop).
    pub fn reset(&mut self) {
        self.sneak_latched = false;
        self.menu_nav = (0, 0);
    }

    pub fn sneak_latched(&self) -> bool {
        self.sneak_latched
    }

    /// Map one sampled VR frame to the desired controls.
    ///
    /// Pause/Back is a tap on every screen. Outside gameplay the sticks navigate menus
    /// (arrows), A/right trigger confirm (Enter) and B goes back (Escape), while all held
    /// gameplay controls are released (and the sneak latch cleared).
    pub fn next(
        &mut self,
        input: &VrInputState,
        config: &VrConfig,
        game_toggle_crouch: bool,
        playing: bool,
    ) -> VrControlOutput {
        let mut out = VrControlOutput::default();
        if input.just_pressed(GameAction::Pause) || input.just_pressed(GameAction::Back) {
            out.taps |= TAP_PAUSE;
        }
        if !playing {
            self.sneak_latched = false;
            if input.just_pressed(GameAction::Jump) || input.just_pressed(GameAction::Attack) {
                out.taps |= TAP_CONFIRM;
            }
            if input.just_pressed(GameAction::Sneak) {
                out.taps |= TAP_BACK;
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
        if input.is_held(GameAction::Sprint) {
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
        assert!(state.just_pressed(GameAction::Jump));
        state.reset();
        assert!(!state.is_held(GameAction::Jump));
        assert_eq!(state.held(), 0);
    }

    #[test]
    fn control_state_maps_move_buttons_and_taps() {
        let config = VrConfig::default();
        let mut state = VrControlState::new();
        let mut input = VrInputState::new();
        // Left stick full forward, right trigger attack, left trigger use, left grip sprint,
        // A jump, Y inventory, X drop, Menu pause.
        let mut frame = VrInputFrame {
            left_stick: [0.0, 1.0],
            right_trigger: 1.0,
            left_trigger: 1.0,
            left_grip: 1.0,
            ..Default::default()
        };
        frame.set_pressed(VrHand::Right, VrButton::A, true);
        frame.set_pressed(VrHand::Left, VrButton::Y, true);
        frame.set_pressed(VrHand::Left, VrButton::X, true);
        frame.set_pressed(VrHand::Left, VrButton::Menu, true);
        input.update(&config.input, frame);
        let out = state.next(&input, &config, false, true);
        assert!(out.keys & KEY_FORWARD != 0, "forward {:#x}", out.keys);
        assert!(out.keys & KEY_BACK == 0);
        assert!(out.keys & KEY_JUMP != 0);
        assert!(out.keys & KEY_SPRINT != 0);
        assert_eq!(out.mouse, MOUSE_ATTACK | MOUSE_USE);
        assert_eq!(out.taps, TAP_INVENTORY | TAP_DROP | TAP_PAUSE);
        // Held controls stay held with no taps next frame.
        input.update(
            &config.input,
            VrInputFrame {
                left_stick: [0.0, 1.0],
                right_trigger: 1.0,
                left_trigger: 1.0,
                left_grip: 1.0,
                ..Default::default()
            },
        );
        let out = state.next(&input, &config, false, true);
        assert_eq!(out.taps, 0);
        assert!(out.mouse == MOUSE_ATTACK | MOUSE_USE);
        assert!(out.keys & KEY_JUMP == 0);
    }

    #[test]
    fn sneak_has_one_owner_and_resets_consistently() {
        let config = VrConfig::default();
        let mut input = VrInputState::new();
        let b_down = VrInputFrame::default().with_pressed(VrHand::Right, VrButton::B);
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
    fn oculus_system_button_maps_to_back_pause_tap() {
        let config = VrConfig::default();
        for hand in [VrHand::Left, VrHand::Right] {
            let mut input = VrInputState::new();
            input.update(
                &config.input,
                VrInputFrame::default().with_pressed(hand, VrButton::Oculus),
            );
            let mut state = VrControlState::new();
            let out = state.next(&input, &config, false, true);
            assert_eq!(out.taps, TAP_PAUSE, "{hand:?}");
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

        // A (Jump) and right trigger (Attack) confirm; B (Sneak) goes back.
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A),
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_CONFIRM);
        input.update(
            &config.input,
            VrInputFrame {
                right_trigger: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_CONFIRM);
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::B),
        );
        assert_eq!(state.next(&input, &config, false, false).taps, TAP_BACK);
        // In gameplay the same buttons keep their gameplay roles.
        input.update(
            &config.input,
            VrInputFrame::default().with_pressed(VrHand::Right, VrButton::A),
        );
        let out = state.next(&input, &config, false, true);
        assert_eq!(out.taps, 0);
        assert!(out.keys & KEY_JUMP != 0);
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
}
