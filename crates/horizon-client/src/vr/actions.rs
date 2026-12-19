//! OpenXR Touch Plus action set -> [`horizon_xr::input::VrInputFrame`] adapter.
//!
//! The action set binds the Oculus Touch interaction profile (Quest's Touch Plus controllers
//! expose it as their compatible profile) and optionally the Touch Plus profile when the
//! runtime advertises its extension. Bindings follow the default layout of
//! `horizon_xr::input`; `InputConfig` in `vr.json` maps them to `GameAction`s.

use std::cell::RefCell;

use horizon_xr::{VrButton, VrHand, VrInputFrame};
use openxr as xr;

const TOUCH_PROFILE: &str = "/interaction_profiles/oculus/touch_controller";
const TOUCH_PLUS_PROFILE: &str = "/interaction_profiles/meta/touch_controller_plus";

/// The OpenXR action set and every action the T1 input adapter reads.
pub struct VrActions {
    action_set: xr::ActionSet,
    left_stick: xr::Action<xr::Vector2f>,
    right_stick: xr::Action<xr::Vector2f>,
    left_trigger: xr::Action<f32>,
    right_trigger: xr::Action<f32>,
    left_grip: xr::Action<f32>,
    right_grip: xr::Action<f32>,
    a: xr::Action<bool>,
    b: xr::Action<bool>,
    x: xr::Action<bool>,
    y: xr::Action<bool>,
    menu: xr::Action<bool>,
    oculus: xr::Action<bool>,
    left_stick_click: xr::Action<bool>,
    right_stick_click: xr::Action<bool>,
    /// Last successfully read frame: a per-action `state()` failure keeps the previous value
    /// of that control (never a false release), and a whole-set sync failure reuses it.
    last: RefCell<VrInputFrame>,
}

impl VrActions {
    fn action<T: xr::ActionTy>(
        set: &xr::ActionSet,
        name: &str,
        localized: &str,
    ) -> Result<xr::Action<T>, String> {
        set.create_action::<T>(name, localized, &[])
            .map_err(|error| format!("xrCreateAction({name}): {error}"))
    }

    /// Create the action set and attach it to `session`.
    pub fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
        touch_plus: bool,
    ) -> Result<Self, String> {
        let action_set = instance
            .create_action_set("starling_vr", "Starling VR gameplay", 0)
            .map_err(|error| format!("xrCreateActionSet: {error}"))?;
        let left_stick = Self::action::<xr::Vector2f>(&action_set, "left_stick", "Left stick")?;
        let right_stick = Self::action::<xr::Vector2f>(&action_set, "right_stick", "Right stick")?;
        let left_trigger = Self::action::<f32>(&action_set, "left_trigger", "Left trigger")?;
        let right_trigger = Self::action::<f32>(&action_set, "right_trigger", "Right trigger")?;
        let left_grip = Self::action::<f32>(&action_set, "left_grip", "Left grip")?;
        let right_grip = Self::action::<f32>(&action_set, "right_grip", "Right grip")?;
        let a = Self::action::<bool>(&action_set, "a", "A button")?;
        let b = Self::action::<bool>(&action_set, "b", "B button")?;
        let x = Self::action::<bool>(&action_set, "x", "X button")?;
        let y = Self::action::<bool>(&action_set, "y", "Y button")?;
        let menu = Self::action::<bool>(&action_set, "menu", "Menu button")?;
        let oculus = Self::action::<bool>(&action_set, "oculus", "Oculus button")?;
        let left_stick_click =
            Self::action::<bool>(&action_set, "left_stick_click", "Left stick click")?;
        let right_stick_click =
            Self::action::<bool>(&action_set, "right_stick_click", "Right stick click")?;

        let path = |path: &str| {
            instance
                .string_to_path(path)
                .map_err(|error| format!("xrStringToPath({path}): {error}"))
        };
        let bindings = [
            xr::Binding::new(&left_stick, path("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&right_stick, path("/user/hand/right/input/thumbstick")?),
            xr::Binding::new(&left_trigger, path("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(
                &right_trigger,
                path("/user/hand/right/input/trigger/value")?,
            ),
            xr::Binding::new(&left_grip, path("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&right_grip, path("/user/hand/right/input/squeeze/value")?),
            xr::Binding::new(&a, path("/user/hand/right/input/a/click")?),
            xr::Binding::new(&b, path("/user/hand/right/input/b/click")?),
            xr::Binding::new(&x, path("/user/hand/left/input/x/click")?),
            xr::Binding::new(&y, path("/user/hand/left/input/y/click")?),
            xr::Binding::new(&menu, path("/user/hand/left/input/menu/click")?),
            xr::Binding::new(&oculus, path("/user/hand/right/input/system/click")?),
            xr::Binding::new(
                &left_stick_click,
                path("/user/hand/left/input/thumbstick/click")?,
            ),
            xr::Binding::new(
                &right_stick_click,
                path("/user/hand/right/input/thumbstick/click")?,
            ),
        ];
        instance
            .suggest_interaction_profile_bindings(path(TOUCH_PROFILE)?, &bindings)
            .map_err(|error| format!("xrSuggestInteractionProfileBindings(touch): {error}"))?;
        if touch_plus
            && let Err(error) =
                instance.suggest_interaction_profile_bindings(path(TOUCH_PLUS_PROFILE)?, &bindings)
        {
            log::warn!(
                "xrSuggestInteractionProfileBindings(touch_plus): {error}; using the Oculus Touch profile"
            );
        }
        session
            .attach_action_sets(&[&action_set])
            .map_err(|error| format!("xrAttachSessionActionSets: {error}"))?;
        log::info!(
            "VR actions attached (left/right stick, triggers, grips, A/B/X/Y, menu, system/back, stick clicks; touch_plus={touch_plus})"
        );
        Ok(Self {
            action_set,
            left_stick,
            right_stick,
            left_trigger,
            right_trigger,
            left_grip,
            right_grip,
            a,
            b,
            x,
            y,
            menu,
            oculus,
            left_stick_click,
            right_stick_click,
            last: RefCell::new(VrInputFrame::default()),
        })
    }

    /// Synchronise the action set and read one frame of controller state.
    ///
    /// Every action is read independently: a failed `xrGetActionState*` keeps the last
    /// successfully read value for that control (and logs once), so one bad read never
    /// discards the whole frame nor turns a held trigger/button into a false release.
    /// If `xrSyncActions` itself fails the previous frame is returned with the error; the
    /// caller keeps its latches until input is read again.
    pub fn sync_and_read(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
    ) -> Result<VrInputFrame, String> {
        match session.sync_actions(&[xr::ActiveActionSet::new(&self.action_set)]) {
            Ok(()) => {}
            Err(error) => {
                return Err(format!("xrSyncActions: {error}"));
            }
        }
        let mut frame = self.last.borrow().clone();
        let warned = std::cell::Cell::new(false);
        let warn_once = |error: String| {
            if !warned.replace(true) {
                log::warn!("VR input: {error}; keeping the previous reading for that control");
            }
        };
        let stick = |action: &xr::Action<xr::Vector2f>, name: &str| -> Option<[f32; 2]> {
            match action.state(session, xr::Path::NULL) {
                Ok(state) => {
                    if !state.is_active {
                        Some([0.0, 0.0])
                    } else {
                        let clamp = |value: f32| {
                            if value.is_finite() {
                                value.clamp(-1.0, 1.0)
                            } else {
                                0.0
                            }
                        };
                        Some([clamp(state.current_state.x), clamp(state.current_state.y)])
                    }
                }
                Err(error) => {
                    warn_once(format!("xrGetActionStateVector2f({name}): {error}"));
                    None
                }
            }
        };
        let analog = |action: &xr::Action<f32>, name: &str| -> Option<f32> {
            match action.state(session, xr::Path::NULL) {
                Ok(state) => {
                    if !state.is_active {
                        Some(0.0)
                    } else {
                        Some(if state.current_state.is_finite() {
                            state.current_state.clamp(0.0, 1.0)
                        } else {
                            0.0
                        })
                    }
                }
                Err(error) => {
                    warn_once(format!("xrGetActionStateFloat({name}): {error}"));
                    None
                }
            }
        };
        let button = |action: &xr::Action<bool>, name: &str| -> Option<bool> {
            match action.state(session, xr::Path::NULL) {
                Ok(state) => Some(state.is_active && state.current_state),
                Err(error) => {
                    warn_once(format!("xrGetActionStateBoolean({name}): {error}"));
                    None
                }
            }
        };
        if let Some(value) = stick(&self.left_stick, "left_stick") {
            frame.left_stick = value;
        }
        if let Some(value) = stick(&self.right_stick, "right_stick") {
            frame.right_stick = value;
        }
        if let Some(value) = analog(&self.left_trigger, "left_trigger") {
            frame.left_trigger = value;
        }
        if let Some(value) = analog(&self.right_trigger, "right_trigger") {
            frame.right_trigger = value;
        }
        if let Some(value) = analog(&self.left_grip, "left_grip") {
            frame.left_grip = value;
        }
        if let Some(value) = analog(&self.right_grip, "right_grip") {
            frame.right_grip = value;
        }
        let mut set_button = |hand: VrHand, button: VrButton, value: Option<bool>| {
            if let Some(down) = value {
                frame.set_pressed(hand, button, down);
            }
        };
        set_button(VrHand::Right, VrButton::A, button(&self.a, "a"));
        set_button(VrHand::Right, VrButton::B, button(&self.b, "b"));
        set_button(VrHand::Left, VrButton::X, button(&self.x, "x"));
        set_button(VrHand::Left, VrButton::Y, button(&self.y, "y"));
        set_button(VrHand::Left, VrButton::Menu, button(&self.menu, "menu"));
        set_button(
            VrHand::Right,
            VrButton::Oculus,
            button(&self.oculus, "oculus"),
        );
        set_button(
            VrHand::Left,
            VrButton::StickClick,
            button(&self.left_stick_click, "left_stick_click"),
        );
        set_button(
            VrHand::Right,
            VrButton::StickClick,
            button(&self.right_stick_click, "right_stick_click"),
        );
        *self.last.borrow_mut() = frame.clone();
        Ok(frame)
    }
}
