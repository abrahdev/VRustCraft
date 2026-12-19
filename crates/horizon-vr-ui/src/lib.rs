//! Pure VR UI layer for Horizon.
//!
//! This crate holds the platform-independent parts of VR UI, with no OpenXR,
//! `wgpu` or Android dependency so it builds unchanged on the host and on
//! Android:
//!
//! * [`panel`] — [`UiPanel`]/[`PanelSpace`] (a quad fixed in world space or
//!   lazily head-locked), ray-to-quad hit-testing with clipping and a maximum
//!   distance, and exact mapping between panel pixels, UVs and Starling screen
//!   coordinates.
//! * [`laser`] — [`LaserPointer`]: controller aim pose, configurable
//!   GUI-coordinate cursor smoothing (`0.7 / 0.3` by default like Vivecraft),
//!   per-button analog hysteresis (primary/secondary/middle), pointer
//!   Shift/Ctrl/Alt modifiers, discrete vertical wheel steps, hover, drag
//!   capture and cleanup on cancel, producing synthetic [`PointerEvent`]s in
//!   Starling GUI coordinates.
//! * [`keyboard`] — [`VirtualKeyboard`] and [`KeyboardLayout`]: a pure QWERTY
//!   layout with numbers/symbols and modifier/control keys, UV/screen/panel
//!   hit-testing, sticky Shift/Caps Lock, configurable key repeat (500 ms
//!   delay, 150 ms interval by default), text and key events, and
//!   synchronization with [`PointerEvent`]s from the laser.
//! * [`radial`] — [`RadialMenu`]: angular slot selection with radial enter/
//!   release deadzone and angular hysteresis from a stick vector or a pose
//!   ray.
//! * [`quad_layer`] — [`QuadLayerDesc`], the pure description of an OpenXR
//!   `XrCompositionLayerQuad`, its UI texture/swapchain layout and validation,
//!   plus quad geometry/projection helpers.
//!
//! # Integration
//!
//! ## `HudRenderer` → texture → `XrCompositionLayerQuad`
//!
//! 1. Choose the UI size with [`QuadLayerDesc::new`] (or
//!    [`QuadLayerDesc::from_panel`]) and validate it before creating any GPU
//!    object. The physical size and pixel dimensions must keep the same aspect
//!    ratio; [`QuadLayerDesc::swapchain_layout`] gives the image count,
//!    [`UiTextureFormat`] and [`QuadTextureLayout`] row pitch
//!    (`bytes_per_row`, aligned to 256 bytes) for the UI swapchain/texture.
//! 2. Allocate the UI swapchain images with the OpenXR bridge and render the
//!    existing Starling screens (`Screen`, `HudRenderer`, boot/loading/title,
//!    pause, inventory, chat) into the acquired `wgpu` texture as an offscreen
//!    target. Build [`StarlingScreen`] from the same framebuffer size and GUI
//!    scale (`GuiSize::new`/`HudBatch.scale`) so pointer coordinates match the
//!    drawn GUI. No `Screen`/`HudRenderer` logic is duplicated.
//! 3. Each frame, resolve the panel pose with [`UiPanel::resolved_pose`] (a
//!    [`PanelSpace::HeadLocked`] panel anchors lazily once and then stays put
//!    until [`UiPanel::recenter`], which is comfortable and avoids a glued
//!    panel) and put it into `QuadLayerDesc::pose`.
//! 4. The OpenXR adapter converts the descriptor to an
//!    `XrCompositionLayerQuad`: [`Pose::to_xr_quat_pos`] gives the `XrPosef`
//!    orientation `(x, y, z, w)` and position `(x, y, z)`; [`QuadSpace`] maps
//!    to `XR_REFERENCE_SPACE_TYPE_STAGE`/`LOCAL`/`VIEW`; `width_m`/`height_m`
//!    are the `XrExtent2Df` size; the sub-image rectangle is
//!    `0, 0, pixel_width, pixel_height` on the UI swapchain. Submit it next to
//!    the stereo projection layer; the headset compositor draws the quad, so
//!    no 2D Android surface is shown.
//!
//! ## Laser → synthetic events in `Game`
//!
//! 1. Each frame build [`LaserInput`] from the Touch Plus aim action pose
//!    ([`Pose::from_xr_quat_pos`]), the primary/secondary/middle button values
//!    (`0..=1`), pointer Shift/Ctrl/Alt modifiers, and wheel/stick scroll
//!    detents, then call [`LaserPointer::update`] with the panel, current head
//!    pose, [`StarlingScreen`] and input.
//! 2. [`LaserPointer::update`] hit-tests the panel ray, clamps to the panel
//!    edge like a mouse stopped at the window border during a drag, smooths
//!    the GUI cursor (`0.3` target weight by default; `1.0` disables it),
//!    applies per-button press/release hysteresis and returns [`PointerEvent`]s
//!    in Starling GUI coordinates:
//!    * `PointerEvent::Move { x, y }` → `WindowEvent::CursorMoved` with
//!      `StarlingScreen::gui_to_window(Vec2::new(x, y))` as the physical
//!      position (`Game::interface_point` converts it back to the GUI cursor).
//!    * `PointerEvent::Down { button }`/`Up { button }` →
//!      `WindowEvent::MouseInput` with the matching `MouseButton` (Primary →
//!      Left, Secondary → Right, Middle → Middle) and
//!      `ElementState::Pressed`/`Released`.
//!    * `PointerEvent::ModifiersChanged(modifiers)` →
//!      `WindowEvent::ModifiersChanged` (Shift/Ctrl/Alt).
//!    * `PointerEvent::Scroll { delta }` → `WindowEvent::MouseWheel` with
//!      `MouseScrollDelta::LineDelta(0.0, delta)` and `TouchPhase::Moved`;
//!      each detent emits `±LaserConfig::scroll_step` (`±1` by default, `±4`
//!      configured for Vivecraft).
//! 3. Replay those events through `Game::handle_window_event(...,
//!    InputOrigin::Agent)`, the same route used by `horizon-ctl` and agent
//!    scripts. The Move event of a press frame is emitted before Down so the
//!    game cursor is already at the hit position, and ModifiersChanged comes
//!    first when modifiers also changed in that frame. Open screens (pause,
//!    inventory, containers) keep their existing `Screen` logic and therefore
//!    block world actions without extra checks. Call
//!    [`LaserPointer::cancel`] on focus loss, pause or panel hide and forward
//!    the returned `Up` events (one per captured button) and modifier clear so
//!    a held drag or modifier never sticks.
//!
//! ## Virtual keyboard events in `Game`
//!
//! Feed the same laser [`PointerEvent`]s to [`VirtualKeyboard::process_pointer`]
//! with the panel, screen and current `Instant`; it returns
//! [`KeyState`]/[`VirtualKeyEvent`] presses, repeats and releases that map to
//! `WindowEvent::KeyboardInput` (and text input) for the focused text field.
//! Call [`VirtualKeyboard::cancel`] when the keyboard hides or focus is lost.

#![forbid(unsafe_code)]

pub mod keyboard;
pub mod laser;
pub mod panel;
pub mod quad_layer;
pub mod radial;

pub use keyboard::{
    DEFAULT_REPEAT_DELAY, DEFAULT_REPEAT_INTERVAL, KeyCap, KeyModifiers, KeyRect, KeyState,
    KeyboardConfig, KeyboardConfigError, KeyboardLayout, VirtualKey, VirtualKeyEvent,
    VirtualKeyboard,
};
pub use laser::{
    DEFAULT_CURSOR_SMOOTHING, DEFAULT_LASER_DISTANCE_M, DEFAULT_MOVE_EPSILON_GUI,
    DEFAULT_PRESS_THRESHOLD, DEFAULT_RELEASE_THRESHOLD, DEFAULT_SCROLL_STEP, LaserConfig,
    LaserConfigError, LaserHover, LaserInput, LaserPointer, MAX_SCROLL_STEPS_PER_FRAME,
    PointerButton, PointerEvent, PointerModifiers,
};
pub use panel::{
    DEFAULT_MAX_RAY_DISTANCE_M, HitTestParams, MAX_POSE_COORDINATE, PanelError, PanelHit,
    PanelMiss, PanelSpace, Pose, StarlingScreen, UiPanel,
};
pub use quad_layer::{
    COPY_BYTES_PER_ROW_ALIGNMENT, DEFAULT_ASPECT_TOLERANCE, MAX_QUAD_PIXEL_DIMENSION,
    MAX_QUAD_SIZE_M, MAX_UI_SWAPCHAIN_IMAGES, MIN_QUAD_SIZE_M, QuadLayerDesc, QuadLayerError,
    QuadSpace, QuadSwapchainLayout, QuadTextureLayout, QuadVertex, UiTextureFormat,
};
pub use radial::{
    DEFAULT_RADIAL_ANGLE_HYSTERESIS_DEGREES, DEFAULT_RADIAL_DEADZONE,
    DEFAULT_RADIAL_RELEASE_DEADZONE, DEFAULT_RADIAL_SLOTS, RadialConfig, RadialConfigError,
    RadialMenu,
};
