//! Laser pointer state machine that turns a controller aim ray into synthetic
//! Starling UI pointer events.
//!
//! The pointer ray is the controller's OpenXR `aim` pose: origin at the pose
//! position, direction along its local `-Z` ([`Pose::forward`]). Each frame
//! [`LaserPointer::update`] hit-tests the panel (clamping to the panel edge
//! like a mouse stopped at the screen border), resolves trigger hysteresis and
//! emits [`PointerEvent`]s in Starling GUI screen coordinates.
//!
//! The integration layer converts those events to `CursorMoved`, `MouseInput`
//! and `MouseWheel` window events through [`StarlingScreen::gui_to_window`] and
//! feeds them to `Game` with `InputOrigin::Agent`, exactly like `horizon-ctl`.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::panel::{HitTestParams, PanelHit, Pose, StarlingScreen, UiPanel};

/// Default maximum laser distance in metres (panel intended ~1.5 m away).
pub const DEFAULT_LASER_DISTANCE_M: f32 = 5.0;
/// Default analog trigger threshold to press.
pub const DEFAULT_PRESS_THRESHOLD: f32 = 0.65;
/// Default analog trigger threshold to release.
pub const DEFAULT_RELEASE_THRESHOLD: f32 = 0.35;
/// Default GUI-pixel movement threshold between emitted moves.
pub const DEFAULT_MOVE_EPSILON_GUI: f32 = 0.01;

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
}

impl Default for LaserConfig {
    fn default() -> Self {
        Self {
            max_distance_m: DEFAULT_LASER_DISTANCE_M,
            press_threshold: DEFAULT_PRESS_THRESHOLD,
            release_threshold: DEFAULT_RELEASE_THRESHOLD,
            move_epsilon_gui: DEFAULT_MOVE_EPSILON_GUI,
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

/// A synthetic UI pointer event in Starling GUI screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PointerEvent {
    /// Cursor position changed: `(x, y)` is top-left-origin GUI pixels.
    Move { x: f32, y: f32 },
    /// Primary button pressed at the current cursor position.
    Down,
    /// Primary button released at the current cursor position.
    Up,
    /// Vertical wheel scroll at the current cursor position; positive scrolls
    /// up (away from the user).
    Scroll { delta: f32 },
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
            Self::Down | Self::Up | Self::Scroll { .. } => None,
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
    /// Vertical scroll detents this frame (positive = wheel up).
    pub scroll: f32,
}

impl Default for LaserInput {
    fn default() -> Self {
        Self {
            aim: Pose::IDENTITY,
            trigger: 0.0,
            scroll: 0.0,
        }
    }
}

/// Current panel hit under the laser, in all useful coordinate spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserHover {
    /// Texture coordinates, top-left origin.
    pub uv: Vec2,
    /// Panel pixel coordinates, top-left origin.
    pub pixel: Vec2,
    /// Starling GUI screen coordinates, top-left origin.
    pub screen: Vec2,
    /// Ray distance to the panel plane, in metres.
    pub distance_m: f32,
    /// True when the ray met the panel plane outside the quad and the cursor
    /// was clamped to the nearest edge.
    pub clipped: bool,
}

/// Laser pointer state: trigger hysteresis, hover, drag capture and scroll.
#[derive(Clone, Debug)]
pub struct LaserPointer {
    config: LaserConfig,
    /// Hysteresis latch of the analog trigger (above press threshold).
    latched: bool,
    /// A `Down` was sent to the panel and the pointer is dragging.
    captured: bool,
    /// A cancel released a pressed trigger; ignore it until it falls to the
    /// release threshold again.
    requires_release: bool,
    hover: Option<LaserHover>,
    last_screen: Option<Vec2>,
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
            latched: false,
            captured: false,
            requires_release: false,
            hover: None,
            last_screen: None,
        })
    }

    pub fn config(&self) -> &LaserConfig {
        &self.config
    }

    /// Whether the trigger hysteresis latch is currently pressed.
    pub fn is_trigger_down(&self) -> bool {
        self.latched
    }

    /// Whether a press was delivered to the panel and has not been released.
    pub fn is_dragging(&self) -> bool {
        self.captured
    }

    /// Current hover target, if the ray meets the panel plane within range.
    pub fn hover(&self) -> Option<LaserHover> {
        self.hover
    }

    /// Current cursor position in Starling GUI screen coordinates.
    pub fn cursor_screen(&self) -> Option<Vec2> {
        self.hover.map(|hover| hover.screen)
    }

    /// Cancels a held press (for example on pause, focus loss, or when the
    /// panel is hidden), returning the matching [`PointerEvent::Up`] if a
    /// press was active. The trigger hysteresis is rearmed: if the trigger was
    /// down, it must fall to `release_threshold` before it can press again.
    /// The next hover re-emits [`PointerEvent::Move`].
    pub fn cancel(&mut self) -> Vec<PointerEvent> {
        let was_triggered = self.latched || self.captured;
        self.latched = false;
        self.requires_release |= was_triggered;
        self.hover = None;
        self.last_screen = None;
        if self.captured {
            self.captured = false;
            vec![PointerEvent::Up]
        } else {
            Vec::new()
        }
    }

    /// Advances the pointer by one frame and returns the UI events to replay.
    ///
    /// Clipping to the panel edge is enabled only while a press is captured:
    /// while idle, a ray that crosses the plane outside the quad is a miss (no
    /// hover, no `Down` or scroll), so an off-panel press cannot click. During
    /// a drag the clipped edge point keeps tracking at the border like a mouse
    /// in a desktop window.
    pub fn update(
        &mut self,
        panel: &mut UiPanel,
        head_pose: Pose,
        screen: &StarlingScreen,
        input: &LaserInput,
    ) -> Vec<PointerEvent> {
        let mut events = Vec::new();
        let trigger = sanitize_trigger(input.trigger);
        let scroll = if input.scroll.is_finite() {
            input.scroll
        } else {
            0.0
        };

        let hit = panel.hit_test(
            head_pose,
            input.aim.position,
            input.aim.forward(),
            HitTestParams {
                max_distance_m: self.config.max_distance_m,
                clip_to_panel: self.captured,
            },
        );
        let target = hit.ok().map(|hit| hover_from_hit(&hit, panel, screen));
        if let Some(target) = target {
            let moved = self
                .last_screen
                .is_none_or(|last| last.distance(target.screen) > self.config.move_epsilon_gui);
            if moved {
                events.push(PointerEvent::move_to(target.screen));
                self.last_screen = Some(target.screen);
            }
        } else {
            self.last_screen = None;
        }
        self.hover = target;

        if self.requires_release {
            if trigger <= self.config.release_threshold {
                self.requires_release = false;
            }
        } else if !self.latched {
            if trigger >= self.config.press_threshold {
                self.latched = true;
                if self
                    .hover
                    .is_some_and(|hover| !hover.clipped || self.captured)
                {
                    self.captured = true;
                    events.push(PointerEvent::Down);
                }
            }
        } else if trigger <= self.config.release_threshold {
            self.latched = false;
            if self.captured {
                self.captured = false;
                events.push(PointerEvent::Up);
            }
        }

        if self
            .hover
            .is_some_and(|hover| !hover.clipped || self.captured)
            && scroll.abs() > 1e-6
        {
            events.push(PointerEvent::Scroll { delta: scroll });
        }

        events
    }
}

fn sanitize_trigger(trigger: f32) -> f32 {
    if trigger.is_finite() {
        trigger.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn hover_from_hit(hit: &PanelHit, panel: &UiPanel, screen: &StarlingScreen) -> LaserHover {
    LaserHover {
        uv: hit.uv,
        pixel: hit.pixel,
        screen: panel.pixel_to_screen(hit.pixel, screen),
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

    fn aim_away(position: Vec3) -> Pose {
        Pose::new(position, glam::Quat::from_rotation_y(PI))
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn default_config_is_valid_and_invalid_configs_are_rejected() {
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
        let mut laser = LaserPointer::default();

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: Pose::from_translation(Vec3::new(0.0, 0.0, 2.0)),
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
                aim: Pose::from_translation(Vec3::new(0.0, 0.0, 2.0)),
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
    fn trigger_uses_hysteresis_and_emits_click_edges() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let aim = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        assert_eq!(events.len(), 1);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.4,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.65,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
        assert!(laser.is_trigger_down());
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.5,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty(), "between thresholds keeps the click held");
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.36,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.35,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Up]);
        assert!(!laser.is_trigger_down());
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.5,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty(), "must re-cross the press threshold");

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.7,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
    }

    #[test]
    fn pressing_off_panel_does_not_click_until_released() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        // The ray crosses the panel plane outside the quad, so clipping would
        // park it on the edge if clipping were enabled while idle.
        let off_panel = Pose::from_translation(Vec3::new(2.0, 0.0, 2.0));
        let center = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: off_panel,
                trigger: 0.8,
                scroll: 1.0,
            },
        );
        assert!(
            events.is_empty(),
            "off-panel plane hit must not emit Move/Down/Scroll"
        );
        assert!(laser.is_trigger_down());
        assert!(!laser.is_dragging());
        assert!(laser.hover().is_none());
        assert!(laser.cursor_screen().is_none());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);
        assert!(
            !laser.is_dragging(),
            "no Down while already latched off-panel"
        );

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.2,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
        assert!(laser.is_dragging());

        let cancelled = laser.cancel();
        assert_eq!(cancelled, vec![PointerEvent::Up]);
        assert!(!laser.is_dragging());
        assert!(laser.cancel().is_empty());
    }

    #[test]
    fn cancel_requires_release_before_pressing_again() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let center = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
        assert_eq!(laser.cancel(), vec![PointerEvent::Up]);
        assert!(!laser.is_trigger_down());
        assert!(!laser.is_dragging());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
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
            &LaserInput {
                aim: center,
                trigger: 0.5,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.35,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(!laser.is_trigger_down());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
        assert!(laser.is_dragging());
    }

    #[test]
    fn losing_hover_emits_move_before_down_when_it_returns() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let center = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 200.0, y: 112.5 }]);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: aim_away(Vec3::new(0.0, 0.0, 2.0)),
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());
        assert!(laser.hover().is_none());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(
            events,
            vec![
                PointerEvent::Move { x: 200.0, y: 112.5 },
                PointerEvent::Down,
            ]
        );
        assert!(laser.is_dragging());
    }

    #[test]
    fn dragging_clamps_moves_to_the_panel_edge() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let center = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: center,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Down]);
        assert!(laser.is_dragging());

        let outside_right = Pose::from_translation(Vec3::new(2.0, 0.0, 2.0));
        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: outside_right,
                trigger: 0.8,
                scroll: 0.0,
            },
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
            &LaserInput {
                aim: outside_right,
                trigger: 0.8,
                scroll: 0.0,
            },
        );
        assert!(events.is_empty());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: outside_right,
                trigger: 0.0,
                scroll: 0.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Up]);
        assert!(!laser.is_dragging());
        assert!(laser.hover().is_some_and(|hover| hover.clipped));
    }

    #[test]
    fn scroll_emits_only_while_hovering() {
        let mut panel = panel();
        let screen = screen();
        let mut laser = LaserPointer::default();
        let aim = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim,
                trigger: 0.0,
                scroll: 1.0,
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
                trigger: 0.0,
                scroll: -2.0,
            },
        );
        assert_eq!(events, vec![PointerEvent::Scroll { delta: -2.0 }]);

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: aim_away(Vec3::new(0.0, 0.0, 2.0)),
                trigger: 0.0,
                scroll: 1.0,
            },
        );
        assert!(events.is_empty());
        assert!(laser.hover().is_none());

        let events = laser.update(
            &mut panel,
            Pose::IDENTITY,
            &screen,
            &LaserInput {
                aim: Pose::from_translation(Vec3::new(0.4, 0.225, 2.0)),
                trigger: 0.0,
                scroll: f32::NAN,
            },
        );
        assert_eq!(events, vec![PointerEvent::Move { x: 300.0, y: 56.25 }]);
    }

    #[test]
    fn pointer_event_helpers_expose_move_position() {
        assert_eq!(
            PointerEvent::move_to(Vec2::new(3.0, 4.0)).position(),
            Some(Vec2::new(3.0, 4.0))
        );
        assert_eq!(PointerEvent::Down.position(), None);
        assert_eq!(PointerEvent::Up.position(), None);
        assert_eq!(PointerEvent::Scroll { delta: 1.0 }.position(), None);
    }
}
