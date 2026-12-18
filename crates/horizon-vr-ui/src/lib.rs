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
//! * [`laser`] — [`LaserPointer`]: controller aim pose, analog trigger
//!   hysteresis, hover, drag capture and wheel scroll, producing synthetic
//!   [`PointerEvent`]s in Starling GUI coordinates.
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
//!    ([`Pose::from_xr_quat_pos`]), the analog trigger and wheel/stick scroll
//!    detents, then call [`LaserPointer::update`] with the panel, current head
//!    pose, [`StarlingScreen`] and input.
//! 2. [`LaserPointer::update`] hit-tests the panel ray, clamps to the panel
//!    edge like a mouse stopped at the window border, applies press/release
//!    hysteresis and returns [`PointerEvent`]s in Starling GUI coordinates:
//!    * `PointerEvent::Move { x, y }` → `WindowEvent::CursorMoved` with
//!      `StarlingScreen::gui_to_window(Vec2::new(x, y))` as the physical
//!      position (`Game::interface_point` converts it back to the GUI cursor).
//!    * `PointerEvent::Down`/`Up` → `WindowEvent::MouseInput` with
//!      `MouseButton::Left`, `ElementState::Pressed`/`Released`.
//!    * `PointerEvent::Scroll { delta }` → `WindowEvent::MouseWheel` with
//!      `MouseScrollDelta::LineDelta(0.0, delta)` and `TouchPhase::Moved`.
//! 3. Replay those events through `Game::handle_window_event(...,
//!    InputOrigin::Agent)`, the same route used by `horizon-ctl` and agent
//!    scripts. The Move event of a press frame is emitted before Down so the
//!    game cursor is already at the hit position. Open screens (pause,
//!    inventory, containers) keep their existing `Screen` logic and therefore
//!    block world actions without extra checks. Call
//!    [`LaserPointer::cancel`] on focus loss, pause or panel hide and forward
//!    the returned `Up` so a held drag never sticks.

#![forbid(unsafe_code)]

pub mod laser;
pub mod panel;
pub mod quad_layer;

pub use laser::{
    DEFAULT_LASER_DISTANCE_M, DEFAULT_MOVE_EPSILON_GUI, DEFAULT_PRESS_THRESHOLD,
    DEFAULT_RELEASE_THRESHOLD, LaserConfig, LaserConfigError, LaserHover, LaserInput, LaserPointer,
    PointerEvent,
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
