//! OpenXR Touch Plus action set -> [`horizon_xr::input::VrInputFrame`] + controller poses.
//!
//! The action set binds the Oculus Touch interaction profile (Quest's Touch Plus controllers
//! expose it as their compatible profile) and optionally the Touch Plus profile when the
//! runtime advertises its extension. Bindings follow the default layout of
//! `horizon_xr::input`; `InputConfig` in `vr.json` maps them to `GameAction`s.
//!
//! Hand poses are four OpenXR pose actions (`left_aim`, `right_aim`, `left_grip_pose`,
//! `right_grip_pose`), each with its own action space located in the action set's reference
//! space: `STAGE` when the runtime offers it, or `LOCAL` fallback (the same space as the frame
//! driver's eye poses, so poses can be composed directly with the VR rig's stage transform).
//! Poses use OpenXR's right-handed convention: `+Y` up, `-Z` forward, one metre per unit.
//! Check [`HandPose::valid`] before using a pose; tracking loss or a missing controller marks
//! only that pose invalid, and position/orientation are always finite.
//!
//! Per-frame sampling: the runtime's frame-driver wrapper installs the frame's predicted
//! display time before the existing `VrActions::sync_and_read(session)` hook, so
//! [`VrActions::hand_poses`] and `VrPlatformState::hand_poses` return fresh poses each frame
//! without changing the T1b input signature. Callers that already have the predicted display
//! time can use [`VrActions::sync_and_read_ext`] (one `xrSyncActions` plus pose sampling) or
//! [`VrActions::read_hand_poses`] after syncing.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use horizon_xr::{VrButton, VrHand, VrInputFrame};
use openxr as xr;

use super::input::{HandPose, HandPoses};

const TOUCH_PROFILE: &str = "/interaction_profiles/oculus/touch_controller";
const TOUCH_PLUS_PROFILE: &str = "/interaction_profiles/meta/touch_controller_plus";

/// The OpenXR action set, controller-state cache and hand-pose spaces.
pub struct VrActions {
    // Spaces are declared first so they drop before the pose actions/action set they belong
    // to; `VrPlatformState` drops `VrActions` before the frame driver/session.
    reference_space: xr::Space,
    reference_is_local_fallback: bool,
    left_aim_space: xr::Space,
    right_aim_space: xr::Space,
    left_grip_space: xr::Space,
    right_grip_space: xr::Space,
    left_aim_pose: xr::Action<xr::Posef>,
    right_aim_pose: xr::Action<xr::Posef>,
    left_grip_pose: xr::Action<xr::Posef>,
    right_grip_pose: xr::Action<xr::Posef>,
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
    action_set: xr::ActionSet,
    /// Last successfully read frame: a per-action `state()` failure keeps the previous value
    /// of that control (never a false release), and a whole-set sync failure reuses it.
    last: RefCell<VrInputFrame>,
    /// Last synchronized aim/grip poses, read at the frame's predicted display time.
    latest_poses: Cell<HandPoses>,
    /// Predicted display time installed by `VrFrameDriver` for the hook's
    /// `sync_and_read(session)` call; taken once per hook invocation.
    frame_time: Rc<Cell<Option<xr::Time>>>,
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

    fn create_action_space(
        session: &xr::Session<xr::Vulkan>,
        action: &xr::Action<xr::Posef>,
        name: &str,
    ) -> Result<xr::Space, String> {
        action
            .create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)
            .map_err(|error| format!("xrCreateActionSpace({name}): {error}"))
    }

    fn create_reference_space(
        session: &xr::Session<xr::Vulkan>,
    ) -> Result<(xr::Space, bool), String> {
        match session.create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY) {
            Ok(space) => Ok((space, false)),
            Err(stage_error) => {
                let space = session
                    .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
                    .map_err(|local_error| {
                        format!(
                            "xrCreateReferenceSpace(LOCAL): {local_error} (STAGE failed: {stage_error})"
                        )
                    })?;
                Ok((space, true))
            }
        }
    }

    /// Create the action set, attach it to `session`, and create the reference/action spaces
    /// for the aim and grip pose actions.
    pub fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
        touch_plus: bool,
    ) -> Result<Self, String> {
        let action_set = instance
            .create_action_set("vrustcraft_vr", "VRustCraft VR gameplay", 0)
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
        let left_aim_pose = Self::action::<xr::Posef>(&action_set, "left_aim", "Left aim pose")?;
        let right_aim_pose = Self::action::<xr::Posef>(&action_set, "right_aim", "Right aim pose")?;
        let left_grip_pose =
            Self::action::<xr::Posef>(&action_set, "left_grip_pose", "Left grip pose")?;
        let right_grip_pose =
            Self::action::<xr::Posef>(&action_set, "right_grip_pose", "Right grip pose")?;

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
            xr::Binding::new(&left_aim_pose, path("/user/hand/left/input/aim/pose")?),
            xr::Binding::new(&right_aim_pose, path("/user/hand/right/input/aim/pose")?),
            xr::Binding::new(&left_grip_pose, path("/user/hand/left/input/grip/pose")?),
            xr::Binding::new(&right_grip_pose, path("/user/hand/right/input/grip/pose")?),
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

        let (reference_space, reference_is_local_fallback) = Self::create_reference_space(session)?;
        let left_aim_space = Self::create_action_space(session, &left_aim_pose, "left_aim")?;
        let right_aim_space = Self::create_action_space(session, &right_aim_pose, "right_aim")?;
        let left_grip_space =
            Self::create_action_space(session, &left_grip_pose, "left_grip_pose")?;
        let right_grip_space =
            Self::create_action_space(session, &right_grip_pose, "right_grip_pose")?;

        log::info!(
            "VR actions attached (left/right stick, triggers, grips, A/B/X/Y, menu, system/back, stick clicks, aim/grip poses; touch_plus={touch_plus})"
        );
        Ok(Self {
            reference_space,
            reference_is_local_fallback,
            left_aim_space,
            right_aim_space,
            left_grip_space,
            right_grip_space,
            left_aim_pose,
            right_aim_pose,
            left_grip_pose,
            right_grip_pose,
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
            action_set,
            last: RefCell::new(VrInputFrame::default()),
            latest_poses: Cell::new(HandPoses::EMPTY),
            frame_time: Rc::new(Cell::new(None)),
        })
    }

    /// Whether the action spaces are located in `LOCAL` because `STAGE` was unavailable.
    pub fn reference_space_is_local_fallback(&self) -> bool {
        self.reference_is_local_fallback
    }

    /// Shared predicted-display-time slot filled by `VrFrameDriver` around the frame hook.
    pub(crate) fn frame_time_slot(&self) -> Rc<Cell<Option<xr::Time>>> {
        self.frame_time.clone()
    }

    /// The most recent synchronized aim/grip poses (left/right, OpenXR stage/local space).
    ///
    /// Updated by [`Self::sync_and_read`] when the runtime wrapper supplied a predicted display
    /// time for this frame, and always by [`Self::sync_and_read_ext`].
    pub fn hand_poses(&self) -> HandPoses {
        self.latest_poses.get()
    }

    /// Read the four controller poses after actions were synchronized for `time`.
    ///
    /// A pose is valid only when its action is active and `xrLocateSpace` reports both
    /// `POSITION_VALID` and `ORIENTATION_VALID`; otherwise that pose is [`HandPose::INVALID`].
    /// Positions/orientations are sanitized so invalid or glitched runtime data never yields
    /// NaNs. `time` should be the frame's `predicted_display_time`.
    pub fn read_hand_poses(&self, session: &xr::Session<xr::Vulkan>, time: xr::Time) -> HandPoses {
        let warned = Cell::new(false);
        let warn_once = |error: String| {
            if !warned.replace(true) {
                log::warn!("VR hand pose: {error}; reporting invalid poses for this frame");
            }
        };
        let read = |action: &xr::Action<xr::Posef>, space: &xr::Space, name: &str| -> HandPose {
            match action.is_active(session, xr::Path::NULL) {
                Ok(true) => {}
                Ok(false) => return HandPose::INVALID,
                Err(error) => {
                    warn_once(format!("xrGetActionStatePose({name}): {error}"));
                    return HandPose::INVALID;
                }
            }
            match space.locate(&self.reference_space, time) {
                Ok(location) => {
                    let valid = location.location_flags.contains(
                        xr::SpaceLocationFlags::POSITION_VALID
                            | xr::SpaceLocationFlags::ORIENTATION_VALID,
                    );
                    let p = location.pose.position;
                    let q = location.pose.orientation;
                    HandPose::from_xr_quat_pos([q.x, q.y, q.z, q.w], [p.x, p.y, p.z], valid)
                }
                Err(error) => {
                    warn_once(format!("xrLocateSpace({name}): {error}"));
                    HandPose::INVALID
                }
            }
        };
        HandPoses {
            aim: [
                read(&self.left_aim_pose, &self.left_aim_space, "left_aim"),
                read(&self.right_aim_pose, &self.right_aim_space, "right_aim"),
            ],
            grip: [
                read(
                    &self.left_grip_pose,
                    &self.left_grip_space,
                    "left_grip_pose",
                ),
                read(
                    &self.right_grip_pose,
                    &self.right_grip_space,
                    "right_grip_pose",
                ),
            ],
        }
    }

    /// Synchronise the action set and read one frame of controller state.
    ///
    /// Every action is read independently: a failed `xrGetActionState*` keeps the last
    /// successfully read value for that control (and logs once), so one bad read never
    /// discards the whole frame nor turns a held trigger/button into a false release.
    /// If `xrSyncActions` itself fails the previous frame is returned with the error; the
    /// caller keeps its latches until input is read again.
    ///
    /// When `VrFrameDriver` installed the current frame's predicted display time, the
    /// aim/grip hand poses are sampled in the same sync and cached for [`Self::hand_poses`].
    pub fn sync_and_read(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
    ) -> Result<VrInputFrame, String> {
        let pose_time = self.frame_time.take();
        self.sync_and_read_inner(session, pose_time)
            .map(|(frame, _)| frame)
    }

    /// Synchronise once and return both controller state and aim/grip poses sampled at
    /// `predicted_display_time`.
    ///
    /// This is the explicit-time counterpart of [`Self::sync_and_read`] for callers that
    /// already hold the frame's predicted display time; the poses are also cached for
    /// [`Self::hand_poses`].
    pub fn sync_and_read_ext(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        predicted_display_time: xr::Time,
    ) -> Result<(VrInputFrame, HandPoses), String> {
        // Consume any wrapper-installed time so it cannot leak into a later call.
        self.frame_time.set(None);
        self.sync_and_read_inner(session, Some(predicted_display_time))
    }

    fn sync_and_read_inner(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        pose_time: Option<xr::Time>,
    ) -> Result<(VrInputFrame, HandPoses), String> {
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
        let poses = match pose_time {
            Some(time) => {
                let poses = self.read_hand_poses(session, time);
                self.latest_poses.set(poses);
                poses
            }
            None => self.latest_poses.get(),
        };
        Ok((frame, poses))
    }
}
