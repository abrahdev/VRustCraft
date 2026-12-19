//! Pure virtual VR keyboard: QWERTY layout, panel/quad hit-testing, key
//! repetition and pointer-event synchronization.
//!
//! The keyboard covers the panel's UV `0..=1` area (so it can be drawn on a
//! [`UiPanel`] quad layer) and maps [`PointerEvent`]s emitted by
//! [`crate::laser::LaserPointer`] onto key presses, releases, auto-repeat and
//! text. Shift is sticky/one-shot on the single pointer (tap once for the next
//! key, tap twice to cancel), Caps Lock toggles, and external Shift/Ctrl/Alt
//! modifiers from [`PointerEvent::ModifiersChanged`] are carried into emitted
//! [`VirtualKeyEvent`]s.
//!
//! The integration layer maps [`VirtualKey`] / [`VirtualKeyEvent`] to
//! `WindowEvent::KeyboardInput` (and text/IME input) and replays it through
//! `Game::handle_window_event(..., InputOrigin::Agent)`.

use std::time::{Duration, Instant};

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::laser::{PointerButton, PointerEvent, PointerModifiers};
use crate::panel::{PanelHit, PanelSpace, StarlingScreen, UiPanel, is_valid_pose};

/// Default delay before a held key starts repeating.
pub const DEFAULT_REPEAT_DELAY: Duration = Duration::from_millis(500);
/// Default interval between repeated key presses.
pub const DEFAULT_REPEAT_INTERVAL: Duration = Duration::from_millis(150);

/// Maximum auto-repeat events produced by one update call (a long pause
/// between updates must not allocate an unbounded event list).
const MAX_REPEAT_EVENTS_PER_UPDATE: usize = 64;
const MARGIN_U: f32 = 0.02;
const MARGIN_V: f32 = 0.03;
const GAP_U: f32 = 0.005;
const GAP_V: f32 = 0.02;
const ROW_COUNT: usize = 5;

/// A key on the virtual keyboard.
///
/// Character keys carry their unshifted US-QWERTY character (`'a'..='z'`,
/// `'0'..='9'`, or punctuation such as `'-'`, `';'`, `'/'`); Shift derives the
/// uppercase letter or shifted symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VirtualKey {
    Character(char),
    ShiftLeft,
    ShiftRight,
    CapsLock,
    Tab,
    Escape,
    Backspace,
    Enter,
    Space,
    ArrowLeft,
    ArrowUp,
    ArrowDown,
    ArrowRight,
}

impl VirtualKey {
    /// The unshifted character of a character key.
    pub const fn character(self) -> Option<char> {
        match self {
            Self::Character(c) => Some(c),
            _ => None,
        }
    }

    /// Whether this key is a modifier (`Shift` or `Caps Lock`).
    pub const fn is_modifier(self) -> bool {
        matches!(self, Self::ShiftLeft | Self::ShiftRight | Self::CapsLock)
    }

    /// Whether holding the key repeats it (characters, Space, Backspace,
    /// Enter and arrows repeat; Shift, Caps Lock, Tab and Escape do not).
    pub const fn repeats(self) -> bool {
        matches!(
            self,
            Self::Character(_)
                | Self::Space
                | Self::Backspace
                | Self::Enter
                | Self::ArrowLeft
                | Self::ArrowUp
                | Self::ArrowDown
                | Self::ArrowRight
        )
    }

    /// The character produced when Shift is active (uppercase letters and US
    /// shifted symbols), or the same character for keys Shift does not alter.
    pub fn shifted_character(self) -> Option<char> {
        match self {
            Self::Character(c) => Some(shifted_char(c).unwrap_or(c)),
            Self::Space => Some(' '),
            _ => None,
        }
    }

    /// Text produced by pressing this key with `modifiers` active.
    ///
    /// Letters follow `Shift XOR Caps Lock`; digits and punctuation follow
    /// Shift only; Space produces `' '`; control and modifier keys produce
    /// none.
    pub fn text(self, modifiers: KeyModifiers) -> Option<char> {
        match self {
            Self::Character(c) if c.is_ascii_lowercase() => {
                let upper = modifiers.shift ^ modifiers.caps_lock;
                Some(if upper { c.to_ascii_uppercase() } else { c })
            }
            Self::Character(_) => {
                if modifiers.shift {
                    self.shifted_character()
                } else {
                    self.character()
                }
            }
            Self::Space => Some(' '),
            _ => None,
        }
    }
}

fn shifted_char(c: char) -> Option<char> {
    Some(match c {
        'a'..='z' => c.to_ascii_uppercase(),
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '`' => '~',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        ' ' => ' ',
        _ => return None,
    })
}

/// Keyboard modifiers reported on a [`VirtualKeyEvent`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub caps_lock: bool,
}

impl KeyModifiers {
    pub const NONE: Self = Self {
        shift: false,
        ctrl: false,
        alt: false,
        caps_lock: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ctrl: false,
        alt: false,
        caps_lock: false,
    };
    pub const CAPS_LOCK: Self = Self {
        shift: false,
        ctrl: false,
        alt: false,
        caps_lock: true,
    };

    pub const fn is_empty(self) -> bool {
        !self.shift && !self.ctrl && !self.alt && !self.caps_lock
    }
}

impl From<PointerModifiers> for KeyModifiers {
    fn from(pointer: PointerModifiers) -> Self {
        Self {
            shift: pointer.shift,
            ctrl: pointer.ctrl,
            alt: pointer.alt,
            caps_lock: false,
        }
    }
}

/// Normalized panel-UV rectangle occupied by one key (top-left origin).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyRect {
    pub u_min: f32,
    pub v_min: f32,
    pub u_max: f32,
    pub v_max: f32,
}

impl KeyRect {
    pub const fn new(u_min: f32, v_min: f32, u_max: f32, v_max: f32) -> Self {
        Self {
            u_min,
            v_min,
            u_max,
            v_max,
        }
    }

    /// Whether `uv` lies inside the rectangle (bounds inclusive; non-finite
    /// points never hit).
    pub fn contains_uv(self, uv: Vec2) -> bool {
        uv.is_finite()
            && uv.x >= self.u_min
            && uv.x <= self.u_max
            && uv.y >= self.v_min
            && uv.y <= self.v_max
    }

    /// Center of the key in panel UV coordinates.
    pub fn center_uv(self) -> Vec2 {
        Vec2::new(
            (self.u_min + self.u_max) * 0.5,
            (self.v_min + self.v_max) * 0.5,
        )
    }
}

/// One key cap and its rectangle in normalized panel UV coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyCap {
    pub key: VirtualKey,
    pub rect: KeyRect,
}

/// A keyboard layout in normalized panel UV coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyboardLayout {
    keys: Vec<KeyCap>,
}

impl Default for KeyboardLayout {
    fn default() -> Self {
        Self::qwerty()
    }
}

impl KeyboardLayout {
    /// Builds the default QWERTY layout with a number/symbol row, punctuation,
    /// Shift, Caps Lock, Tab, Escape, Backspace, Enter, Space and arrow keys.
    pub fn qwerty() -> Self {
        let rows: [Vec<(VirtualKey, f32)>; ROW_COUNT] = [
            {
                let mut row = vec![(VirtualKey::Escape, 1.3), (VirtualKey::Character('`'), 1.0)];
                for c in "1234567890".chars() {
                    row.push((VirtualKey::Character(c), 1.0));
                }
                row.push((VirtualKey::Character('-'), 1.0));
                row.push((VirtualKey::Character('='), 1.0));
                row.push((VirtualKey::Backspace, 1.55));
                row
            },
            {
                let mut row = vec![(VirtualKey::Tab, 1.5)];
                for c in "qwertyuiop".chars() {
                    row.push((VirtualKey::Character(c), 1.0));
                }
                row.push((VirtualKey::Character('['), 1.0));
                row.push((VirtualKey::Character(']'), 1.0));
                row.push((VirtualKey::Character('\\'), 1.25));
                row
            },
            {
                let mut row = vec![(VirtualKey::CapsLock, 1.8)];
                for c in "asdfghjkl".chars() {
                    row.push((VirtualKey::Character(c), 1.0));
                }
                row.push((VirtualKey::Character(';'), 1.0));
                row.push((VirtualKey::Character('\''), 1.0));
                row.push((VirtualKey::Enter, 2.0));
                row
            },
            {
                let mut row = vec![(VirtualKey::ShiftLeft, 2.2)];
                for c in "zxcvbnm".chars() {
                    row.push((VirtualKey::Character(c), 1.0));
                }
                row.push((VirtualKey::Character(','), 1.0));
                row.push((VirtualKey::Character('.'), 1.0));
                row.push((VirtualKey::Character('/'), 1.0));
                row.push((VirtualKey::ShiftRight, 2.2));
                row
            },
            vec![
                (VirtualKey::Space, 8.0),
                (VirtualKey::ArrowLeft, 1.0),
                (VirtualKey::ArrowUp, 1.0),
                (VirtualKey::ArrowDown, 1.0),
                (VirtualKey::ArrowRight, 1.0),
            ],
        ];

        let row_height =
            (1.0 - 2.0 * MARGIN_V - (ROW_COUNT as f32 - 1.0) * GAP_V) / ROW_COUNT as f32;
        let mut keys = Vec::with_capacity(rows.iter().map(Vec::len).sum());
        for (row_index, row) in rows.iter().enumerate() {
            let v_min = MARGIN_V + row_index as f32 * (row_height + GAP_V);
            let v_max = v_min + row_height;
            let total_weight: f32 = row.iter().map(|(_, weight)| *weight).sum();
            let total_gaps = GAP_U * row.len().saturating_sub(1) as f32;
            let usable_width = 1.0 - 2.0 * MARGIN_U - total_gaps;
            let mut u = MARGIN_U;
            for (index, (key, weight)) in row.iter().enumerate() {
                let width = usable_width * *weight / total_weight;
                let u_max = if index + 1 == row.len() {
                    1.0 - MARGIN_U
                } else {
                    u + width
                };
                keys.push(KeyCap {
                    key: *key,
                    rect: KeyRect::new(u, v_min, u_max, v_max),
                });
                u = u_max + GAP_U;
            }
        }
        Self { keys }
    }

    /// Builds a custom layout from key caps (for example a compact layout).
    pub fn from_keys(keys: Vec<KeyCap>) -> Self {
        Self { keys }
    }

    /// Keys in layout order.
    pub fn keys(&self) -> &[KeyCap] {
        &self.keys
    }

    /// Rectangle of `key`, if the layout contains it.
    pub fn key_bounds(&self, key: VirtualKey) -> Option<KeyRect> {
        self.keys
            .iter()
            .find(|cap| cap.key == key)
            .map(|cap| cap.rect)
    }

    /// Hits the key covering normalized panel UV coordinates.
    pub fn hit_test_uv(&self, uv: Vec2) -> Option<VirtualKey> {
        if !uv.is_finite() {
            return None;
        }
        self.keys
            .iter()
            .find(|cap| cap.rect.contains_uv(uv))
            .map(|cap| cap.key)
    }

    /// Hits a key from Starling GUI screen coordinates through a panel.
    pub fn hit_test_screen(
        &self,
        panel: &UiPanel,
        screen: &StarlingScreen,
        screen_point: Vec2,
    ) -> Option<VirtualKey> {
        if !screen_point.is_finite() || !panel_is_usable(panel) || !screen_is_usable(screen) {
            return None;
        }
        self.hit_test_uv(panel.screen_to_uv(screen_point, screen))
    }

    /// Hits a key from a laser [`PanelHit`] (using its UV coordinates).
    pub fn hit_test_hit(&self, hit: &PanelHit) -> Option<VirtualKey> {
        self.hit_test_uv(hit.uv)
    }
}

/// Auto-repeat timings for [`VirtualKeyboard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardConfig {
    /// Delay after the initial press before the first repeat.
    pub repeat_delay: Duration,
    /// Interval between repeats after [`KeyboardConfig::repeat_delay`].
    pub repeat_interval: Duration,
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self {
            repeat_delay: DEFAULT_REPEAT_DELAY,
            repeat_interval: DEFAULT_REPEAT_INTERVAL,
        }
    }
}

impl KeyboardConfig {
    pub fn validate(&self) -> Result<(), KeyboardConfigError> {
        if self.repeat_interval.is_zero() {
            return Err(KeyboardConfigError::ZeroRepeatInterval);
        }
        Ok(())
    }
}

/// Errors validating a [`KeyboardConfig`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum KeyboardConfigError {
    #[error("keyboard repeat_interval must be greater than zero")]
    ZeroRepeatInterval,
}

/// Pressed/released state of a keyboard event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyState {
    Pressed,
    Released,
}

/// A synthetic keyboard event produced by the virtual keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualKeyEvent {
    pub key: VirtualKey,
    pub state: KeyState,
    /// True for auto-repeat presses; never set on releases.
    pub repeat: bool,
    pub modifiers: KeyModifiers,
    /// Character produced by this event: `Some` on presses of character keys
    /// and Space, `None` on releases and modifier/control keys.
    pub text: Option<char>,
}

#[derive(Clone, Copy, Debug)]
struct ActiveKey {
    key: VirtualKey,
    next_repeat: Option<Instant>,
}

/// Virtual keyboard state: hovered/active key, sticky Shift, Caps Lock,
/// external pointer modifiers and auto-repeat.
#[derive(Clone, Debug)]
pub struct VirtualKeyboard {
    layout: KeyboardLayout,
    config: KeyboardConfig,
    pointer_screen: Option<Vec2>,
    hovered: Option<VirtualKey>,
    active: Option<ActiveKey>,
    shift_left: bool,
    shift_right: bool,
    shift_latched: bool,
    caps_lock: bool,
    external: PointerModifiers,
}

impl Default for VirtualKeyboard {
    fn default() -> Self {
        Self::new(KeyboardLayout::qwerty(), KeyboardConfig::default())
            .expect("default keyboard config is valid")
    }
}

impl VirtualKeyboard {
    /// Creates a keyboard after validating `config`.
    pub fn new(
        layout: KeyboardLayout,
        config: KeyboardConfig,
    ) -> Result<Self, KeyboardConfigError> {
        config.validate()?;
        Ok(Self {
            layout,
            config,
            pointer_screen: None,
            hovered: None,
            active: None,
            shift_left: false,
            shift_right: false,
            shift_latched: false,
            caps_lock: false,
            external: PointerModifiers::NONE,
        })
    }

    pub fn layout(&self) -> &KeyboardLayout {
        &self.layout
    }

    pub fn config(&self) -> &KeyboardConfig {
        &self.config
    }

    /// Key currently under the pointer, for hover highlighting.
    pub fn hovered_key(&self) -> Option<VirtualKey> {
        self.hovered
    }

    /// Key currently held down by the pointer, if any.
    pub fn pressed_key(&self) -> Option<VirtualKey> {
        self.active.map(|active| active.key)
    }

    /// Whether Caps Lock is active.
    pub fn is_caps_lock(&self) -> bool {
        self.caps_lock
    }

    /// Effective modifiers currently reported on events.
    pub fn modifiers(&self) -> KeyModifiers {
        KeyModifiers {
            shift: self.shift_left || self.shift_right || self.shift_latched || self.external.shift,
            ctrl: self.external.ctrl,
            alt: self.external.alt,
            caps_lock: self.caps_lock,
        }
    }

    /// Advances key auto-repeat to `now` and returns any repeat events.
    pub fn update(&mut self, now: Instant) -> Vec<VirtualKeyEvent> {
        let mut events = Vec::new();
        let Some(mut active) = self.active else {
            return events;
        };
        if !active.key.repeats() {
            return events;
        }
        let Some(mut due) = active.next_repeat else {
            return events;
        };
        let interval = self.config.repeat_interval;
        let mut emitted = 0usize;
        while now >= due && emitted < MAX_REPEAT_EVENTS_PER_UPDATE {
            let modifiers = self.modifiers();
            events.push(VirtualKeyEvent {
                key: active.key,
                state: KeyState::Pressed,
                repeat: true,
                modifiers,
                text: active.key.text(modifiers),
            });
            emitted += 1;
            due = due.checked_add(interval).unwrap_or(now);
        }
        if now >= due {
            // The repeat cap was hit after a long pause: skip stale repeats.
            due = now.checked_add(interval).unwrap_or(now);
        }
        active.next_repeat = Some(due);
        self.active = Some(active);
        events
    }

    /// Processes laser pointer events for one frame at `now`, returning
    /// keyboard events in order.
    ///
    /// Only the primary button presses/releases keys; secondary, middle and
    /// wheel events are ignored by the keyboard. [`PointerEvent::Move`] and
    /// primary button edges are hit-tested against the layout through the
    /// panel and Starling GUI screen coordinates, so a smoothed laser cursor
    /// highlights and presses the actual key under it.
    ///
    /// Pointer events are applied before auto-repeat advances: an `Up` in this
    /// frame releases the key without emitting repeats first, and key repeat
    /// never runs unless a key is actually held down. Leaving the panel/layout
    /// clears the hover; when the laser loses the panel entirely, call
    /// [`VirtualKeyboard::pointer_lost`].
    pub fn process_pointer(
        &mut self,
        events: &[PointerEvent],
        panel: &UiPanel,
        screen: &StarlingScreen,
        now: Instant,
    ) -> Vec<VirtualKeyEvent> {
        if !panel_is_usable(panel) || !screen_is_usable(screen) {
            return self.pointer_lost();
        }
        let mut out = Vec::new();
        for event in events {
            match *event {
                PointerEvent::Move { x, y } => {
                    let point = Vec2::new(x, y);
                    self.pointer_screen = point.is_finite().then_some(point);
                    self.hovered = self
                        .pointer_screen
                        .and_then(|point| self.layout.hit_test_screen(panel, screen, point));
                }
                PointerEvent::Down {
                    button: PointerButton::Primary,
                } => {
                    let hovered = self
                        .pointer_screen
                        .and_then(|point| self.layout.hit_test_screen(panel, screen, point));
                    self.hovered = hovered;
                    if self.active.is_none()
                        && let Some(key) = hovered
                    {
                        self.press_key(key, now, &mut out);
                    }
                }
                PointerEvent::Up {
                    button: PointerButton::Primary,
                } => self.release_active(&mut out),
                PointerEvent::ModifiersChanged(modifiers) => {
                    self.external = modifiers;
                }
                PointerEvent::Down { .. }
                | PointerEvent::Up { .. }
                | PointerEvent::Scroll { .. } => {}
            }
        }
        out.extend(self.update(now));
        out
    }

    /// Clears hover/pointer tracking when the laser leaves the panel or the
    /// panel is hidden. A key still held by the pointer is released and its
    /// `Released` event returned.
    pub fn pointer_lost(&mut self) -> Vec<VirtualKeyEvent> {
        let mut events = Vec::new();
        self.release_active(&mut events);
        self.pointer_screen = None;
        self.hovered = None;
        events
    }

    /// Releases the active key (if any), clears hover and modifiers, and
    /// returns the matching release event.
    pub fn cancel(&mut self) -> Vec<VirtualKeyEvent> {
        let mut events = Vec::new();
        if self.active.is_some() {
            let modifiers = self.modifiers();
            if let Some(active) = self.active.take() {
                events.push(VirtualKeyEvent {
                    key: active.key,
                    state: KeyState::Released,
                    repeat: false,
                    modifiers,
                    text: None,
                });
            }
        }
        self.pointer_screen = None;
        self.hovered = None;
        self.shift_left = false;
        self.shift_right = false;
        self.shift_latched = false;
        self.caps_lock = false;
        self.external = PointerModifiers::NONE;
        events
    }

    fn press_key(&mut self, key: VirtualKey, now: Instant, out: &mut Vec<VirtualKeyEvent>) {
        match key {
            VirtualKey::ShiftLeft => {
                self.shift_left = true;
                self.shift_latched = !self.shift_latched;
            }
            VirtualKey::ShiftRight => {
                self.shift_right = true;
                self.shift_latched = !self.shift_latched;
            }
            VirtualKey::CapsLock => self.caps_lock = !self.caps_lock,
            _ => {}
        }
        let modifiers = self.modifiers();
        let text = if key.is_modifier() {
            None
        } else {
            key.text(modifiers)
        };
        out.push(VirtualKeyEvent {
            key,
            state: KeyState::Pressed,
            repeat: false,
            modifiers,
            text,
        });
        if !key.is_modifier() {
            self.shift_latched = false;
        }
        let next_repeat = if key.repeats() {
            now.checked_add(self.config.repeat_delay)
        } else {
            None
        };
        self.active = Some(ActiveKey { key, next_repeat });
    }

    fn release_active(&mut self, out: &mut Vec<VirtualKeyEvent>) {
        let Some(active) = self.active.take() else {
            return;
        };
        match active.key {
            VirtualKey::ShiftLeft => self.shift_left = false,
            VirtualKey::ShiftRight => self.shift_right = false,
            _ => {}
        }
        let modifiers = self.modifiers();
        out.push(VirtualKeyEvent {
            key: active.key,
            state: KeyState::Released,
            repeat: false,
            modifiers,
            text: None,
        });
    }
}

fn screen_is_usable(screen: &StarlingScreen) -> bool {
    screen.gui_size.is_finite()
        && screen.gui_size.x > 0.0
        && screen.gui_size.y > 0.0
        && screen.gui_scale.is_finite()
        && screen.gui_scale > 0.0
        && screen.origin.is_finite()
}

fn panel_is_usable(panel: &UiPanel) -> bool {
    let pose_valid = match panel.space {
        PanelSpace::World(pose) => is_valid_pose(pose),
        PanelSpace::HeadLocked { offset_from_head } => is_valid_pose(offset_from_head),
    };
    panel.width_m.is_finite()
        && panel.width_m > 0.0
        && panel.height_m.is_finite()
        && panel.height_m > 0.0
        && panel.pixel_width > 0
        && panel.pixel_height > 0
        && pose_valid
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::laser::{LaserConfig, LaserInput, LaserPointer};
    use crate::panel::Pose;

    fn panel() -> UiPanel {
        UiPanel::world(1.6, 0.9, 1600, 900, Pose::IDENTITY).unwrap()
    }

    fn screen() -> StarlingScreen {
        StarlingScreen::new([1600, 900], 4.0, [0.0, 0.0])
    }

    fn keyboard() -> VirtualKeyboard {
        VirtualKeyboard::default()
    }

    fn key_screen_point(layout: &KeyboardLayout, screen: &StarlingScreen, key: VirtualKey) -> Vec2 {
        let uv = layout
            .key_bounds(key)
            .unwrap_or_else(|| panic!("layout must contain {key:?}"))
            .center_uv();
        screen.uv_to_gui(uv)
    }

    fn aim_for_uv(panel: &UiPanel, uv: Vec2) -> Pose {
        let x = (uv.x - 0.5) * panel.width_m;
        let y = (0.5 - uv.y) * panel.height_m;
        Pose::from_translation(Vec3::new(x, y, 2.0))
    }

    fn press(
        keyboard: &mut VirtualKeyboard,
        panel: &UiPanel,
        screen: &StarlingScreen,
        key: VirtualKey,
        now: Instant,
    ) -> Vec<VirtualKeyEvent> {
        let layout = keyboard.layout().clone();
        let point = key_screen_point(&layout, screen, key);
        let move_event = PointerEvent::Move {
            x: point.x,
            y: point.y,
        };
        let mut out = keyboard.process_pointer(&[move_event], panel, screen, now);
        assert!(out.is_empty());
        out = keyboard.process_pointer(
            &[PointerEvent::Down {
                button: PointerButton::Primary,
            }],
            panel,
            screen,
            now,
        );
        out
    }

    fn release(
        keyboard: &mut VirtualKeyboard,
        panel: &UiPanel,
        screen: &StarlingScreen,
        now: Instant,
    ) -> Vec<VirtualKeyEvent> {
        keyboard.process_pointer(
            &[PointerEvent::Up {
                button: PointerButton::Primary,
            }],
            panel,
            screen,
            now,
        )
    }

    fn tap(
        keyboard: &mut VirtualKeyboard,
        panel: &UiPanel,
        screen: &StarlingScreen,
        key: VirtualKey,
        now: Instant,
    ) -> Vec<VirtualKeyEvent> {
        let mut events = press(keyboard, panel, screen, key, now);
        events.extend(release(keyboard, panel, screen, now));
        events
    }

    #[test]
    fn qwerty_layout_contains_required_keys_without_overlap() {
        let layout = KeyboardLayout::qwerty();
        let mut required = Vec::new();
        for c in "abcdefghijklmnopqrstuvwxyz0123456789`-=[]\\;',./".chars() {
            required.push(VirtualKey::Character(c));
        }
        required.extend([
            VirtualKey::ShiftLeft,
            VirtualKey::ShiftRight,
            VirtualKey::CapsLock,
            VirtualKey::Tab,
            VirtualKey::Escape,
            VirtualKey::Backspace,
            VirtualKey::Enter,
            VirtualKey::Space,
            VirtualKey::ArrowLeft,
            VirtualKey::ArrowUp,
            VirtualKey::ArrowDown,
            VirtualKey::ArrowRight,
        ]);
        for key in &required {
            let bounds = layout.key_bounds(*key).unwrap_or_else(|| {
                panic!("missing required key {key:?}");
            });
            assert!(
                bounds.u_min >= 0.0
                    && bounds.v_min >= 0.0
                    && bounds.u_max <= 1.0
                    && bounds.v_max <= 1.0
                    && bounds.u_min < bounds.u_max
                    && bounds.v_min < bounds.v_max,
                "invalid bounds for {key:?}: {bounds:?}"
            );
            assert_eq!(layout.hit_test_uv(bounds.center_uv()), Some(*key));
        }
        let unique: std::collections::HashSet<_> =
            layout.keys().iter().map(|cap| cap.key).collect();
        assert_eq!(unique.len(), layout.keys().len(), "duplicate keys");
        for (i, a) in layout.keys().iter().enumerate() {
            for b in &layout.keys()[i + 1..] {
                let disjoint = a.rect.u_max <= b.rect.u_min
                    || b.rect.u_max <= a.rect.u_min
                    || a.rect.v_max <= b.rect.v_min
                    || b.rect.v_max <= a.rect.v_min;
                assert!(
                    disjoint,
                    "keys overlap: {:?} {:?} and {:?} {:?}",
                    a.key, a.rect, b.key, b.rect
                );
            }
        }
    }

    #[test]
    fn layout_hit_test_maps_screen_panel_and_laser_hits() {
        let mut panel = panel();
        let screen = screen();
        let layout = KeyboardLayout::qwerty();
        let key = VirtualKey::Character('a');
        let bounds = layout.key_bounds(key).unwrap();
        let uv = bounds.center_uv();

        let gui = screen.uv_to_gui(uv);
        assert_eq!(layout.hit_test_screen(&panel, &screen, gui), Some(key));
        // Through window pixels too (inverse of GUI mapping).
        let window = screen.gui_to_window(gui);
        let back_to_gui = screen.window_to_gui(window);
        assert_eq!(
            layout.hit_test_screen(&panel, &screen, back_to_gui),
            Some(key)
        );

        let shore = StarlingScreen::new([1600, 900], 4.0, [8.0, 4.0]);
        let offset_gui = shore.uv_to_gui(uv);
        assert_eq!(
            layout.hit_test_screen(&panel, &shore, offset_gui),
            Some(key),
            "non-zero interface origin must round-trip through uv_to_gui/gui_to_uv"
        );

        let aim = aim_for_uv(&panel, uv);
        let hit = panel
            .hit_test(
                Pose::IDENTITY,
                aim.position,
                aim.forward(),
                crate::panel::HitTestParams::default(),
            )
            .unwrap();
        assert_eq!(layout.hit_test_hit(&hit), Some(key));
    }

    #[test]
    fn layout_edges_gaps_and_outside_points_miss() {
        let layout = KeyboardLayout::qwerty();
        let q = layout.key_bounds(VirtualKey::Character('q')).unwrap();
        let w = layout.key_bounds(VirtualKey::Character('w')).unwrap();
        assert_eq!(
            layout.hit_test_uv(Vec2::new(q.u_max, q.center_uv().y)),
            Some(VirtualKey::Character('q'))
        );
        assert_eq!(
            layout.hit_test_uv(Vec2::new(q.u_min, q.v_min)),
            Some(VirtualKey::Character('q'))
        );
        let gap_point = Vec2::new((q.u_max + w.u_min) * 0.5, q.center_uv().y);
        assert!(
            gap_point.x > q.u_max && gap_point.x < w.u_min,
            "expected a gap between q and w"
        );
        assert_eq!(layout.hit_test_uv(gap_point), None);

        for uv in [
            Vec2::new(-0.01, 0.5),
            Vec2::new(1.01, 0.5),
            Vec2::new(0.5, -0.01),
            Vec2::new(0.5, 1.01),
            Vec2::new(f32::NAN, 0.5),
            Vec2::new(0.5, f32::INFINITY),
        ] {
            assert_eq!(layout.hit_test_uv(uv), None, "uv {uv:?}");
        }
        let panel = panel();
        let screen = screen();
        assert_eq!(
            layout.hit_test_screen(&panel, &screen, Vec2::new(-5.0, 10.0)),
            None
        );
        assert_eq!(
            layout.hit_test_screen(&panel, &screen, Vec2::new(f32::NAN, 10.0)),
            None
        );
    }

    #[test]
    fn key_text_handles_shift_caps_and_basic_symbols() {
        for c in 'a'..='z' {
            let key = VirtualKey::Character(c);
            assert_eq!(key.text(KeyModifiers::NONE), Some(c));
            assert_eq!(key.text(KeyModifiers::SHIFT), Some(c.to_ascii_uppercase()));
            assert_eq!(
                key.text(KeyModifiers::CAPS_LOCK),
                Some(c.to_ascii_uppercase())
            );
            assert_eq!(
                key.text(KeyModifiers {
                    shift: true,
                    caps_lock: true,
                    ..KeyModifiers::NONE
                }),
                Some(c)
            );
        }
        let symbols = [
            ('1', '!'),
            ('2', '@'),
            ('3', '#'),
            ('4', '$'),
            ('5', '%'),
            ('6', '^'),
            ('7', '&'),
            ('8', '*'),
            ('9', '('),
            ('0', ')'),
            ('`', '~'),
            ('-', '_'),
            ('=', '+'),
            ('[', '{'),
            (']', '}'),
            ('\\', '|'),
            (';', ':'),
            ('\'', '"'),
            (',', '<'),
            ('.', '>'),
            ('/', '?'),
        ];
        for (unshifted, shifted) in symbols {
            let key = VirtualKey::Character(unshifted);
            assert_eq!(key.text(KeyModifiers::NONE), Some(unshifted));
            assert_eq!(key.text(KeyModifiers::SHIFT), Some(shifted));
            assert_eq!(
                key.text(KeyModifiers::CAPS_LOCK),
                Some(unshifted),
                "Caps Lock must not alter digits or symbols"
            );
            assert_eq!(key.shifted_character(), Some(shifted));
            assert_eq!(key.character(), Some(unshifted));
        }
        assert_eq!(VirtualKey::Space.text(KeyModifiers::NONE), Some(' '));
        assert_eq!(VirtualKey::Enter.text(KeyModifiers::SHIFT), None);
        assert_eq!(VirtualKey::Backspace.text(KeyModifiers::SHIFT), None);
        assert_eq!(VirtualKey::ArrowLeft.text(KeyModifiers::NONE), None);
        assert_eq!(VirtualKey::ShiftLeft.text(KeyModifiers::SHIFT), None);
        assert!(VirtualKey::ShiftLeft.is_modifier());
        assert!(VirtualKey::CapsLock.is_modifier());
        assert!(!VirtualKey::Character('a').is_modifier());
        assert!(VirtualKey::Backspace.repeats());
        assert!(VirtualKey::Enter.repeats());
        assert!(VirtualKey::Space.repeats());
        assert!(VirtualKey::ArrowRight.repeats());
        assert!(!VirtualKey::Escape.repeats());
        assert!(!VirtualKey::Tab.repeats());
        assert!(!VirtualKey::ShiftLeft.repeats());
        assert!(!VirtualKey::CapsLock.repeats());
    }

    #[test]
    fn pointer_press_release_hover_and_ignored_buttons_sync_with_events() {
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let now = Instant::now();
        let layout = kb.layout().clone();
        let a_point = key_screen_point(&layout, &screen, VirtualKey::Character('a'));

        // Move over a key highlights it without emitting events.
        let events = kb.process_pointer(
            &[PointerEvent::Move {
                x: a_point.x,
                y: a_point.y,
            }],
            &panel,
            &screen,
            now,
        );
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), Some(VirtualKey::Character('a')));
        assert_eq!(kb.pressed_key(), None);

        // Secondary/middle buttons and scroll are ignored.
        let events = kb.process_pointer(
            &[
                PointerEvent::Down {
                    button: PointerButton::Secondary,
                },
                PointerEvent::Down {
                    button: PointerButton::Middle,
                },
                PointerEvent::Scroll { delta: 1.0 },
            ],
            &panel,
            &screen,
            now,
        );
        assert!(events.is_empty());
        assert_eq!(kb.pressed_key(), None);

        // Primary press emits Pressed with text, then release emits Released.
        let events = kb.process_pointer(
            &[PointerEvent::Down {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            now,
        );
        assert_eq!(
            events,
            vec![VirtualKeyEvent {
                key: VirtualKey::Character('a'),
                state: KeyState::Pressed,
                repeat: false,
                modifiers: KeyModifiers::NONE,
                text: Some('a'),
            }]
        );
        assert_eq!(kb.pressed_key(), Some(VirtualKey::Character('a')));
        let events = kb.process_pointer(
            &[PointerEvent::Up {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            now,
        );
        assert_eq!(
            events,
            vec![VirtualKeyEvent {
                key: VirtualKey::Character('a'),
                state: KeyState::Released,
                repeat: false,
                modifiers: KeyModifiers::NONE,
                text: None,
            }]
        );
        assert_eq!(kb.pressed_key(), None);

        // Pressing on empty space or outside the panel does not click.
        let gap = Vec2::new(
            (layout.key_bounds(VirtualKey::Character('q')).unwrap().u_max
                + layout.key_bounds(VirtualKey::Character('w')).unwrap().u_min)
                * 0.5,
            layout
                .key_bounds(VirtualKey::Character('q'))
                .unwrap()
                .center_uv()
                .y,
        );
        let gap_screen = screen.uv_to_gui(gap);
        let events = kb.process_pointer(
            &[
                PointerEvent::Move {
                    x: gap_screen.x,
                    y: gap_screen.y,
                },
                PointerEvent::Down {
                    button: PointerButton::Primary,
                },
            ],
            &panel,
            &screen,
            now,
        );
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), None);

        let events = kb.process_pointer(
            &[
                PointerEvent::Move { x: -10.0, y: -10.0 },
                PointerEvent::Down {
                    button: PointerButton::Primary,
                },
            ],
            &panel,
            &screen,
            now,
        );
        assert!(events.is_empty());

        // Moving off a key while pressed updates hover but keeps the press
        // until release, which releases the original key.
        let mut pressed = press(&mut kb, &panel, &screen, VirtualKey::Character('a'), now);
        assert_eq!(pressed.len(), 1);
        pressed.clear();
        let b_point = key_screen_point(&layout, &screen, VirtualKey::Character('b'));
        let events = kb.process_pointer(
            &[PointerEvent::Move {
                x: b_point.x,
                y: b_point.y,
            }],
            &panel,
            &screen,
            now,
        );
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), Some(VirtualKey::Character('b')));
        assert_eq!(kb.pressed_key(), Some(VirtualKey::Character('a')));
        let released = release(&mut kb, &panel, &screen, now);
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].key, VirtualKey::Character('a'));
        assert_eq!(released[0].state, KeyState::Released);
    }

    #[test]
    fn repeat_uses_default_delay_and_interval_and_catches_up() {
        assert_eq!(DEFAULT_REPEAT_DELAY, Duration::from_millis(500));
        assert_eq!(DEFAULT_REPEAT_INTERVAL, Duration::from_millis(150));
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let t0 = Instant::now();
        let layout = kb.layout().clone();
        let point = key_screen_point(&layout, &screen, VirtualKey::Character('a'));
        kb.process_pointer(
            &[PointerEvent::Move {
                x: point.x,
                y: point.y,
            }],
            &panel,
            &screen,
            t0,
        );
        let pressed = kb.process_pointer(
            &[PointerEvent::Down {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(pressed.len(), 1);
        assert!(!pressed[0].repeat);

        assert!(kb.update(t0 + Duration::from_millis(499)).is_empty());
        let repeats = kb.update(t0 + Duration::from_millis(500));
        assert_eq!(repeats.len(), 1);
        assert!(repeats[0].repeat);
        assert_eq!(repeats[0].state, KeyState::Pressed);
        assert_eq!(repeats[0].text, Some('a'));

        assert!(kb.update(t0 + Duration::from_millis(649)).is_empty());
        assert_eq!(kb.update(t0 + Duration::from_millis(650)).len(), 1);
        assert_eq!(kb.update(t0 + Duration::from_millis(800)).len(), 1);

        // A long pause catches up only up to the per-update cap and advances
        // the schedule instead of queueing stale repeats.
        let caught_up = kb.update(t0 + Duration::from_secs(100));
        assert!(caught_up.len() <= MAX_REPEAT_EVENTS_PER_UPDATE);
        assert!(!caught_up.is_empty());
        assert!(caught_up.iter().all(|event| event.repeat
            && event.key == VirtualKey::Character('a')
            && event.text == Some('a')));
        let next = kb.update(t0 + Duration::from_secs(100) + Duration::from_millis(10));
        assert!(next.is_empty(), "schedule was advanced after the burst");

        let now = t0 + Duration::from_secs(100) + Duration::from_millis(10);
        let released = kb.process_pointer(
            &[PointerEvent::Up {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            now,
        );
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].state, KeyState::Released);
        assert!(kb.update(t0 + Duration::from_secs(102)).is_empty());
    }

    #[test]
    fn custom_repeat_timings_and_non_repeating_keys() {
        let panel = panel();
        let screen = screen();
        let config = KeyboardConfig {
            repeat_delay: Duration::from_millis(100),
            repeat_interval: Duration::from_millis(40),
        };
        let mut kb = VirtualKeyboard::new(KeyboardLayout::qwerty(), config).unwrap();
        let t0 = Instant::now();
        let layout = kb.layout().clone();
        let point = key_screen_point(&layout, &screen, VirtualKey::Backspace);
        kb.process_pointer(
            &[PointerEvent::Move {
                x: point.x,
                y: point.y,
            }],
            &panel,
            &screen,
            t0,
        );
        let pressed = kb.process_pointer(
            &[PointerEvent::Down {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(pressed[0].key, VirtualKey::Backspace);
        assert_eq!(pressed[0].text, None);
        assert!(kb.update(t0 + Duration::from_millis(99)).is_empty());
        let repeat = kb.update(t0 + Duration::from_millis(100));
        assert_eq!(repeat.len(), 1);
        assert!(repeat[0].repeat);
        assert_eq!(repeat[0].text, None);
        assert!(kb.update(t0 + Duration::from_millis(139)).is_empty());
        assert_eq!(kb.update(t0 + Duration::from_millis(140)).len(), 1);
        kb.process_pointer(
            &[PointerEvent::Up {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            t0 + Duration::from_millis(150),
        );

        // Non-repeating keys never emit repeats.
        for key in [
            VirtualKey::ShiftLeft,
            VirtualKey::CapsLock,
            VirtualKey::Tab,
            VirtualKey::Escape,
        ] {
            let t = Instant::now();
            let _ = tap(&mut kb, &panel, &screen, key, t);
            assert!(
                kb.update(t + Duration::from_secs(2)).is_empty(),
                "{key:?} must not repeat"
            );
            kb.cancel();
        }
    }

    #[test]
    fn sticky_shift_and_caps_lock_modify_text_and_events() {
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let t0 = Instant::now();

        // Tapping Shift arms one-shot Shift; its own events carry shift.
        let events = tap(&mut kb, &panel, &screen, VirtualKey::ShiftLeft, t0);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].key, VirtualKey::ShiftLeft);
        assert_eq!(events[0].state, KeyState::Pressed);
        assert!(events[0].modifiers.shift);
        assert_eq!(events[0].text, None);
        assert_eq!(events[1].state, KeyState::Released);
        assert!(events[1].modifiers.shift, "one-shot shift stays armed");
        assert!(kb.modifiers().shift);

        let events = press(&mut kb, &panel, &screen, VirtualKey::Character('a'), t0);
        assert_eq!(events[0].text, Some('A'));
        assert!(events[0].modifiers.shift);
        release(&mut kb, &panel, &screen, t0);
        assert!(!kb.modifiers().shift, "one-shot consumed by the key");

        let events = tap(
            &mut kb,
            &panel,
            &screen,
            VirtualKey::Character('b'),
            t0 + Duration::from_millis(10),
        );
        assert_eq!(events[0].text, Some('b'));
        assert!(!events[0].modifiers.shift);

        // Shifted digit produces the US symbol; sticky shift consumed again.
        tap(&mut kb, &panel, &screen, VirtualKey::ShiftLeft, t0);
        let events = tap(&mut kb, &panel, &screen, VirtualKey::Character('1'), t0);
        assert_eq!(events[0].text, Some('!'));
        assert!(!kb.modifiers().shift);

        // Tapping Shift twice cancels it.
        tap(&mut kb, &panel, &screen, VirtualKey::ShiftLeft, t0);
        assert!(kb.modifiers().shift);
        tap(&mut kb, &panel, &screen, VirtualKey::ShiftLeft, t0);
        assert!(!kb.modifiers().shift);

        // Caps Lock toggles on press, survives release and combines with Shift
        // as uppercase = shift XOR caps.
        let events = tap(&mut kb, &panel, &screen, VirtualKey::CapsLock, t0);
        assert!(events[0].modifiers.caps_lock);
        assert!(kb.is_caps_lock());
        let events = tap(&mut kb, &panel, &screen, VirtualKey::Character('c'), t0);
        assert_eq!(events[0].text, Some('C'));
        tap(&mut kb, &panel, &screen, VirtualKey::ShiftLeft, t0);
        let events = tap(&mut kb, &panel, &screen, VirtualKey::Character('d'), t0);
        assert_eq!(
            events[0].text,
            Some('d'),
            "Shift with Caps Lock produces lowercase"
        );
        let events = tap(&mut kb, &panel, &screen, VirtualKey::Character('e'), t0);
        assert_eq!(events[0].text, Some('E'));
        tap(&mut kb, &panel, &screen, VirtualKey::CapsLock, t0);
        assert!(!kb.is_caps_lock());

        // External pointer modifiers propagate into events and text.
        kb.process_pointer(
            &[PointerEvent::ModifiersChanged(PointerModifiers::new(
                true, true, true,
            ))],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(
            kb.modifiers(),
            KeyModifiers {
                shift: true,
                ctrl: true,
                alt: true,
                caps_lock: false,
            }
        );
        let events = tap(&mut kb, &panel, &screen, VirtualKey::Character('f'), t0);
        assert_eq!(events[0].text, Some('F'));
        assert!(events[0].modifiers.ctrl && events[0].modifiers.alt);
        kb.cancel();
        assert_eq!(kb.modifiers(), KeyModifiers::NONE);
    }

    #[test]
    fn cancel_releases_active_key_and_clears_modifiers() {
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let t0 = Instant::now();
        let events = press(&mut kb, &panel, &screen, VirtualKey::Character('x'), t0);
        assert_eq!(events.len(), 1);
        let cancelled = kb.cancel();
        assert_eq!(cancelled.len(), 1);
        assert_eq!(cancelled[0].key, VirtualKey::Character('x'));
        assert_eq!(cancelled[0].state, KeyState::Released);
        assert_eq!(kb.pressed_key(), None);
        assert_eq!(kb.hovered_key(), None);
        assert!(kb.cancel().is_empty());
        assert!(kb.update(t0 + Duration::from_secs(1)).is_empty());
    }

    #[test]
    fn pointer_up_at_repeat_time_releases_without_repeats_and_no_phase_sticks() {
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let t0 = Instant::now();
        let pressed = press(&mut kb, &panel, &screen, VirtualKey::Character('a'), t0);
        assert_eq!(pressed.len(), 1);
        assert_eq!(kb.pressed_key(), Some(VirtualKey::Character('a')));

        // Long after the repeat delay, the Up event must release the key
        // without emitting repeats first.
        let released = kb.process_pointer(
            &[PointerEvent::Up {
                button: PointerButton::Primary,
            }],
            &panel,
            &screen,
            t0 + Duration::from_secs(1),
        );
        assert_eq!(
            released,
            vec![VirtualKeyEvent {
                key: VirtualKey::Character('a'),
                state: KeyState::Released,
                repeat: false,
                modifiers: KeyModifiers::NONE,
                text: None,
            }]
        );
        assert!(kb.update(t0 + Duration::from_secs(2)).is_empty());

        // A tap whose Down and Up arrive in one frame emits only the press
        // and release edges, never a repeat.
        let point = {
            let layout = kb.layout().clone();
            key_screen_point(&layout, &screen, VirtualKey::Character('b'))
        };
        let events = kb.process_pointer(
            &[
                PointerEvent::Move {
                    x: point.x,
                    y: point.y,
                },
                PointerEvent::Down {
                    button: PointerButton::Primary,
                },
                PointerEvent::Up {
                    button: PointerButton::Primary,
                },
            ],
            &panel,
            &screen,
            t0 + Duration::from_secs(3),
        );
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].state, KeyState::Pressed);
        assert!(!events[0].repeat);
        assert_eq!(events[1].state, KeyState::Released);
        assert!(kb.pressed_key().is_none());
        assert!(kb.update(t0 + Duration::from_secs(4)).is_empty());

        // A fresh keyboard with no key down never repeats.
        let mut idle = keyboard();
        assert!(idle.update(t0 + Duration::from_secs(5)).is_empty());
    }

    #[test]
    fn hover_clears_when_leaving_panel_and_pointer_lost_releases_the_key() {
        let panel = panel();
        let screen = screen();
        let mut kb = keyboard();
        let t0 = Instant::now();
        let layout = kb.layout().clone();
        let a_point = key_screen_point(&layout, &screen, VirtualKey::Character('a'));
        let b_point = key_screen_point(&layout, &screen, VirtualKey::Character('b'));

        let events = kb.process_pointer(
            &[PointerEvent::Move {
                x: a_point.x,
                y: a_point.y,
            }],
            &panel,
            &screen,
            t0,
        );
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), Some(VirtualKey::Character('a')));

        // Leaving the screen/panel clears the hover.
        let events = kb.process_pointer(
            &[PointerEvent::Move {
                x: -20.0,
                y: screen.gui_size.y + 20.0,
            }],
            &panel,
            &screen,
            t0,
        );
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), None);
        assert!(kb.process_pointer(&[], &panel, &screen, t0).is_empty());

        // Moving over a gap clears hover too, then moving onto a key sets it.
        let gap = {
            let q = layout.key_bounds(VirtualKey::Character('q')).unwrap();
            let w = layout.key_bounds(VirtualKey::Character('w')).unwrap();
            Vec2::new((q.u_max + w.u_min) * 0.5, q.center_uv().y)
        };
        let gap_screen = screen.uv_to_gui(gap);
        kb.process_pointer(
            &[
                PointerEvent::Move {
                    x: a_point.x,
                    y: a_point.y,
                },
                PointerEvent::Move {
                    x: gap_screen.x,
                    y: gap_screen.y,
                },
            ],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(kb.hovered_key(), None);
        kb.process_pointer(
            &[PointerEvent::Move {
                x: b_point.x,
                y: b_point.y,
            }],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(kb.hovered_key(), Some(VirtualKey::Character('b')));

        // Losing/invalidating the panel stops hover hit-testing, even with no
        // new pointer event in the frame.
        let mut hidden = panel.clone();
        hidden.width_m = f32::NAN;
        let events = kb.process_pointer(&[], &hidden, &screen, t0);
        assert!(events.is_empty());
        assert_eq!(kb.hovered_key(), None);

        kb.process_pointer(
            &[PointerEvent::Move {
                x: a_point.x,
                y: a_point.y,
            }],
            &panel,
            &screen,
            t0,
        );
        assert_eq!(kb.hovered_key(), Some(VirtualKey::Character('a')));
        kb.process_pointer(
            &[PointerEvent::Move {
                x: a_point.x,
                y: a_point.y,
            }],
            &hidden,
            &screen,
            t0,
        );
        assert_eq!(kb.hovered_key(), None);
        let mut invalid_pose = panel.clone();
        invalid_pose.set_world_pose(crate::panel::Pose {
            position: Vec3::new(f32::NAN, 0.0, 0.0),
            orientation: glam::Quat::IDENTITY,
        });
        assert_eq!(
            layout.hit_test_screen(&invalid_pose, &screen, b_point),
            None
        );

        // Losing the panel while a key is held clears hover and releases the
        // key so repeats cannot keep firing.
        let pressed = press(&mut kb, &panel, &screen, VirtualKey::Character('a'), t0);
        assert_eq!(pressed.len(), 1);
        assert_eq!(kb.pressed_key(), Some(VirtualKey::Character('a')));
        let released = kb.pointer_lost();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].key, VirtualKey::Character('a'));
        assert_eq!(released[0].state, KeyState::Released);
        assert_eq!(kb.pressed_key(), None);
        assert_eq!(kb.hovered_key(), None);
        assert!(kb.pointer_lost().is_empty());
        assert!(kb.update(t0 + Duration::from_secs(2)).is_empty());
    }

    #[test]
    fn zero_repeat_interval_is_rejected() {
        let config = KeyboardConfig {
            repeat_interval: Duration::ZERO,
            ..KeyboardConfig::default()
        };
        assert!(matches!(
            VirtualKeyboard::new(KeyboardLayout::qwerty(), config),
            Err(KeyboardConfigError::ZeroRepeatInterval)
        ));
    }

    #[test]
    fn laser_pointer_events_drive_the_virtual_keyboard() {
        let mut panel = panel();
        let screen = StarlingScreen::new([1600, 900], 4.0, [0.0, 0.0]);
        let mut laser = LaserPointer::new(LaserConfig {
            cursor_smoothing: 1.0,
            ..LaserConfig::default()
        })
        .unwrap();
        let mut kb = keyboard();
        let layout = kb.layout().clone();
        let t = Instant::now();

        let mut tap_key = |laser: &mut LaserPointer,
                           kb: &mut VirtualKeyboard,
                           key: VirtualKey|
         -> Vec<VirtualKeyEvent> {
            let uv = layout.key_bounds(key).unwrap().center_uv();
            let aim = aim_for_uv(&panel, uv);
            let mut all = Vec::new();
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim,
                    ..LaserInput::default()
                },
            );
            all.extend(kb.process_pointer(&events, &panel, &screen, t));
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim,
                    trigger: 0.8,
                    ..LaserInput::default()
                },
            );
            all.extend(kb.process_pointer(&events, &panel, &screen, t));
            let events = laser.update(
                &mut panel,
                Pose::IDENTITY,
                &screen,
                &LaserInput {
                    aim,
                    ..LaserInput::default()
                },
            );
            all.extend(kb.process_pointer(&events, &panel, &screen, t));
            all
        };

        let shift_events = tap_key(&mut laser, &mut kb, VirtualKey::ShiftLeft);
        assert!(shift_events.iter().any(|event| {
            event.key == VirtualKey::ShiftLeft && event.state == KeyState::Pressed
        }));
        let shifted_one = tap_key(&mut laser, &mut kb, VirtualKey::Character('1'));
        assert!(
            shifted_one
                .iter()
                .any(|event| event.state == KeyState::Pressed && event.text == Some('!'))
        );

        let lower_a = tap_key(&mut laser, &mut kb, VirtualKey::Character('a'));
        assert!(
            lower_a
                .iter()
                .any(|event| event.state == KeyState::Pressed && event.text == Some('a'))
        );
    }
}
