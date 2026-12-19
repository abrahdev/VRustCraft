//! Laser pointer state machine that turns a controller aim ray into synthetic
//! Starling UI pointer events.
//!
//! The pointer ray is the controller's OpenXR `aim` pose: origin at the pose
//! position, direction along its local `-Z` ([`Pose::forward`]). Each frame
//! [`LaserPointer::update`] hit-tests the panel (clamping to the panel edge
//! like a mouse stopped at the screen border), smooths the cursor in GUI
//! coordinates like Vivecraft's `GuiHandler` (`new = old * 0.7 + target * 0.3`
//! by default), resolves per-button trigger hysteresis and emits
//! [`PointerEvent`]s in Starling GUI screen coordinates.
//!
//! The integration layer converts those events to `CursorMoved`, `MouseInput`,
//! `ModifiersChanged` and `MouseWheel` window events through
//! [`StarlingScreen::gui_to_window`] and feeds them to `Game` with
//! `InputOrigin::Agent`, exactly like `horizon-ctl`.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::panel::{HitTestParams, PanelHit, Pose, StarlingScreen, UiPanel, is_valid_pose};

/// Default maximum laser distance in metres (panel intended ~1.5 m away).
pub const DEFAULT_LASER_DISTANCE_M: f32 = 5.0;
/// Default analog trigger threshold to press.
pub const DEFAULT_PRESS_THRESHOLD: f32 = 0.65;
/// Default analog trigger threshold to release.
pub const DEFAULT_RELEASE_THRESHOLD: f32 = 0.35;
/// Default GUI-pixel movement threshold between emitted moves.
pub const DEFAULT_MOVE_EPSILON_GUI: f32 = 0.01;
/// Default per-frame cursor smoothing weight: the target's share of the
/// Vivecraft `0.7 / 0.3` filter (`new = old * 0.7 + target * 0.3`).
pub const DEFAULT_CURSOR_SMOOTHING: f32 = 0.3;
/// Default vertical wheel delta emitted for each scroll detent.
pub const DEFAULT_SCROLL_STEP: f32 = 1.0;
/// Upper bound of wheel steps emitted from a single [`LaserPointer::update`].
pub const MAX_SCROLL_STEPS_PER_FRAME: usize = 16;

/// Errors validating a [`LaserConfig`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum LaserConfigError {
    #[error(
        "laser thresholds must satisfy 0 <= release < press <= 1 (got release {release}, press {press})"
    )]
    InvalidHysteresis { release: f32, press: f32 },
    #[error("laser max_distance_m must be finite and positive (got {0} m)")]
    InvalidMaxDistance(f32),
    #[error("laser move_epsilon_gui must be finite and non-negative (got {0})")]
    InvalidMoveEpsilon(f32),
    #[error("laser cursor_smoothing must be finite and within (0, 1] (got {0})")]
    InvalidCursorSmoothing(f32),
    #[error("laser scroll_step must be finite and positive (got {0})")]
    InvalidScrollStep(f32),
}

/// Tunables for the laser pointer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaserConfig {
    pub max_distance_m: f32,
    /// Trigger value at or above which an idle trigger presses.
    pub press_threshold: f32,
    /// Trigger value at or below which a pressed trigger releases.
    pub release_threshold: f32,
    /// Minimum GUI-pixel movement before another [`PointerEvent::Move`] is
    /// emitted.
    pub move_epsilon_gui: f32,
    /// Per-frame cursor smoothing weight in `(0, 1]`: `new = old * (1 -
    /// cursor_smoothing) + target * cursor_smoothing`. The default `0.3`
    /// matches Vivecraft's `0.7 / 0.3` filter; `1.0` disables smoothing and
    /// emits the exact target point (useful for tests and deterministic UI).
    pub cursor_smoothing: f32,
    /// Vertical wheel delta emitted for each detent. The default `1.0` emits
    /// `±1` steps; set to `4.0` to match Vivecraft's `±4` per step.
    pub scroll_step: f32,
}

impl Default for LaserConfig {
    fn default() -> Self {
        Self {
            max_distance_m: DEFAULT_LASER_DISTANCE_M,
            press_threshold: DEFAULT_PRESS_THRESHOLD,
            release_threshold: DEFAULT_RELEASE_THRESHOLD,
            move_epsilon_gui: DEFAULT_MOVE_EPSILON_GUI,
            cursor_smoothing: DEFAULT_CURSOR_SMOOTHING,
            scroll_step: DEFAULT_SCROLL_STEP,
        }
    }
}

impl LaserConfig {
    /// Checks that thresholds have hysteresis and distances are usable.
    pub fn validate(&self) -> Result<(), LaserConfigError> {
        if !self.max_distance_m.is_finite() || self.max_distance_m <= 0.0 {
            return Err(LaserConfigError::InvalidMaxDistance(self.max_distance_m));
        }
        if !self.move_epsilon_gui.is_finite() || self.move_epsilon_gui < 0.0 {
            return Err(LaserConfigError::InvalidMoveEpsilon(self.move_epsilon_gui));
        }
        if !self.cursor_smoothing.is_finite()
            || self.cursor_smoothing <= 0.0
            || self.cursor_smoothing > 1.0
        {
            return Err(LaserConfigError::InvalidCursorSmoothing(
                self.cursor_smoothing,
            ));
        }
        if !self.scroll_step.is_finite() || self.scroll_step <= 0.0 {
            return Err(LaserConfigError::InvalidScrollStep(self.scroll_step));
        }
        if !self.press_threshold.is_finite()
            || !self.release_threshold.is_finite()
            || self.release_threshold < 0.0
            || self.press_threshold > 1.0
            || self.release_threshold >= self.press_threshold
        {
            return Err(LaserConfigError::InvalidHysteresis {
                release: self.release_threshold,
                press: self.press_threshold,
            });
        }
        Ok(())
    }
}

/// Mouse button synthesized by the laser pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    /// Primary / left button (analog trigger).
    Primary,
    /// Secondary / right button.
    Secondary,
    /// Middle / wheel click.
    Middle,
}

impl PointerButton {
    pub const ALL: [Self; 3] = [Self::Primary, Self::Secondary, Self::Middle];

    /// Index in [`LaserPointer`]'s per-button state arrays.
    pub const fn index(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
            Self::Middle => 2,
        }
    }
}

/// Shift / Ctrl / Alt modifier state carried by pointer events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct PointerModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl PointerModifiers {
    pub const NONE: Self = Self {
        shift: false,
        ctrl: false,
        alt: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ctrl: false,
        alt: false,
    };
    pub const CTRL: Self = Self {
        shift: false,
        ctrl: true,
        alt: false,
    };
    pub const ALT: Self = Self {
        shift: false,
        ctrl: false,
        alt: true,
    };

    pub const fn new(shift: bool, ctrl: bool, alt: bool) -> Self {
        Self { shift, ctrl, alt }
    }

    pub const fn is_empty(self) -> bool {
        !self.shift && !self.ctrl && !self.alt
    }
}

/// A synthetic UI pointer event in Starling GUI screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PointerEvent {
    /// Smoothed cursor position changed: `(x, y)` is top-left-origin GUI pixels.
    Move { x: f32, y: f32 },
    /// A mouse button pressed at the current cursor position.
    Down { button: PointerButton },
    /// A mouse button released at the current cursor position.
    Up { button: PointerButton },
    /// Vertical wheel step at the current cursor position; positive scrolls
    /// up (away from the user). Each detent emits one event carrying
    /// `±LaserConfig::scroll_step`.
    Scroll { delta: f32 },
    /// Pointer Shift/Ctrl/Alt modifiers changed. Emitted before a
    /// `Down`/`Scroll` that happens in the same frame.
    ModifiersChanged(PointerModifiers),
}

impl PointerEvent {
    /// Builds a [`PointerEvent::Move`] from a GUI screen point.
    pub fn move_to(screen: Vec2) -> Self {
        Self::Move {
            x: screen.x,
            y: screen.y,
        }
    }

    /// The GUI screen point carried by a [`PointerEvent::Move`].
    pub fn position(self) -> Option<Vec2> {
        match self {
            Self::Move { x, y } => Some(Vec2::new(x, y)),
            Self::Down { .. }
            | Self::Up { .. }
            | Self::Scroll { .. }
            | Self::ModifiersChanged(_) => None,
        }
    }

    /// The button and whether it went down (`true`) or up (`false`).
    pub const fn button_state(self) -> Option<(PointerButton, bool)> {
        match self {
            Self::Down { button } => Some((button, true)),
            Self::Up { button } => Some((button, false)),
            _ => None,
        }
    }
}

/// One frame of controller input for the laser pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserInput {
    /// Controller aim pose in world/stage space; local `-Z` is the laser ray.
    pub aim: Pose,
    /// Analog primary trigger / click button in `0..=1`.
    pub trigger: f32,
    /// Analog secondary / right button in `0..=1` (digital buttons pass `0.0`
    /// or `1.0`).
    pub secondary: f32,
    /// Analog middle / wheel button in `0..=1` (digital buttons pass `0.0` or
    /// `1.0`).
    pub middle: f32,
    /// Shift/Ctrl/Alt modifiers held this frame.
    pub modifiers: PointerModifiers,
    /// Vertical scroll detents this frame (positive = wheel up). Fractional
    /// input accumulates across frames until a whole detent is reached.
    pub scroll: f32,
}

impl Default for LaserInput {
    fn default() -> Self {
        Self {
            aim: Pose::IDENTITY,
            trigger: 0.0,
            secondary: 0.0,
            middle: 0.0,
            modifiers: PointerModifiers::NONE,
            scroll: 0.0,
        }
    }
}

/// Current panel hit under the laser, in all useful coordinate spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserHover {
    /// Texture coordinates, top-left origin, following the smoothed cursor.
    pub uv: Vec2,
    /// Panel pixel coordinates, top-left origin, following the smoothed cursor.
    pub pixel: Vec2,
    /// Smoothed Starling GUI screen coordinates, top-left origin.
    pub screen: Vec2,
    /// Ray distance to the panel plane, in metres.
    pub distance_m: f32,
    /// True when the ray met the panel plane outside the quad and the cursor
    /// was clamped to the nearest edge.
    pub clipped: bool,
}

/// Hysteresis and capture state of a single mouse button.
#[derive(Clone, Copy, Debug, Default)]
struct ButtonState {
    /// Hysteresis latch of the analog value (above press threshold).
    latched: bool,
    /// A `Down` was sent to the panel and the button is dragging.
    captured: bool,
    /// A cancel released a pressed button; ignore it until it falls to the
    /// release threshold again.
    requires_release: bool,
}

/// Laser pointer state: cursor smoothing, per-button hysteresis, hover, drag
/// capture, modifiers and scroll.
#[derive(Clone, Debug)]
pub struct LaserPointer {
    config: LaserConfig,
    buttons: [ButtonState; 3],
    hover: Option<LaserHover>,
    /// Last smoothed cursor position while hovering (reset on miss/cancel).
    smoothed_screen: Option<Vec2>,
    /// Last position sent in a [`PointerEvent::Move`].
    last_screen: Option<Vec2>,
    /// Fractional scroll detents waiting to become whole steps.
    scroll_accum: f32,
    modifiers: PointerModifiers,
}

impl Default for LaserPointer {
    fn default() -> Self {
        Self::new(LaserConfig::default()).expect("default laser config is valid")
    }
}

impl LaserPointer {
    /// Creates a pointer after validating `config`.
    pub fn new(config: LaserConfig) -> Result<Self, LaserConfigError> {
        config.validate()?;
        Ok(Self {
            config,
            buttons: [ButtonState::default(); 3],
            hover: None,
            smoothed_screen: None,
            last_screen: None,
            scroll_accum: 0.0,
            modifiers: PointerModifiers::NONE,
        })
    }

    pub fn config(&self) -> &LaserConfig {
        &self.config
    }

    /// Whether the primary trigger hysteresis latch is currently pressed.
    pub fn is_trigger_down(&self) -> bool {
        self.buttons[PointerButton::Primary.index()].latched
    }

    /// Whether `button`'s hysteresis latch is currently pressed.
    pub fn is_button_down(&self, button: PointerButton) -> bool {
        self.buttons[button.index()].latched
    }

    /// Whether any button was delivered to the panel and has not been released.
    pub fn is_dragging(&self) -> bool {
        self.buttons.iter().any(|state| state.captured)
    }

    /// Whether `button` was delivered to the panel and has not been released.
    pub fn is_button_dragging(&self, button: PointerButton) -> bool {
        self.buttons[button.index()].captured
    }

    /// Current pointer modifiers (last emitted to the UI).
    pub fn modifiers(&self) -> PointerModifiers {
        self.modifiers
    }

    /// Current hover target, if the ray meets the panel plane within range.
    pub fn hover(&self) -> Option<LaserHover> {
        self.hover
    }

    /// Current smoothed cursor position in Starling GUI screen coordinates.
    pub fn cursor_screen(&self) -> Option<Vec2> {
        self.hover.map(|hover| hover.screen)
    }

    /// Cancels held presses (for example on pause, focus loss, or when the
    /// panel is hidden), returning matching [`PointerEvent::Up`] events for
    /// every captured button (primary, secondary, middle order) and a
    /// [`PointerEvent::ModifiersChanged`] clearing active modifiers. Cursor
    /// smoothing and scroll accumulation reset; the next hover snaps to the
    /// target and re-emits [`PointerEvent::Move`]. Any pressed button must
    /// fall to `release_threshold` before it can press again.
    pub fn cancel(&mut self) -> Vec<PointerEvent> {
        let mut events = Vec::new();
        for button in PointerButton::ALL {
            let state = &mut self.buttons[button.index()];
            let was_active = state.latched || state.captured;
            state.latched = false;
            state.requires_release |= was_active;
            if state.captured {
                state.captured = false;
                events.push(PointerEvent::Up { button });
            }
        }
        self.hover = None;
        self.smoothed_screen = None;
        self.last_screen = None;
        self.scroll_accum = 0.0;
        if !self.modifiers.is_empty() {
            self.modifiers = PointerModifiers::NONE;
            events.push(PointerEvent::ModifiersChanged(PointerModifiers::NONE));
        }
        events
    }

    /// Advances the pointer by one frame and returns the UI events to replay.
    ///
    /// Clipping to the panel edge is enabled only while a button is captured:
    /// while idle, a ray that crosses the plane outside the quad is a miss (no
    /// hover, no `Down` or scroll), so an off-panel press cannot click. During
    /// a drag the clipped edge point keeps tracking at the border like a mouse
    /// in a desktop window. Each button has independent press/release
    /// hysteresis, and cursor smoothing applies in GUI coordinates.
    pub fn update(
        &mut self,
        panel: &mut UiPanel,
        head_pose: Pose,
        screen: &StarlingScreen,
        input: &LaserInput,
    ) -> Vec<PointerEvent> {
        let mut events = Vec::new();
        let config = self.config;
        let values = [
            sanitize_trigger(input.trigger),
            sanitize_trigger(input.secondary),
            sanitize_trigger(input.middle),
        ];
        let scroll_input = if input.scroll.is_finite() {
            input.scroll
        } else {
            0.0
        };

        if input.modifiers != self.modifiers {
            self.modifiers = input.modifiers;
            events.push(PointerEvent::ModifiersChanged(self.modifiers));
        }

        if !is_valid_pose(input.aim) || !is_valid_pose(head_pose) {
            for button in PointerButton::ALL {
                let value = values[button.index()];
                let state = &mut self.buttons[button.index()];
                let was_active = state.latched || state.captured;
                if state.captured {
                    state.captured = false;
                    events.push(PointerEvent::Up { button });
                }
                state.latched = false;
                if was_active || value >= config.press_threshold {
                    state.requires_release = true;
                }
            }
            self.hover = None;
            self.smoothed_screen = None;
            self.last_screen = None;
            self.scroll_accum = 0.0;
            return events;
        }

        let hit = panel.hit_test(
            head_pose,
            input.aim.position,
            input.aim.forward(),
            HitTestParams {
                max_distance_m: config.max_distance_m,
                clip_to_panel: self.is_dragging(),
            },
        );
        let previous_smoothed = self.smoothed_screen;
        let target = hit.ok().map(|hit| {
            hover_from_hit(
                &hit,
                panel,
                screen,
                previous_smoothed,
                config.cursor_smoothing,
                config.move_epsilon_gui,
            )
        });

        if let Some(target) = target {
            self.smoothed_screen = Some(target.screen);
            let moved = self.last_screen.is_none_or(|last| {
                let delta = target.screen - last;
                delta.length() > config.move_epsilon_gui
            });
            if moved {
                events.push(PointerEvent::move_to(target.screen));
                self.last_screen = Some(target.screen);
            }
            self.hover = Some(target);
        } else {
            self.hover = None;
            self.smoothed_screen = None;
            self.last_screen = None;
        }

        let hover = self.hover;
        for button in PointerButton::ALL {
            let value = values[button.index()];
            let state = &mut self.buttons[button.index()];
            if state.requires_release {
                if value <= config.release_threshold {
                    state.requires_release = false;
                }
            } else if !state.latched {
                if value >= config.press_threshold {
                    state.latched = true;
                    if hover.is_some_and(|hover| !hover.clipped || state.captured) {
                        state.captured = true;
                        events.push(PointerEvent::Down { button });
                    }
                }
            } else if value <= config.release_threshold {
                state.latched = false;
                if state.captured {
                    state.captured = false;
                    events.push(PointerEvent::Up { button });
                }
            }
        }

        let can_scroll = self
            .hover
            .is_some_and(|hover| !hover.clipped || self.is_dragging());
        if can_scroll {
            emit_scroll(
                &mut events,
                &mut self.scroll_accum,
                scroll_input,
                config.scroll_step,
            );
        } else {
            self.scroll_accum = 0.0;
        }

        events
    }
}

fn emit_scroll(
    events: &mut Vec<PointerEvent>,
    accum: &mut f32,
    scroll_input: f32,
    scroll_step: f32,
) {
    if scroll_input == 0.0 {
        return;
    }
    let combined = *accum + scroll_input;
    if !combined.is_finite() {
        *accum = 0.0;
        return;
    }
    let steps = combined.trunc();
    let cap = MAX_SCROLL_STEPS_PER_FRAME as f32;
    let capped = steps.clamp(-cap, cap);
    *accum = if steps == capped {
        combined - steps
    } else {
        0.0
    };
    if capped == 0.0 {
        return;
    }
    let sign = capped.signum();
    let count = capped.abs() as usize;
    for _ in 0..count {
        events.push(PointerEvent::Scroll {
            delta: sign * scroll_step,
        });
    }
}

fn sanitize_trigger(trigger: f32) -> f32 {
    if trigger.is_finite() {
        trigger.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn hover_from_hit(
    hit: &PanelHit,
    panel: &UiPanel,
    screen: &StarlingScreen,
    previous_smoothed: Option<Vec2>,
    cursor_smoothing: f32,
    move_epsilon_gui: f32,
) -> LaserHover {
    let raw_screen = panel.pixel_to_screen(hit.pixel, screen);
    let smoothed = match previous_smoothed {
        Some(previous) if cursor_smoothing < 1.0 => {
            // Snap once the remaining distance is within the move epsilon so
            // f32 rounding cannot stall a fraction of a pixel short and the
            // cursor settles exactly on a clamped panel edge.
            if previous.distance(raw_screen) <= move_epsilon_gui {
                raw_screen
            } else {
                previous.lerp(raw_screen, cursor_smoothing)
            }
        }
        _ => raw_screen,
    };
    if smoothed == raw_screen {
        return LaserHover {
            uv: hit.uv,
            pixel: hit.pixel,
            screen: raw_screen,
            distance_m: hit.distance_m,
            clipped: hit.clipped,
        };
    }
    let uv = screen.gui_to_uv(smoothed).clamp(Vec2::ZERO, Vec2::ONE);
    LaserHover {
        uv,
        pixel: uv * panel.pixel_size(),
        screen: smoothed,
        distance_m: hit.distance_m,
        clipped: hit.clipped,
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use glam::Vec3;

    use super::*;

    fn panel() -> UiPanel {
        UiPanel::world(1.6, 0.9, 1600, 900, Pose::IDENTITY).unwrap()
    }

    fn screen() -> StarlingScreen {
        StarlingScreen::new([1600, 900], 4.0, [0.0, 0.0])
    }

    fn exact_laser() -> LaserPointer {
        LaserPointer::new(LaserConfig {
            cursor_smoothing: 1.0,
            ..LaserConfig::default()
        })
        .unwrap()
    }

    fn aim_away(position: Vec3) -> Pose {
        Pose::new(position, glam::Quat::from_rotation_y(PI))
    }

    fn center_aim() -> Pose {
        Pose::from_translation(Vec3::new(0.0, 0.0, 2.0))
    }

    fn button_input(aim: Pose, button: PointerButton, value: f32) -> LaserInput {
        let mut input = LaserInput {
            aim,
            ..LaserInput::default()
        };
        match button {
            PointerButton::Primary => input.trigger = value,
            PointerButton::Secondary => input.secondary = value,
            PointerButton::Middle => input.middle = value,
        }
        input
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_vec2_close(actual: Vec2, expected: Vec2) {
        assert_close(actual.x, expected.x);
        assert_close(actual.y, expected.y);
    }

    #[test]
    fn default_config_is_valid_and_invalid_configs_are_rejected() {
        assert_eq!(LaserConfig::default().cursor_smoothing, 0.3);
        assert_eq!(LaserConfig::default().scroll_step, 1.0);
        assert!(LaserConfig::default().validate().is_ok());
        assert!(LaserPointer::default().hover().is_none());

        for (config, _label) in [
            (
                LaserConfig {
                    release_threshold: 0.7,
                    press_threshold: 0.5,
                    ..LaserConfig::default()
                },
                "release >= press",
            ),
            (
                LaserConfig {
                    release_threshold: 0.5,
                    press_threshold: 0.5,
                    ..LaserConfig::default()
                },
                "equal thresholds",
            ),
            (
                LaserConfig {
                    press_threshold: 1.2,
                    ..LaserConfig::default()
                },
                "press > 1",
            ),
            (
                LaserConfig {
                    max_distance_m: 0.0,
                    ..LaserConfig::default()
                },
                "zero distance",
            ),
            (
                LaserConfig {
                    max_distance_m: f32::NAN,
                    ..LaserConfig::default()
                },
                "nan distance",
            ),
            (
                LaserConfig {
                    move_epsilon_gui: -1.0,
                    ..LaserConfig::default()
                },
                "negative epsilon",
            ),
            (
                LaserConfig {
                    cursor_smoothing: 0.0,
                    ..LaserConfig::default()
                },
                "zero smoothing",
            ),
            (
                LaserConfig {
                    cursor_smoothing: 1.5,
                    ..LaserConfig::default()
                },
                "smoothing > 1",
            ),
            (
                LaserConfig {
                    cursor_smoothing: f32::NAN,
                    ..LaserConfig::default()
                },
                "nan smoothing",
            ),
            (
                LaserConfig {
                    scroll_step: 0.0,
                    ..LaserConfig::default()
                },
                "zero scroll step",
            ),
            (
                LaserConfig {
                    scroll_step: -4.0,
                    ..LaserConfig::default()
                },
                "negative scroll step",
            ),
            (
                LaserConfig {
                    scroll_step: f32::INFINITY,
                    ..LaserConfig::default()
                },
                "infinite scroll step",
            ),
        ] {
            assert!(
                LaserPointer::new(config).is_err(),
                "config should be rejected: {_label}"
            );
        }
    }

    #[test]
    fn hover_moves_emit_gui_coordinates_once_per_change() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center_aim(),
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);
        let hover = laser.hover().expect("center hover");
        assert_eq!(hover.uv, Vec2::new(0.5, 0.5));
        assert_eq!(hover.pixel, Vec2::new(800.0, 450.0));
        assert_eq!(hover.screen, Vec2::new(200.0, 112.5));
        assert_close(hover.distance_m, 2.0);
        assert!(!hover.clipped);
        assert_eq!(laser.cursor_screen(), Some(Vec2::new(200.0, 112.5)));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center_aim(),
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty(), "unchanged pose must not resend Move");

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: Pose::from_translation(Vec3::new(0.4, 0.225, 2.0)),
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 300.0, y: 56.25 }]);
        let hover = laser.hover().expect("corner hover");
        assert_eq!(hover.uv, Vec2::new(0.75, 0.25));
        assert_eq!(hover.pixel, Vec2::new(1200.0, 225.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: aim_away(Vec3::new(0.0, 0.0, 2.0)),
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());
        assert!(laser.hover().is_none());
    }

    #[test]
    fn cursor_smoothing_defaults_to_vivecraft_weight_and_converges() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center_aim(),
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![PointerEvent::Move { x: 200.0, y: 112.5 }],
            "first hover snaps to the target"
        );

        let target_aim = Pose::from_translation(Vec3::new(0.4, 0.225, 2.0));
        let target = Vec2::new(300.0, 56.25);
        let first = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: target_aim,
                ..LaserInput::default()
            },
        );
        assert_eq!(first.len(), 1);
        // 0.7 * (200, 112.5) + 0.3 * (300, 56.25)
        assert_vec2_close(first[0].position().unwrap(), Vec2::new(230.0, 95.625));

        let second = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: target_aim,
                ..LaserInput::default()
            },
        );
        assert_eq!(second.len(), 1);
        assert_vec2_close(second[0].position().unwrap(), Vec2::new(251.0, 83.8125));

        let mut previous = second[0].position().unwrap();
        let mut saw_event = true;
        let mut last_event = previous;
        for _ in 0..200 {
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim: target_aim,
                    ..LaserInput::default()
                },
            );
            let cursor = laser.cursor_screen().expect("still hovering");
            assert!(cursor.x >= previous.x && cursor.x <= target.x + 1e-3);
            assert!(cursor.y <= previous.y && cursor.y >= target.y - 1e-3);
            previous = cursor;
            if events.is_empty() {
                saw_event = false;
            } else {
                assert_eq!(events.len(), 1);
                let emitted = events[0].position().unwrap();
                assert!(emitted.x >= last_event.x && emitted.x <= target.x + 1e-3);
                assert!(emitted.y <= last_event.y && emitted.y >= target.y - 1e-3);
                last_event = emitted;
                saw_event = true;
            }
        }
        assert!(!saw_event, "converged cursor must stop emitting Move");
        assert_vec2_close(laser.cursor_screen().unwrap(), target);
        assert!(laser.cursor_screen().unwrap().distance(target) < 0.01);
        let final_cursor = laser.cursor_screen().unwrap();
        assert_vec2_close(laser.hover().unwrap().screen, final_cursor);
    }

    #[test]
    fn cursor_smoothing_of_one_tracks_exactly_and_respects_epsilon() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::new(LaserConfig {
            cursor_smoothing: 1.0,
            move_epsilon_gui: 2.0,
            ..LaserConfig::default()
        })
        .unwrap();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center_aim(),
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);

        // 1.0 GUI pixel move: below the 2.0 px epsilon, no Move is emitted.
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: Pose::from_translation(Vec3::new(0.004, 0.0, 2.0)),
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());
        assert_close(laser.cursor_screen().unwrap().x, 201.0);

        // A 3.0 px move exceeds the epsilon and emits the exact target.
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: Pose::from_translation(Vec3::new(0.016, 0.0, 2.0)),
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 204.0, y: 112.5 }]);
    }

    #[test]
    fn smoothed_drag_clamps_to_the_panel_edge() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();

        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center_aim(),
                ..LaserInput::default()
            },
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center_aim(), PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );

        let outside_right = Pose::from_translation(Vec3::new(2.0, 0.0, 2.0));
        let edge = Vec2::new(400.0, 112.5);
        let mut previous_x = 200.0f32;
        for _ in 0..100 {
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(outside_right, PointerButton::Primary, 0.8),
            );
            let cursor = laser.cursor_screen().expect("clipped drag hover");
            assert!(cursor.x >= previous_x && cursor.x <= edge.x + 1e-3);
            assert_close(cursor.y, edge.y);
            for event in &events {
                if let Some(point) = event.position() {
                    assert!(point.x >= previous_x && point.x <= edge.x + 1e-3);
                }
            }
            previous_x = cursor.x;
        }
        assert_vec2_close(laser.cursor_screen().unwrap(), edge);
        let hover = laser.hover().unwrap();
        assert!(hover.clipped);
        assert_eq!(hover.uv, Vec2::new(1.0, 0.5));
        assert_eq!(hover.pixel, Vec2::new(1600.0, 450.0));
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(outside_right, PointerButton::Primary, 0.0),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(!laser.is_dragging());
        assert!(laser.hover().is_some_and(|hover| hover.clipped));
    }

    #[test]
    fn trigger_uses_hysteresis_and_emits_click_edges() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let aim = center_aim();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );
        assert_eq!(events.len(), 1);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.4),
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.65),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        assert!(laser.is_trigger_down());
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.5),
        );
        assert!(events.is_empty(), "between thresholds keeps the click held");
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.36),
        );
        assert!(events.is_empty());
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.35),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(!laser.is_trigger_down());
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.5),
        );
        assert!(events.is_empty(), "must re-cross the press threshold");

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(aim, PointerButton::Primary, 0.7),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
    }

    #[test]
    fn secondary_and_middle_buttons_have_independent_hysteresis() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let aim = center_aim();
        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );

        for button in [PointerButton::Secondary, PointerButton::Middle] {
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(aim, button, 0.5),
            );
            assert!(events.is_empty(), "{button:?} below press threshold");
            assert!(!laser.is_button_down(button));

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(aim, button, 0.7),
            );
            assert_eq!(events, vec![PointerEvent::Down { button }]);
            assert!(laser.is_button_down(button));
            assert!(laser.is_button_dragging(button));
            assert!(laser.is_dragging());

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(aim, button, 0.5),
            );
            assert!(events.is_empty(), "held between thresholds");
            assert!(laser.is_button_dragging(button));

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(aim, button, 0.2),
            );
            assert_eq!(events, vec![PointerEvent::Up { button }]);
            assert!(!laser.is_button_down(button));
            assert!(!laser.is_button_dragging(button));
            assert!(!laser.is_dragging());
            assert!(!laser.is_trigger_down(), "primary was never pressed");
        }

        // Both buttons can be held at once and release independently.
        let mut both = LaserInput {
            aim,
            secondary: 0.8,
            middle: 0.8,
            ..LaserInput::default()
        };
        assert_eq!(
            laser.update(&mut panel, Pose::IDENTITY, &screen, &both),
            vec![
                PointerEvent::Down {
                    button: PointerButton::Secondary
                },
                PointerEvent::Down {
                    button: PointerButton::Middle
                },
            ]
        );
        both.secondary = 0.0;
        assert_eq!(
            laser.update(&mut panel, Pose::IDENTITY, &screen, &both),
            vec![PointerEvent::Up {
                button: PointerButton::Secondary
            }]
        );
        assert!(laser.is_button_dragging(PointerButton::Middle));
        both.middle = 0.0;
        assert_eq!(
            laser.update(&mut panel, Pose::IDENTITY, &screen, &both),
            vec![PointerEvent::Up {
                button: PointerButton::Middle
            }]
        );
        assert!(!laser.is_dragging());
    }

    #[test]
    fn pressing_off_panel_does_not_click_until_released() {
        let off_panel = Pose::from_translation(Vec3::new(2.0, 0.0, 2.0));
        let center = center_aim();
        for button in PointerButton::ALL {
            let mut panel = panel();
            let screen = screen();
            let mut laser = exact_laser();

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    scroll: 1.0,
                    ..button_input(off_panel, button, 0.8)
                },
            );
            assert!(
                events.is_empty(),
                "{button:?}: off-panel plane hit must not emit Move/Down/Scroll"
            );
            assert!(laser.is_button_down(button));
            assert!(!laser.is_button_dragging(button));
            assert!(!laser.is_dragging());
            assert!(laser.hover().is_none());
            assert!(laser.cursor_screen().is_none());

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, button, 0.8),
            );
            assert_eq!(
                events,
                vec![PointerEvent::Move { x: 200.0, y: 112.5 }],
                "{button:?}: no Down while already latched off-panel"
            );
            assert!(!laser.is_button_dragging(button));

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, button, 0.2),
            );
            assert!(events.is_empty());
            assert!(!laser.is_button_down(button));

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, button, 0.8),
            );
            assert_eq!(events, vec![PointerEvent::Down { button }]);
            assert!(laser.is_button_dragging(button));

            let cancelled = laser.cancel();
            assert_eq!(cancelled, vec![PointerEvent::Up { button }]);
            assert!(!laser.is_button_dragging(button));
            assert!(laser.cancel().is_empty());
        }
    }

    #[test]
    fn cancel_clears_every_button_modifier_and_smoothing_state() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let aim = center_aim();

        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                secondary: 0.8,
                middle: 0.8,
                modifiers: PointerModifiers::new(true, true, true),
                scroll: 0.5,
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::ModifiersChanged(PointerModifiers::new(true, true, true)),
                PointerEvent::Down {
                    button: PointerButton::Primary
                },
                PointerEvent::Down {
                    button: PointerButton::Secondary
                },
                PointerEvent::Down {
                    button: PointerButton::Middle
                },
            ]
        );
        assert!(laser.is_dragging());
        assert_eq!(laser.modifiers(), PointerModifiers::new(true, true, true));

        let cancelled = laser.cancel();
        assert_eq!(
            cancelled,
            vec![
                PointerEvent::Up {
                    button: PointerButton::Primary
                },
                PointerEvent::Up {
                    button: PointerButton::Secondary
                },
                PointerEvent::Up {
                    button: PointerButton::Middle
                },
                PointerEvent::ModifiersChanged(PointerModifiers::NONE),
            ]
        );
        assert!(!laser.is_dragging());
        assert!(!laser.is_trigger_down());
        assert!(laser.hover().is_none());
        assert_eq!(laser.modifiers(), PointerModifiers::NONE);

        // Held triggers cannot press again until they release.
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                secondary: 0.8,
                middle: 0.8,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.2,
                secondary: 0.2,
                middle: 0.2,
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                secondary: 0.8,
                middle: 0.8,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::Down {
                    button: PointerButton::Primary
                },
                PointerEvent::Down {
                    button: PointerButton::Secondary
                },
                PointerEvent::Down {
                    button: PointerButton::Middle
                },
            ]
        );
    }

    #[test]
    fn cancel_requires_release_before_pressing_again() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let center = center_aim();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        assert_eq!(
            laser.cancel(),
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(!laser.is_trigger_down());
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Move { x: 200.0, y: 112.5 }],
            "hover returns with Move but held trigger must not press"
        );
        assert!(!laser.is_trigger_down());
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.5),
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.35),
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        assert!(laser.is_dragging());
    }

    #[test]
    fn losing_hover_emits_move_before_down_when_it_returns() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let center = center_aim();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: aim_away(Vec3::new(0.0, 0.0, 2.0)),
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());
        assert!(laser.hover().is_none());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::Move { x: 200.0, y: 112.5 },
                PointerEvent::Down {
                    button: PointerButton::Primary
                },
            ]
        );
        assert!(laser.is_dragging());
    }

    #[test]
    fn dragging_clamps_moves_to_the_panel_edge() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let center = center_aim();

        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                ..LaserInput::default()
            },
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Down {
                button: PointerButton::Primary
            }]
        );
        assert!(laser.is_dragging());

        let outside_right = Pose::from_translation(Vec3::new(2.0, 0.0, 2.0));
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(outside_right, PointerButton::Primary, 0.8),
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 400.0, y: 112.5 }]);
        let hover = laser.hover().expect("clipped hover");
        assert!(hover.clipped);
        assert_eq!(hover.uv, Vec2::new(1.0, 0.5));
        assert_eq!(hover.pixel, Vec2::new(1600.0, 450.0));
        assert_eq!(hover.screen, Vec2::new(400.0, 112.5));
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(outside_right, PointerButton::Primary, 0.8),
        );
        assert!(events.is_empty());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(outside_right, PointerButton::Primary, 0.0),
        );
        assert_eq!(
            events,
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(!laser.is_dragging());
        assert!(laser.hover().is_some_and(|hover| hover.clipped));
    }

    #[test]
    fn scroll_emits_discrete_steps_and_accumulates_partial_detents() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let aim = center_aim();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 1.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::Move { x: 200.0, y: 112.5 },
                PointerEvent::Scroll { delta: 1.0 },
            ]
        );

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: -1.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Scroll { delta: -1.0 }]);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 2.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::Scroll { delta: 1.0 },
                PointerEvent::Scroll { delta: 1.0 },
            ]
        );

        for expected_scroll in [0.3, 0.3, 0.3] {
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim,
                    scroll: expected_scroll,
                    ..LaserInput::default()
                },
            );
            assert!(events.is_empty(), "0.9 accumulated has not reached 1");
        }
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 0.2,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Scroll { delta: 1.0 }]);

        // Off-panel scroll is dropped and does not accumulate.
        let away = aim_away(Vec3::new(0.0, 0.0, 2.0));
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: away,
                scroll: 0.9,
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 0.2,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);

        // NaN scroll is ignored.
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: f32::NAN,
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty());
    }

    #[test]
    fn scroll_step_is_configurable_and_events_are_capped() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::new(LaserConfig {
            cursor_smoothing: 1.0,
            scroll_step: 4.0,
            ..LaserConfig::default()
        })
        .unwrap();

        let aim = center_aim();
        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 1.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Scroll { delta: 4.0 }]);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                scroll: 1000.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(events.len(), MAX_SCROLL_STEPS_PER_FRAME);
        assert!(
            events
                .iter()
                .all(|event| *event == PointerEvent::Scroll { delta: 4.0 })
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty(), "capped scroll leaves no stored detents");
    }

    #[test]
    fn modifiers_emit_changes_once_and_before_down_events() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        let aim = center_aim();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                ..LaserInput::default()
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);

        let shift = PointerModifiers::SHIFT;
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                modifiers: shift,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::ModifiersChanged(shift),
                PointerEvent::Down {
                    button: PointerButton::Primary
                },
            ]
        );
        assert_eq!(laser.modifiers(), shift);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                modifiers: shift,
                ..LaserInput::default()
            },
        );
        assert!(events.is_empty(), "unchanged modifiers are not re-emitted");

        let both = PointerModifiers::new(true, true, false);
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.8,
                modifiers: both,
                scroll: 1.0,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::ModifiersChanged(both),
                PointerEvent::Scroll { delta: 1.0 },
            ]
        );

        let alt = PointerModifiers::new(false, false, true);
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.0,
                modifiers: alt,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::ModifiersChanged(alt),
                PointerEvent::Up {
                    button: PointerButton::Primary
                },
            ]
        );

        let cancelled = laser.cancel();
        assert_eq!(
            cancelled,
            vec![PointerEvent::ModifiersChanged(PointerModifiers::NONE)]
        );
        assert!(laser.modifiers().is_empty());
    }

    #[test]
    fn invalid_aim_and_head_poses_reject_hover_and_release_safely() {
        let center = center_aim();
        let invalid_poses = [
            Pose {
                position: Vec3::new(f32::NAN, 0.0, 2.0),
                orientation: glam::Quat::IDENTITY,
            },
            Pose {
                position: Vec3::new(0.0, f32::INFINITY, 2.0),
                orientation: glam::Quat::IDENTITY,
            },
            Pose {
                position: Vec3::new(0.0, 0.0, 2.0),
                orientation: glam::Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            },
            Pose {
                position: Vec3::new(0.0, 0.0, 2.0),
                orientation: glam::Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
            },
            Pose {
                position: Vec3::new(0.0, 0.0, 2.0),
                orientation: glam::Quat::from_xyzw(0.0, 0.0, f32::INFINITY, 1.0),
            },
        ];

        for invalid in invalid_poses {
            let mut panel = panel();
            let screen = screen();
            let mut laser = exact_laser();

            laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim: center,
                    ..LaserInput::default()
                },
            );
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, PointerButton::Primary, 0.8),
            );
            assert_eq!(
                events,
                vec![PointerEvent::Down {
                    button: PointerButton::Primary
                }]
            );
            assert!(laser.is_dragging());

            // An invalid pose must not hover, click or scroll; an active drag
            // gets a safe Up and the button must be released before pressing.
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim: invalid,
                    trigger: 0.8,
                    scroll: 1.0,
                    ..LaserInput::default()
                },
            );
            assert_eq!(
                events,
                vec![PointerEvent::Up {
                    button: PointerButton::Primary
                }],
                "invalid aim {invalid:?}"
            );
            assert!(laser.hover().is_none());
            assert!(laser.cursor_screen().is_none());
            assert!(!laser.is_dragging());
            assert!(!laser.is_trigger_down());

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim: invalid,
                    trigger: 0.8,
                    scroll: 1.0,
                    ..LaserInput::default()
                },
            );
            assert!(events.is_empty(), "invalid pose repeats no events");

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, PointerButton::Primary, 0.8),
            );
            assert_eq!(
                events,
                vec![PointerEvent::Move { x: 200.0, y: 112.5 }],
                "valid pose returns with Move but cannot press while held"
            );
            assert!(!laser.is_dragging());

            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, PointerButton::Primary, 0.2),
            );
            assert!(events.is_empty());
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &button_input(center, PointerButton::Primary, 0.8),
            );
            assert_eq!(
                events,
                vec![PointerEvent::Down {
                    button: PointerButton::Primary
                }]
            );
        }

        // An invalid head pose is rejected the same way, even for a world panel.
        let mut panel = panel();
        let screen = screen();
        let mut laser = exact_laser();
        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                ..LaserInput::default()
            },
        );
        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &button_input(center, PointerButton::Primary, 0.8),
        );
        let invalid_head = Pose {
            position: Vec3::new(f32::NAN, 0.0, 0.0),
            orientation: glam::Quat::IDENTITY,
        };
        let events = laser.update(
            &mut panel,
            invalid_head,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                ..LaserInput::default()
            },
        );
        assert_eq!(
            events,
            vec![PointerEvent::Up {
                button: PointerButton::Primary
            }]
        );
        assert!(laser.hover().is_none());
        assert!(!laser.is_dragging());
    }

    #[test]
    fn pointer_event_helpers_expose_move_position_and_button_state() {
        assert_eq!(
            PointerEvent::move_to(Vec2::new(3.0, 4.0)).position(),
            Some(Vec2::new(3.0, 4.0))
        );
        assert_eq!(
            PointerEvent::Down {
                button: PointerButton::Secondary
            }
            .position(),
            None
        );
        assert_eq!(
            PointerEvent::Up {
                button: PointerButton::Middle
            }
            .button_state(),
            Some((PointerButton::Middle, false))
        );
        assert_eq!(
            PointerEvent::Down {
                button: PointerButton::Primary
            }
            .button_state(),
            Some((PointerButton::Primary, true))
        );
        assert_eq!(PointerEvent::Scroll { delta: 1.0 }.position(), None);
        assert_eq!(
            PointerEvent::ModifiersChanged(PointerModifiers::SHIFT).position(),
            None
        );
        assert_eq!(PointerEvent::Scroll { delta: 1.0 }.button_state(), None);
        assert!(PointerModifiers::NONE.is_empty());
        assert!(!PointerModifiers::ALT.is_empty());
        assert_eq!(
            PointerModifiers::new(true, false, true),
            PointerModifiers {
                shift: true,
                ctrl: false,
                alt: true
            }
        );
    }
}
