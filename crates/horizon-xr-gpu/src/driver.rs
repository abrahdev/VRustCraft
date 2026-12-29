//! OpenXR frame driver joining a session, stereo/mono swapchain and per-eye drawing.
//!
//! [`XrFrameDriver::run_frame`] polls session/instance events, drives the
//! `xrWaitFrame`/`xrBeginFrame`/`xrEndFrame` lifecycle, locates the views for
//! the session's view configuration, acquires a swapchain image and invokes the
//! caller's callback once per eye with that eye's single-layer view before
//! submitting one projection composition layer (`PRIMARY_MONO`: 1 view and 1
//! sub-image; `PRIMARY_STEREO`: 2 views on distinct array layers).

use std::time::{Duration, Instant};

use crate::XrGpuError;
use crate::session::{
    XrRuntime, XrSession, expected_view_count, fov_from_openxr, pose_from_openxr,
};
#[cfg(test)]
use crate::swapchain::{MAX_WAIT_IMAGE_TIMEOUTS, WAIT_IMAGE_TIMEOUT_BUDGET};
use crate::swapchain::{WaitImageOutcome, XrStereoSwapchain, wait_timeout_exhausted};
use crate::ui_layer::{UiQuadLayer, UiQuadSpace, XrUiSwapchain, build_ui_quad_layer};

/// Pure retry decision for repeated `XR_TIMEOUT_EXPIRED` results from
/// `xrWaitSwapchainImage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitTimeoutRetry {
    Retry,
    GiveUp,
}

fn wait_timeout_retry(attempts: u32, elapsed: Duration) -> WaitTimeoutRetry {
    if wait_timeout_exhausted(attempts, elapsed) {
        WaitTimeoutRetry::GiveUp
    } else {
        WaitTimeoutRetry::Retry
    }
}

/// Pure state update for the remembered refresh rate: only a successful
/// request replaces the previous rate; failures keep the previous coherent
/// state (and never remember a rejected rate).
fn next_requested_refresh_rate(
    previous: Option<f32>,
    result: &Result<f32, XrGpuError>,
) -> Option<f32> {
    match result {
        Ok(rate) => Some(*rate),
        Err(_) => previous,
    }
}

/// Outcome of [`wait_image_bounded`] for one acquired swapchain image.
#[derive(Debug)]
enum BoundedWait {
    /// The image is ready (`WaitImageOutcome::Ready`).
    Ready,
    /// The bounded retry/time budget was exhausted while the runtime kept
    /// returning `XR_TIMEOUT_EXPIRED`; the image is still acquired but never
    /// waited, so it must not be released.
    TimeoutExpired { attempts: u32, elapsed: Duration },
    /// `wait_image` failed; the swapchain wrapper has marked itself unusable
    /// and the image must not be released.
    Error(XrGpuError),
}

/// Wait for an already-acquired image with the same bounded retry policy as
/// the stereo swapchain: retry `XR_TIMEOUT_EXPIRED` with yields up to
/// [`MAX_WAIT_IMAGE_TIMEOUTS`] attempts / [`WAIT_IMAGE_TIMEOUT_BUDGET`], and
/// return the failure for the caller to close the frame safely.
fn wait_image_bounded<F>(mut wait_image: F) -> BoundedWait
where
    F: FnMut(openxr::Duration) -> Result<WaitImageOutcome, XrGpuError>,
{
    let wait_started = Instant::now();
    let mut timeout_count = 0u32;
    loop {
        match wait_image(openxr::Duration::INFINITE) {
            Ok(WaitImageOutcome::Ready) => return BoundedWait::Ready,
            Ok(WaitImageOutcome::TimeoutExpired) => {
                // `INFINITE` should not expire; the image stays acquired
                // (not waited) so retrying is valid, but a runtime that
                // keeps returning `XR_TIMEOUT_EXPIRED` must not spin the
                // frame loop forever.
                timeout_count = timeout_count.saturating_add(1);
                let elapsed = wait_started.elapsed();
                if wait_timeout_retry(timeout_count, elapsed) == WaitTimeoutRetry::GiveUp {
                    return BoundedWait::TimeoutExpired {
                        attempts: timeout_count,
                        elapsed,
                    };
                }
                std::thread::yield_now();
            }
            Err(error) => return BoundedWait::Error(error),
        }
    }
}

/// Result of one [`XrFrameDriver::run_frame`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Both eyes (or the single mono view) were drawn and a projection layer
    /// was submitted.
    Rendered,
    /// No layer was submitted (session not running/stopping or `should_render`
    /// false, ...); the caller decides whether to wait before the next call and
    /// should re-arm input latches. `VISIBLE` frames with `should_render` are
    /// rendered with `EyeFrame::focused == false`.
    Skipped,
    /// The OpenXR session/instance is exiting or lost; the caller should tear
    /// down the XR loop.
    Exit,
}

/// Per-eye data handed to the draw callback for one view.
#[derive(Clone, Debug, PartialEq)]
pub struct EyeFrame {
    /// Eye index in the OpenXR view list (`0` left/mono, `1` right).
    pub index: usize,
    /// Eye pose in the reference space, converted to [`horizon_xr::math::Pose`].
    pub pose: horizon_xr::math::Pose,
    /// Eye asymmetric field of view, converted to [`horizon_xr::math::Fov`].
    pub fov: horizon_xr::math::Fov,
    /// Raw OpenXR pose exactly as returned by `xrLocateViews`.
    pub pose_xr: openxr::Posef,
    /// Raw OpenXR field of view exactly as returned by `xrLocateViews`.
    pub fov_xr: openxr::Fovf,
    /// `true` only while the session state is `FOCUSED`. Frames rendered in
    /// `VISIBLE` set this to `false`: input may be sampled to keep edge state
    /// current, but world/gameplay actions must stay frozen until focus
    /// returns (only head tracking and presentation continue).
    pub focused: bool,
}

/// The swapchain target for one eye in [`XrFrameDriver::run_frame`].
#[derive(Clone, Copy, Debug)]
pub struct EyeTarget<'a> {
    /// Index of the acquired swapchain image (`0..image_count`).
    pub image_index: u32,
    /// Array layer of this eye within the image: `0` for `PRIMARY_MONO` and
    /// the left eye, `1` for the right eye of `PRIMARY_STEREO`.
    pub layer: u32,
    /// The full wrapped swapchain texture for the acquired image. With
    /// `array_size >= 2` its default view is a `D2Array` view covering both
    /// eyes; render into [`Self::view`] for a single-eye pass instead.
    pub texture: &'a wgpu::Texture,
    /// Single-layer `D2` view for this eye. Stereo eyes receive distinct layer
    /// views, so drawing the right eye cannot overwrite the left eye.
    pub view: &'a wgpu::TextureView,
}

/// The 2D UI swapchain target handed to the UI draw callback of
/// [`XrFrameDriver::run_frame_multi_ui`].
///
/// The UI image is acquired and waited by the driver before the eye/UI
/// callbacks run and released after both return (following a GPU-idle wait),
/// so `texture`/`view` are valid for the duration of the UI callback only.
/// Render the HUD/screens into [`Self::view`] (a `D2` view of the whole
/// swapchain image) with width/height [`Self::size`]; the driver submits the
/// released image as the `CompositionLayerQuad` built from the installed
/// [`UiQuadLayer`] (using its pose, physical size, `layer_flags` and
/// `eye_visibility`, plus the full-image sub-image of the UI swapchain).
#[derive(Clone, Copy, Debug)]
pub struct UiTarget<'a> {
    /// Index of the acquired UI swapchain image (`0..image_count`).
    pub image_index: u32,
    /// Full wrapped wgpu texture for the acquired UI image.
    pub texture: &'a wgpu::Texture,
    /// `D2` view of the whole UI image to render the UI into.
    pub view: &'a wgpu::TextureView,
    /// Pixel size `(width, height)` of the UI image.
    pub size: (u32, u32),
}

/// One composition layer kind in submission order (used by tests to pin the
/// projection-before-quad layer order).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameLayerKind {
    Projection,
    UiQuad,
}

/// Composition layers submitted by one rendered frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameLayerPlan {
    /// Projection layer only (no UI layer installed/requested for this API, or
    /// the legacy `run_frame*`/`run_frame_multi` entry points).
    ProjectionOnly,
    /// Projection layer first, then the UI quad layer so the UI composites
    /// over the world (OpenXR composites layers in array order).
    ProjectionAndUiQuad,
}

impl FrameLayerPlan {
    const fn for_frame(ui_quad_rendered: bool) -> Self {
        if ui_quad_rendered {
            Self::ProjectionAndUiQuad
        } else {
            Self::ProjectionOnly
        }
    }

    const fn includes_ui_quad(self) -> bool {
        matches!(self, Self::ProjectionAndUiQuad)
    }

    #[cfg(test)]
    const fn order(self) -> &'static [FrameLayerKind] {
        match self {
            Self::ProjectionOnly => &[FrameLayerKind::Projection],
            Self::ProjectionAndUiQuad => &[FrameLayerKind::Projection, FrameLayerKind::UiQuad],
        }
    }
}

/// Placement of the reference space used by an installed UI quad layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiSpacePlacement {
    /// Use the driver's own reference space (`STAGE`, or its `LOCAL`
    /// fallback).
    DriverReferenceSpace,
    /// Use a dedicated `VIEW` reference space owned by the UI layer state.
    ViewReferenceSpace,
}

/// Resolve a requested [`UiQuadSpace`] against the driver's reference space.
///
/// `Stage` is only valid when the driver owns a `STAGE` space (not the
/// `LOCAL` fallback) and `Local` only when it owns the `LOCAL` fallback;
/// `View` always gets a dedicated `VIEW` space.
fn resolve_ui_space(
    requested: UiQuadSpace,
    local_fallback: bool,
) -> Result<UiSpacePlacement, XrGpuError> {
    match requested {
        UiQuadSpace::Stage if !local_fallback => Ok(UiSpacePlacement::DriverReferenceSpace),
        UiQuadSpace::Local if local_fallback => Ok(UiSpacePlacement::DriverReferenceSpace),
        UiQuadSpace::View => Ok(UiSpacePlacement::ViewReferenceSpace),
        UiQuadSpace::Stage => Err(XrGpuError::UiSpaceMismatch {
            requested,
            driver: UiQuadSpace::Local,
        }),
        UiQuadSpace::Local => Err(XrGpuError::UiSpaceMismatch {
            requested,
            driver: UiQuadSpace::Stage,
        }),
    }
}

/// Installed optional spatial UI layer: a 2D UI swapchain, its validated quad
/// descriptor and the reference space it is composed in.
///
/// Stored in [`XrFrameDriver`] before `swapchain`/`session` so the UI swapchain
/// (and its dedicated `VIEW` space) are dropped/disabled before the OpenXR
/// session; `XrUiSwapchain` itself waits for GPU idle and keeps the wgpu device
/// clone alive through its own drop.
struct UiLayerState {
    swapchain: XrUiSwapchain,
    layer: UiQuadLayer,
    /// The validated requested space (`Stage`/`Local` select the driver's
    /// reference space; `View` uses `view_space`).
    space: UiQuadSpace,
    /// Dedicated `VIEW` reference space when `space == UiQuadSpace::View`.
    view_space: Option<openxr::Space>,
    /// Set when a wait timeout leaves the wrapper in the acquired (never
    /// waited) state where only replacing/clearing the layer is safe.
    broken: bool,
}

impl UiLayerState {
    fn is_usable(&self) -> bool {
        !self.broken && self.swapchain.is_usable()
    }

    fn mark_broken(&mut self) {
        self.broken = true;
    }

    fn reference_space<'a>(&'a self, driver_space: &'a openxr::Space) -> &'a openxr::Space {
        match &self.view_space {
            Some(view_space) => view_space,
            None => driver_space,
        }
    }

    fn target(&self, image_index: u32) -> Result<UiTarget<'_>, XrGpuError> {
        let texture = self.swapchain.texture(image_index)?;
        let view = self.swapchain.view(image_index)?;
        Ok(UiTarget {
            image_index,
            texture,
            view,
            size: self.swapchain.resolution(),
        })
    }
}

/// Error returned for an unusable or broken UI swapchain.
fn ui_swapchain_broken_error() -> XrGpuError {
    XrGpuError::SwapchainState(
        "UI swapchain is unusable after a failed wait/release or wait timeout; recreate it and install it with XrFrameDriver::set_ui_layer".into(),
    )
}

/// Invoke the per-eye draw callback first and then (when a UI image was
/// acquired for this frame) the UI draw callback with the [`UiTarget`].
///
/// The eye callback's `Err` skips the UI callback; any UI target lookup or UI
/// callback error is returned as a string so the frame can be aborted after
/// both images were waited.
fn invoke_draw_callbacks<E, U>(
    eyes: &[EyeFrame],
    targets: &[EyeTarget<'_>],
    ui_layer: Option<&UiLayerState>,
    ui_image_index: Option<u32>,
    draw_views: &mut E,
    draw_ui: &mut U,
) -> Result<(), String>
where
    E: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
    U: FnMut(&[EyeFrame], &UiTarget<'_>) -> Result<(), String>,
{
    draw_views(eyes, targets)?;
    if let (Some(ui), Some(image_index)) = (ui_layer, ui_image_index) {
        let ui_target = ui
            .target(image_index)
            .map_err(|error| format!("UI swapchain image {image_index} lookup failed: {error}"))?;
        draw_ui(eyes, &ui_target)?;
    }
    Ok(())
}

/// Build one eye's swapchain target for an acquired image (`layer` is the eye layer for the
/// configured view layout).
fn eye_target<'a>(
    swapchain: &'a XrStereoSwapchain,
    image_index: u32,
    view_config: openxr::ViewConfigurationType,
    eye_index: usize,
) -> Result<EyeTarget<'a>, XrGpuError> {
    let layer = eye_layer_index(view_config, eye_index);
    let texture = swapchain.texture(image_index)?;
    let view = swapchain.layer_view(image_index, layer)?;
    Ok(EyeTarget {
        image_index,
        layer,
        texture,
        view,
    })
}

/// Validate that `view_config` is supported and that `array_size` gives every
/// view its own swapchain layer.
fn validate_swapchain_for_view_config(
    view_config: openxr::ViewConfigurationType,
    array_size: u32,
) -> Result<usize, XrGpuError> {
    let view_count = expected_view_count(view_config)?;
    if array_size < view_count as u32 {
        return Err(XrGpuError::InvalidViewConfiguration {
            view_config,
            reason: format!(
                "swapchain array_size {array_size} cannot give each of the {view_count} view(s) its own layer (need array_size >= {view_count}; PRIMARY_STEREO requires at least 2 layers so the second eye does not overwrite the first)"
            ),
        });
    }
    Ok(view_count)
}

fn eye_layer_index(view_config: openxr::ViewConfigurationType, eye_index: usize) -> u32 {
    if view_config == openxr::ViewConfigurationType::PRIMARY_STEREO {
        eye_index as u32
    } else {
        0
    }
}

/// Session states in which the runtime expects rendered frames: `FOCUSED`
/// applies input; `VISIBLE` still renders while input actions are frozen.
fn state_allows_render(state: openxr::SessionState) -> bool {
    matches!(
        state,
        openxr::SessionState::FOCUSED | openxr::SessionState::VISIBLE
    )
}

/// Convert a sanitized [`horizon_xr::math::Fov`] back to the OpenXR FOV used
/// in the projection composition layer, so the submitted layer matches
/// [`EyeFrame::fov`] and the projection the renderer built from it.
fn fov_to_openxr(fov: horizon_xr::math::Fov) -> openxr::Fovf {
    openxr::Fovf {
        angle_left: fov.angle_left,
        angle_right: fov.angle_right,
        angle_up: fov.angle_up,
        angle_down: fov.angle_down,
    }
}

/// Pure swapchain-error normalization: if an operation left the swapchain
/// unusable, surface `SwapchainState` (preserving an already-detailed one) so
/// callers recreate it instead of seeing a different fatal error.
fn normalize_swapchain_failure(
    swapchain_usable: bool,
    operation: &str,
    error: XrGpuError,
    broken_error: impl FnOnce() -> XrGpuError,
) -> XrGpuError {
    if swapchain_usable {
        return error;
    }
    if matches!(&error, XrGpuError::SwapchainState(_)) {
        return error;
    }
    log::error!("{operation} failed and marked the swapchain unusable: {error}");
    broken_error()
}

/// Drives one OpenXR session and swapchain frame by frame.
pub struct XrFrameDriver {
    instance: openxr::Instance,
    blend_mode: openxr::EnvironmentBlendMode,
    view_config: openxr::ViewConfigurationType,
    view_count: usize,
    view_size: (u32, u32),
    session_state: openxr::SessionState,
    session_running: bool,
    event_storage: openxr::EventDataBuffer,
    space: openxr::Space,
    /// Reusable per-frame eye records (filled from `xrLocateViews` each rendered frame).
    eyes: Vec<EyeFrame>,
    /// Optional spatial UI quad layer (`set_ui_layer`). Declared before
    /// `swapchain`/`session` so its 2D UI swapchain and dedicated `VIEW` space
    /// are dropped before the OpenXR session.
    ui_layer: Option<UiLayerState>,
    // Declared before `session`: the swapchain and its wrapped textures/views (and the wgpu
    // device clone) must be destroyed before the OpenXR session and Vulkan device.
    swapchain: XrStereoSwapchain,
    session: XrSession,
    local_fallback: bool,
    /// Last refresh rate accepted by `request_refresh_rate`; reapplied whenever
    /// the session transitions to `READY` again (initial start and resume after
    /// `STOPPING`).
    requested_refresh_rate: Option<f32>,
}

impl XrFrameDriver {
    /// Build a frame driver from an initialised runtime, a live session and its
    /// wrapped swapchain.
    ///
    /// Creates a `STAGE` reference space, falling back to `LOCAL` when the
    /// runtime refuses `STAGE` (`local_fallback` is then `true`). The session
    /// starts in [`openxr::SessionState::UNKNOWN`] and is not begun until the
    /// runtime reports `READY`.
    ///
    /// Validates the view configuration against the session and swapchain:
    /// `PRIMARY_STEREO` needs a swapchain with `array_size >= 2` (one layer per
    /// eye), `PRIMARY_MONO` uses the single view with layer `0`, and any other
    /// view configuration is rejected with
    /// [`XrGpuError::InvalidViewConfiguration`].
    pub fn new(
        runtime: &XrRuntime,
        session: XrSession,
        swapchain: XrStereoSwapchain,
    ) -> Result<Self, XrGpuError> {
        if session.view_config != runtime.view_config {
            return Err(XrGpuError::InvalidViewConfiguration {
                view_config: runtime.view_config,
                reason: format!(
                    "session view configuration {:?} does not match runtime view configuration {:?}",
                    session.view_config, runtime.view_config
                ),
            });
        }
        let view_count =
            validate_swapchain_for_view_config(runtime.view_config, swapchain.array_size())?;

        let (space, local_fallback) = match session
            .session
            .create_reference_space(openxr::ReferenceSpaceType::STAGE, openxr::Posef::IDENTITY)
        {
            Ok(space) => (space, false),
            Err(stage_error) => {
                log::warn!(
                    "STAGE reference space unavailable ({stage_error}); falling back to LOCAL"
                );
                let space = session.session.create_reference_space(
                    openxr::ReferenceSpaceType::LOCAL,
                    openxr::Posef::IDENTITY,
                )?;
                (space, true)
            }
        };

        let view_size = swapchain.resolution();
        Ok(Self {
            instance: runtime.instance.clone(),
            blend_mode: runtime.blend_mode,
            view_config: runtime.view_config,
            view_count,
            view_size,
            session_state: openxr::SessionState::UNKNOWN,
            session_running: false,
            event_storage: openxr::EventDataBuffer::new(),
            space,
            eyes: Vec::with_capacity(view_count),
            ui_layer: None,
            swapchain,
            session,
            local_fallback,
            requested_refresh_rate: None,
        })
    }

    /// Whether this session supports `XR_FB_display_refresh_rate`.
    pub fn supports_display_refresh_rate(&self) -> bool {
        self.session.supports_display_refresh_rate()
    }

    /// Enumerate the display refresh rates (Hz) offered by the runtime.
    pub fn available_refresh_rates(&self) -> Result<Vec<f32>, XrGpuError> {
        self.session.available_refresh_rates()
    }

    /// Request a display refresh rate (Hz) matched to an offered rate within
    /// 0.5 Hz and remember it: the driver reapplies it automatically whenever
    /// the session becomes `READY` (including resume after `STOPPING`).
    ///
    /// Integration with `crates/horizon-client/src/vr/runtime.rs`: after
    /// `let mut frame_driver = XrFrameDriver::new(&runtime, session, swapchain)?;`
    /// call:
    ///
    /// ```ignore
    /// if let Some(rate) = frame_driver.request_preferred_refresh_rate(&[90.0, 72.0]) {
    ///     log::info!("VR: requested display refresh rate {rate} Hz");
    /// }
    /// ```
    ///
    /// For a single explicit request use
    /// `frame_driver.request_refresh_rate(90.0)` (or `session.try_request_refresh_rate(90.0)`
    /// before building the driver). No other call is required on resume:
    /// `poll_events_inner` reapplies the remembered rate best-effort (logging a
    /// warning, never failing the frame) when the session becomes `READY` again.
    pub fn request_refresh_rate(&mut self, hz: f32) -> Result<f32, XrGpuError> {
        let rate = self.session.resolve_refresh_rate(hz)?;
        let result = self.session.send_refresh_rate_request(rate).map(|()| rate);
        // Only remember a rate the runtime accepted; on failure keep the
        // previous rate instead of remembering a rejected one or losing it.
        self.requested_refresh_rate =
            next_requested_refresh_rate(self.requested_refresh_rate, &result);
        result
    }

    /// Best-effort refresh-rate selection: try each rate in `preferred_hz` in
    /// order (for example `&[90.0, 72.0]`) and request the first one the
    /// runtime offers. Never fails: logs a warning and returns `None` when the
    /// extension is unavailable, none of the rates is offered, or the request
    /// is refused.
    pub fn request_preferred_refresh_rate(&mut self, preferred_hz: &[f32]) -> Option<f32> {
        if !self.supports_display_refresh_rate() {
            log::debug!(
                "OpenXR runtime does not offer XR_FB_display_refresh_rate; keeping the default refresh rate"
            );
            return None;
        }
        for &hz in preferred_hz {
            match self.request_refresh_rate(hz) {
                Ok(rate) => {
                    log::info!("Requested OpenXR display refresh rate {rate} Hz");
                    return Some(rate);
                }
                Err(error) => {
                    log::warn!("Could not request OpenXR display refresh rate {hz} Hz: {error}");
                }
            }
        }
        None
    }

    /// Reapply the remembered display refresh rate best-effort; logs failures
    /// instead of failing the session/event loop.
    fn reapply_refresh_rate(&mut self) {
        let Some(rate) = self.requested_refresh_rate else {
            return;
        };
        match self.session.send_refresh_rate_request(rate) {
            Ok(()) => log::debug!("Reapplied OpenXR display refresh rate {rate} Hz on READY"),
            Err(error) => {
                log::warn!("Could not reapply OpenXR display refresh rate {rate} Hz: {error}")
            }
        }
    }

    /// Whether the reference space fell back from `STAGE` to `LOCAL`.
    pub fn space_is_local_fallback(&self) -> bool {
        self.local_fallback
    }

    /// Per-eye swapchain resolution, in pixels.
    pub fn view_size(&self) -> (u32, u32) {
        self.view_size
    }

    /// The wrapped swapchain owned by this driver.
    pub fn swapchain(&self) -> &XrStereoSwapchain {
        &self.swapchain
    }

    /// Mutable access to the wrapped swapchain (for example to inspect state).
    pub fn swapchain_mut(&mut self) -> &mut XrStereoSwapchain {
        &mut self.swapchain
    }

    /// Install (or replace) the optional spatial UI quad layer.
    ///
    /// The caller creates the 2D single-layer [`XrUiSwapchain`] on the same
    /// session/device/adapter as the stereo swapchain (when the UI size/format
    /// are known) and installs it here together with its validated
    /// [`UiQuadLayer`] and the [`UiQuadSpace`] the layer pose is expressed in:
    ///
    /// - [`UiQuadSpace::Stage`] / [`UiQuadSpace::Local`] attach the layer to
    ///   this driver's reference space (`STAGE`, or its `LOCAL` fallback when
    ///   [`Self::space_is_local_fallback`] is true). `Stage` is rejected with
    ///   [`XrGpuError::UiSpaceMismatch`] while the driver is on the `LOCAL`
    ///   fallback, and `Local` when it owns `STAGE`; choose the matching value
    ///   from `space_is_local_fallback()`.
    /// - [`UiQuadSpace::View`] creates and owns a dedicated `VIEW` reference
    ///   space (`UiQuadSpace::View.reference_space_type()` with identity pose)
    ///   for a head-locked quad; the layer pose must already be head/view
    ///   relative.
    ///
    /// The layer's physical size, pose and aspect ratio are validated against
    /// the UI swapchain resolution and the swapchain must be usable; on error
    /// the previously installed layer (if any) is kept. The returned quad
    /// layer for each rendered frame is built with
    /// [`crate::ui_layer::build_ui_quad_layer`] from the stored layer, the
    /// selected space and the UI swapchain (full-image [`UiSubImage`]), so its
    /// `layer_flags` (default `BLEND_TEXTURE_SOURCE_ALPHA`), `eye_visibility`,
    /// pose and size are all taken from the installed [`UiQuadLayer`].
    ///
    /// Only [`Self::run_frame_multi_ui`] acquires, renders and submits this
    /// layer; the older `run_frame*`/`run_frame_multi` entry points keep
    /// submitting the projection layer only and leave the UI swapchain
    /// untouched. A `VISIBLE`/unfocused frame still acquires the UI image and
    /// calls the UI callback, which decides whether to draw. Store the UI
    /// layer in the driver so it drops (GPU idle wait, then textures/views,
    /// OpenXR swapchain and wgpu device clone) before the session, matching
    /// the stereo swapchain destruction order.
    ///
    /// [`UiSubImage`]: crate::ui_layer::UiSubImage
    pub fn set_ui_layer(
        &mut self,
        swapchain: XrUiSwapchain,
        layer: UiQuadLayer,
        space: UiQuadSpace,
    ) -> Result<(), XrGpuError> {
        if !swapchain.is_usable() {
            return Err(ui_swapchain_broken_error());
        }
        if swapchain.array_size() != XrUiSwapchain::ARRAY_SIZE {
            return Err(XrGpuError::SwapchainState(format!(
                "UI swapchain array_size {} must be {} for a 2D quad layer",
                swapchain.array_size(),
                XrUiSwapchain::ARRAY_SIZE
            )));
        }
        layer.validate_for_swapchain(swapchain.width(), swapchain.height())?;
        let placement = resolve_ui_space(space, self.local_fallback)?;
        let view_space = match placement {
            UiSpacePlacement::DriverReferenceSpace => None,
            UiSpacePlacement::ViewReferenceSpace => {
                Some(self.session.session.create_reference_space(
                    space.reference_space_type(),
                    openxr::Posef::IDENTITY,
                )?)
            }
        };
        self.ui_layer = Some(UiLayerState {
            swapchain,
            layer,
            space,
            view_space,
            broken: false,
        });
        Ok(())
    }

    /// Remove and drop the installed UI layer, if any (waits for GPU idle in
    /// `XrUiSwapchain`'s drop before destroying its OpenXR images/resources).
    pub fn clear_ui_layer(&mut self) {
        self.ui_layer = None;
    }

    /// Whether a UI layer is installed (usable or broken).
    pub fn has_ui_layer(&self) -> bool {
        self.ui_layer.is_some()
    }

    /// Whether the installed UI layer exists and can still be used for
    /// acquire/wait/release; `false` when none is installed or after a failed
    /// wait/release/timeout (recreate and call [`Self::set_ui_layer`]).
    pub fn ui_layer_is_usable(&self) -> bool {
        self.ui_layer.as_ref().is_some_and(UiLayerState::is_usable)
    }

    /// The installed UI swapchain, if any.
    pub fn ui_swapchain(&self) -> Option<&XrUiSwapchain> {
        self.ui_layer.as_ref().map(|ui| &ui.swapchain)
    }

    /// The installed UI quad descriptor (pose, physical size, layer flags and
    /// eye visibility), if any.
    pub fn ui_quad_layer(&self) -> Option<&UiQuadLayer> {
        self.ui_layer.as_ref().map(|ui| &ui.layer)
    }

    /// Mutable access to the installed UI quad descriptor, for example to
    /// update its pose each frame before `run_frame_multi_ui`. The driver
    /// revalidates the pose/size/aspect against the UI swapchain when it
    /// builds the `CompositionLayerQuad` (`XrGpuError::UiLayer` on invalid
    /// values).
    pub fn ui_quad_layer_mut(&mut self) -> Option<&mut UiQuadLayer> {
        self.ui_layer.as_mut().map(|ui| &mut ui.layer)
    }

    /// The reference-space choice the installed UI layer was built with.
    pub fn ui_quad_space(&self) -> Option<UiQuadSpace> {
        self.ui_layer.as_ref().map(|ui| ui.space)
    }

    /// Replace the driver's swapchain with a recreated one, returning the old
    /// swapchain (which the caller can drop after this call).
    ///
    /// Validates the new swapchain's `array_size` against the driver's view
    /// configuration before swapping and updates [`Self::view_size`] from the
    /// new swapchain's resolution. On error the old swapchain is kept.
    pub fn replace_swapchain(
        &mut self,
        swapchain: XrStereoSwapchain,
    ) -> Result<XrStereoSwapchain, XrGpuError> {
        validate_swapchain_for_view_config(self.view_config, swapchain.array_size())?;
        let old = std::mem::replace(&mut self.swapchain, swapchain);
        self.view_size = self.swapchain.resolution();
        Ok(old)
    }

    /// The last polled OpenXR session state.
    pub fn session_state(&self) -> openxr::SessionState {
        self.session_state
    }

    /// Whether the driver last observed the session in `FOCUSED`.
    pub fn is_focused(&self) -> bool {
        self.session_state == openxr::SessionState::FOCUSED
    }

    /// Run one OpenXR frame.
    ///
    /// Polls all pending events, waits for the frame, begins it and, when the
    /// session is running in a renderable state (`FOCUSED` or `VISIBLE`) and
    /// `should_render` is true, acquires and waits for a swapchain image,
    /// waits for prior GPU work (fence), locates the views, calls `draw_eye`
    /// once per view with that eye's [`EyeFrame`] and [`EyeTarget`], releases
    /// the image and submits one projection layer.
    ///
    /// Each callback receives the single-layer `D2` [`wgpu::TextureView`] for
    /// its eye in [`EyeTarget::view`] (plus the full [`wgpu::Texture`] in
    /// [`EyeTarget::texture`] for callers that need metadata or multiview
    /// rendering). `PRIMARY_STEREO` requires `array_size >= 2` and draws the
    /// left eye into layer `0` and the right eye into layer `1`, so the second
    /// eye never overwrites the first. `PRIMARY_MONO` invokes the callback once
    /// (layer `0`) and submits one projection view with one sub-image.
    ///
    /// `VISIBLE` frames are still presented (for example while a system
    /// overlay is up) with [`EyeFrame::focused`] set to `false`: callers may
    /// keep input/edges sampled but must freeze gameplay actions, only
    /// tracking and rendering continue. Frames with `!should_render` or a
    /// non-renderable session state are skipped without touching the
    /// swapchain or the input hook.
    ///
    /// The callback must leave the GPU finished with its target before
    /// returning: the driver waits for prior GPU work after `wait_image` and
    /// releases the swapchain image right after the callbacks return, and
    /// OpenXR requires all rendering into the image to have completed before
    /// `xrReleaseSwapchainImage`. If a callback returns an `Err`, the waited
    /// image is released and the frame is ended with no layers.
    ///
    /// Returns [`FrameOutcome::Skipped`] without blocking on the swapchain
    /// when the session is not running, does not want a rendered frame, is
    /// not in `FOCUSED`/`VISIBLE`, or view tracking is invalid. Returns
    /// [`FrameOutcome::Exit`] when the OpenXR session or instance is exiting
    /// or lost.
    ///
    /// A failed `wait_image` or `release_image` marks the swapchain unusable
    /// and always ends the XR frame (empty), returning
    /// [`XrGpuError::SwapchainState`]; repeated `XR_TIMEOUT_EXPIRED` results
    /// with `Duration::INFINITE` are bounded by attempts and wall-clock time
    /// (yielding between tries) and abort the same way without releasing the
    /// never-waited image. Later calls return [`XrGpuError::SwapchainState`]
    /// immediately after polling events and before waiting/beginning/locating
    /// a frame, so the caller should recreate it with
    /// [`Self::replace_swapchain`] or [`Self::swapchain_mut`].
    pub fn run_frame<F>(&mut self, draw_eye: F) -> Result<FrameOutcome, XrGpuError>
    where
        F: FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>,
    {
        self.run_frame_with_hook(|_, _| Ok(()), draw_eye)
    }

    /// Like [`Self::run_frame`], invoking `before_locate` to synchronise
    /// actions and sample input for rendered frames, and calling `draw_eye`
    /// once per eye.
    ///
    /// Frame order:
    ///
    /// 1. poll events and update session state;
    /// 2. reject an unusable swapchain immediately, and return `Skipped` when
    ///    the session is not running;
    /// 3. `xrWaitFrame` and `xrBeginFrame`;
    /// 4. require `should_render` and session state `FOCUSED` or `VISIBLE`
    ///    (otherwise end empty and return `Skipped`, without calling the hook
    ///    or touching the swapchain);
    /// 5. acquire the swapchain image, wait for it (`xrWaitSwapchainImage`)
    ///    and wait for prior GPU work (device fence/idle);
    /// 6. locate views and validate view count/flags (on failure release the
    ///    waited image, end empty and return `Skipped`);
    /// 7. call `before_locate` with the live session and predicted display
    ///    time;
    /// 8. call `draw_eye` per eye, release the image and submit the projection
    ///    layer.
    ///
    /// `before_locate` is only called for frames that reached step 7 (a
    /// renderable frame with `should_render`, available/waited swapchain image
    /// and valid views). It is not called on skipped/non-rendered frames or
    /// session state transitions, so a hook failure cannot abort a skipped
    /// frame. Callers that keep edge latches should reset/re-arm them on
    /// [`FrameOutcome::Skipped`] and when focus changes; `VISIBLE` frames still
    /// call the hook so input and latches stay current, while
    /// [`EyeFrame::focused`] is `false` so the draw callback freezes gameplay
    /// actions.
    ///
    /// If the hook fails, the waited image is released (never released when
    /// the wait did not succeed), the frame is ended with no layers and the
    /// error is returned as [`XrGpuError::Input`].
    pub fn run_frame_with_hook<H, F>(
        &mut self,
        before_locate: H,
        draw_eye: F,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>,
    {
        let mut draw_eye = draw_eye;
        self.run_frame_inner(
            before_locate,
            |eyes, targets| {
                for (eye, target) in eyes.iter().zip(targets.iter()) {
                    draw_eye(eye, target)?;
                }
                Ok(())
            },
            |_: &[EyeFrame], _: &UiTarget<'_>| Ok(()),
            false,
            |_: &[EyeFrame]| None,
        )
    }

    /// Like [`Self::run_frame_with_hook`], but hands every located view and its swapchain
    /// target to `draw_views` in a single call instead of invoking a per-eye callback once
    /// per eye. Starling's `Game::render_with` builds one camera-relative `Frame` (geometry,
    /// HUD and screens) per frame and draws both eyes from that same frame with
    /// `Renderer::render_eye_to_view`, so it needs all eye targets at once.
    ///
    /// The hook and error/state semantics are identical to [`Self::run_frame_with_hook`]:
    /// events are polled, the session must be running in `FOCUSED`/`VISIBLE`, the swapchain
    /// image is acquired, waited and the GPU idled before views are located and the hook is
    /// called; `draw_views` receives the eyes in view order (`PRIMARY_MONO`: 1 view,
    /// `PRIMARY_STEREO`: 2 views with their distinct array layers). Any error aborts the
    /// waited image, closes the frame empty and is returned.
    pub fn run_frame_multi<H, F>(
        &mut self,
        before_locate: H,
        draw_views: F,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
    {
        self.run_frame_inner(
            before_locate,
            draw_views,
            |_: &[EyeFrame], _: &UiTarget<'_>| Ok(()),
            false,
            |_: &[EyeFrame]| None,
        )
    }

    /// Like [`Self::run_frame_multi`], and additionally drives the optional
    /// spatial UI quad layer installed with [`Self::set_ui_layer`]:
    /// acquires/waits the 2D UI swapchain image, invokes `draw_ui` with a
    /// [`UiTarget`], releases the image after a GPU-idle wait and submits the
    /// `CompositionLayerProjection` followed by the `CompositionLayerQuad`
    /// built from the installed [`UiQuadLayer`].
    ///
    /// The lifecycle and hook semantics are identical to
    /// [`Self::run_frame_multi`], with the UI path added after the hook
    /// succeeds (so skipped frames and frames whose views/hook fail never touch
    /// the UI swapchain):
    ///
    /// 1. poll events; reject a broken stereo swapchain, or a broken installed
    ///    UI layer, with [`XrGpuError::SwapchainState`] before waiting for a
    ///    frame;
    /// 2. skip (empty frame, no callbacks, no UI acquire) when the session is
    ///    not running or `should_render` is false / not `FOCUSED`/`VISIBLE`;
    /// 3. acquire/wait the stereo image (bounded `XR_TIMEOUT_EXPIRED` retries)
    ///    and wait GPU idle; locate/validate views; call `before_locate`;
    /// 4. if a UI layer is installed, acquire/wait the UI image with the same
    ///    bounded timeout policy and wait GPU idle on its swapchain (this also
    ///    happens in a `VISIBLE`/unfocused frame: the UI callback decides
    ///    from [`EyeFrame::focused`] whether to draw);
    /// 5. call `draw_views(&[EyeFrame], &[EyeTarget])` and then (using the
    ///    same located eye frames) `draw_ui(&[EyeFrame], &UiTarget)`; any
    ///    `Err` from either callback aborts the frame with empty layers and is
    ///    returned as [`XrGpuError::EyeDraw`] unless a swapchain became
    ///    unusable;
    /// 6. wait GPU idle for the swapchain images after both callbacks, release
    ///    the stereo and UI images, build the projection layer and (when a UI
    ///    image was rendered) the quad layer with
    ///    [`crate::ui_layer::build_ui_quad_layer`] from the installed layer,
    ///    its reference space (`STAGE`/`LOCAL` driver space or dedicated
    ///    `VIEW` space) and the UI swapchain (full-image sub-image, layer
    ///    flags and eye visibility from [`UiQuadLayer`]), then submit
    ///    `[projection, quad]` in that order so the UI composites over the
    ///    world. OpenXR composites the most recently released swapchain image,
    ///    so both images are released before the layers are built/submitted.
    ///
    /// Error handling: UI acquisition/waits/releases that break the UI
    /// swapchain return [`XrGpuError::SwapchainState`] after closing the frame
    /// with empty layers and never releasing a never-waited UI image; a stereo
    /// swapchain failure during those aborts takes precedence so the stereo
    /// swapchain can be recreated first. If building the quad layer fails
    /// validation after drawing (for example a mutated invalid pose), the frame
    /// is closed with the projection layer only and
    /// [`XrGpuError::UiLayer`] is returned. If no UI layer is installed this
    /// is identical to [`Self::run_frame_multi`].
    ///
    /// Runtime integration (`crates/horizon-client/src/game/runtime/vr.rs`):
    /// create the UI swapchain/quad layer once (see [`Self::set_ui_layer`])
    /// and call this instead of `run_frame_multi`, keeping `draw_views`
    /// unchanged for the eye render and rendering the HUD/screens into
    /// [`UiTarget::view`] in `draw_ui` (both callbacks receive the same eye
    /// frames so `draw_ui` can read the head pose/focus; for a `Stage`/`Local`
    /// pose update the panel pose via [`Self::ui_quad_layer_mut`] before the
    /// frame or inside the hook).
    pub fn run_frame_multi_ui<H, F, U>(
        &mut self,
        before_locate: H,
        draw_views: F,
        draw_ui: U,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
        U: FnMut(&[EyeFrame], &UiTarget<'_>) -> Result<(), String>,
    {
        self.run_frame_inner(
            before_locate,
            draw_views,
            draw_ui,
            true,
            |_: &[EyeFrame]| None,
        )
    }

    /// Like [`Self::run_frame_multi_ui`], with `shape_ui` called after the draw callbacks
    /// with the located eye frames to choose this frame's UI quad pose/size (for example a
    /// head-locked menu panel or a wrist HUD). Returning `None` keeps the installed layer.
    pub fn run_frame_multi_ui_with_pose<H, F, U, P>(
        &mut self,
        before_locate: H,
        draw_views: F,
        draw_ui: U,
        shape_ui: P,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
        U: FnMut(&[EyeFrame], &UiTarget<'_>) -> Result<(), String>,
        P: FnMut(&[EyeFrame]) -> Option<UiQuadLayer>,
    {
        self.run_frame_inner(before_locate, draw_views, draw_ui, true, shape_ui)
    }

    /// Pump pending OpenXR instance/session events without waiting for a frame.
    ///
    /// Used by callers whose activity is paused/suspended and are not presenting frames yet,
    /// so `EXITING`/`LOSS_PENDING`/instance loss and `READY`/`STOPPING` session transitions are
    /// still handled. Returns `Ok(Some(FrameOutcome::Exit))` when the session or instance is
    /// exiting/lost, `Ok(None)` otherwise.
    pub fn poll_session_events(&mut self) -> Result<Option<FrameOutcome>, XrGpuError> {
        self.poll_events_inner()
    }

    /// Shared event pump of [`Self::run_frame_inner`] and [`Self::poll_session_events`].
    fn poll_events_inner(&mut self) -> Result<Option<FrameOutcome>, XrGpuError> {
        loop {
            match self.instance.poll_event(&mut self.event_storage) {
                Ok(Some(openxr::Event::SessionStateChanged(changed))) => {
                    let state = changed.state();
                    log::info!("OpenXR session state: {state:?}");
                    self.session_state = state;
                    match state {
                        openxr::SessionState::READY => {
                            if !self.session_running {
                                self.session.session.begin(self.view_config)?;
                                self.session_running = true;
                            }
                            // Reapply the requested display refresh profile on
                            // the initial READY and again after every resume
                            // (STOPPING -> READY). Non-fatal: a warning is
                            // logged if the runtime refuses it.
                            self.reapply_refresh_rate();
                        }
                        openxr::SessionState::STOPPING => {
                            if self.session_running {
                                self.session.session.end()?;
                                self.session_running = false;
                            }
                        }
                        openxr::SessionState::EXITING => {
                            log::info!("OpenXR session exiting");
                            return Ok(Some(FrameOutcome::Exit));
                        }
                        openxr::SessionState::LOSS_PENDING => {
                            log::warn!("OpenXR session loss pending");
                            return Ok(Some(FrameOutcome::Exit));
                        }
                        _ => {}
                    }
                }
                Ok(Some(openxr::Event::InstanceLossPending(_))) => {
                    log::warn!("OpenXR instance loss pending");
                    return Ok(Some(FrameOutcome::Exit));
                }
                Ok(Some(openxr::Event::EventsLost(lost))) => {
                    log::warn!("lost {} OpenXR events", lost.lost_event_count());
                }
                Ok(Some(_)) => {}
                Ok(None) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Shared implementation of [`Self::run_frame_with_hook`],
    /// [`Self::run_frame_multi`] and [`Self::run_frame_multi_ui`]: one
    /// event-pump/frame-acquire/locate path handing all views (and, when
    /// `use_ui_layer` and a UI layer is installed, the UI target) to the
    /// callbacks.
    fn run_frame_inner<H, F, U, P>(
        &mut self,
        mut before_locate: H,
        mut draw_views: F,
        mut draw_ui: U,
        use_ui_layer: bool,
        mut shape_ui: P,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
        U: FnMut(&[EyeFrame], &UiTarget<'_>) -> Result<(), String>,
        P: FnMut(&[EyeFrame]) -> Option<UiQuadLayer>,
    {
        if let Some(outcome) = self.poll_events_inner()? {
            return Ok(outcome);
        }

        // A broken swapchain must fail before xrWaitFrame/xrBeginFrame/
        // xrLocateViews so the caller can recreate it without blocking.
        if !self.swapchain.is_usable() {
            return Err(self.swapchain.broken_error());
        }
        let ui_requested = use_ui_layer && self.ui_layer.is_some();
        if ui_requested && !self.ui_layer_is_usable() {
            return Err(ui_swapchain_broken_error());
        }
        if !self.session_running {
            return Ok(FrameOutcome::Skipped);
        }

        let frame_state = self.session.frame_waiter.wait()?;
        self.session.frame_stream.begin()?;

        let predicted_display_time = frame_state.predicted_display_time;
        let focused = self.session_state == openxr::SessionState::FOCUSED;
        if !frame_state.should_render || !state_allows_render(self.session_state) {
            self.end_empty_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }

        let image_index = match self.swapchain.acquire_image() {
            Ok(index) => index,
            Err(error) => {
                self.end_empty_frame_best_effort(predicted_display_time);
                return Err(self.normalize_swapchain_error("xrAcquireSwapchainImage", error));
            }
        };
        match wait_image_bounded(|timeout| self.swapchain.wait_image(timeout)) {
            BoundedWait::Ready => {}
            BoundedWait::TimeoutExpired { attempts, elapsed } => {
                log::error!(
                    "xrWaitSwapchainImage returned XR_TIMEOUT_EXPIRED {attempts} time(s) over {elapsed:?} despite Duration::INFINITE; marking the swapchain unusable and aborting the frame"
                );
                // The image is only acquired, never waited: do NOT call
                // release_image (OpenXR forbids releasing a non-waited
                // image). Mark the swapchain broken and close the frame
                // empty; the caller recreates the swapchain.
                self.swapchain.mark_broken();
                self.end_empty_frame_best_effort(predicted_display_time);
                return Err(self.swapchain.broken_error());
            }
            BoundedWait::Error(error) => {
                // The wait did not succeed: never release the image, and
                // end the frame empty. A failed wait marks the swapchain
                // broken; surface `SwapchainState` so callers recreate it.
                self.end_empty_frame_best_effort(predicted_display_time);
                return Err(self.normalize_swapchain_error("xrWaitSwapchainImage", error));
            }
        }

        if let Err(error) = self.swapchain.wait_gpu_idle() {
            if let Err(release_error) = self.abort_waited_frame(predicted_display_time) {
                log::error!(
                    "xrReleaseSwapchainImage failed after GPU idle wait error: {release_error}"
                );
            }
            return Err(self.normalize_swapchain_error("waiting for GPU idle", error));
        }

        let (view_flags, views) = match self.session.session.locate_views(
            self.view_config,
            predicted_display_time,
            &self.space,
        ) {
            Ok(result) => result,
            Err(error) => {
                log::warn!("xrLocateViews failed: {error}");
                self.abort_waited_frame(predicted_display_time)?;
                return Ok(FrameOutcome::Skipped);
            }
        };
        if views.len() != self.view_count {
            log::warn!(
                "xrLocateViews returned {} views (expected {} for {:?})",
                views.len(),
                self.view_count,
                self.view_config
            );
            self.abort_waited_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }
        if !view_flags.contains(
            openxr::ViewStateFlags::ORIENTATION_VALID | openxr::ViewStateFlags::POSITION_VALID,
        ) {
            log::debug!("view pose invalid ({view_flags:?}); skipping frame");
            self.abort_waited_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }

        if let Err(error) = before_locate(&self.session.session, predicted_display_time) {
            // The image was waited successfully, so release it after mapping
            // the hook failure to `XrGpuError::Input`; if the release itself
            // fails, log it (the swapchain becomes Broken).
            if let Err(release_error) = self.abort_waited_frame(predicted_display_time) {
                log::error!(
                    "xrReleaseSwapchainImage failed after input hook error: {release_error}"
                );
            }
            let hook_error = XrGpuError::Input(error.to_string());
            if !self.swapchain.is_usable() {
                log::error!(
                    "{hook_error}; releasing the swapchain image failed and marked it unusable"
                );
                return Err(self.swapchain.broken_error());
            }
            return Err(hook_error);
        }

        self.eyes.clear();
        for eye_index in 0..self.view_count {
            let view = &views[eye_index];
            self.eyes.push(EyeFrame {
                index: eye_index,
                pose: pose_from_openxr(&view.pose),
                fov: fov_from_openxr(&view.fov),
                pose_xr: view.pose,
                fov_xr: view.fov,
                focused,
            });
        }
        let mut ui_waited_index: Option<u32> = None;
        if ui_requested {
            let acquire_result = self
                .ui_layer
                .as_mut()
                .expect("UI layer active")
                .swapchain
                .acquire_image();
            let ui_acquire = match acquire_result {
                Ok(index) => index,
                Err(error) => {
                    let ui_error =
                        self.normalize_ui_swapchain_error("UI xrAcquireSwapchainImage", error);
                    let error = self.abort_stereo_after_error(
                        predicted_display_time,
                        ui_error,
                        "UI image acquire error",
                    );
                    return Err(error);
                }
            };
            let ui_wait_result = {
                let ui = self.ui_layer.as_mut().expect("UI layer active");
                wait_image_bounded(|timeout| ui.swapchain.wait_image(timeout))
            };
            match ui_wait_result {
                BoundedWait::Ready => {}
                BoundedWait::TimeoutExpired { attempts, elapsed } => {
                    log::error!(
                        "UI xrWaitSwapchainImage returned XR_TIMEOUT_EXPIRED {attempts} time(s) over {elapsed:?} despite Duration::INFINITE; marking the UI swapchain unusable and aborting the frame"
                    );
                    if let Some(ui) = self.ui_layer.as_mut() {
                        ui.mark_broken();
                    }
                    // The UI image was only acquired, never waited: never
                    // release it; abort the waited stereo image and close empty.
                    let error = self.abort_stereo_after_error(
                        predicted_display_time,
                        ui_swapchain_broken_error(),
                        "UI wait timeout",
                    );
                    return Err(error);
                }
                BoundedWait::Error(error) => {
                    let ui_error =
                        self.normalize_ui_swapchain_error("UI xrWaitSwapchainImage", error);
                    let error = self.abort_stereo_after_error(
                        predicted_display_time,
                        ui_error,
                        "UI wait error",
                    );
                    return Err(error);
                }
            }
            // Wait for prior GPU work (same wgpu device) before the UI image
            // is used by the callback or released.
            let ui_idle_error = self
                .ui_layer
                .as_ref()
                .and_then(|ui| ui.swapchain.wait_gpu_idle().err());
            if let Some(error) = ui_idle_error {
                log::error!("waiting for GPU idle on the UI swapchain failed: {error}");
                if let Some(ui) = self.ui_layer.as_mut() {
                    ui.mark_broken();
                }
                // GPU work may still reference the waited UI image: do not
                // release it; abort the stereo image safely and close empty.
                let error = self.abort_stereo_after_error(
                    predicted_display_time,
                    ui_swapchain_broken_error(),
                    "UI GPU idle wait error",
                );
                return Err(error);
            }
            ui_waited_index = Some(ui_acquire);
        }
        let ui_waited = ui_waited_index.is_some();

        // PRIMARY_MONO has one view and PRIMARY_STEREO two (`expected_view_count` rejects the
        // rest), so the per-eye targets fit in stack slots and need no per-frame Vec allocation.
        debug_assert!(self.view_count <= 2);
        let target0 = eye_target(&self.swapchain, image_index, self.view_config, 0);
        let draw_result = match target0 {
            Err(error) => Err(error.to_string()),
            Ok(target0) => {
                if self.view_count > 1 {
                    match eye_target(&self.swapchain, image_index, self.view_config, 1) {
                        Ok(target1) => {
                            let targets = [target0, target1];
                            invoke_draw_callbacks(
                                &self.eyes,
                                &targets[..self.view_count],
                                self.ui_layer.as_ref(),
                                ui_waited_index,
                                &mut draw_views,
                                &mut draw_ui,
                            )
                        }
                        Err(error) => Err(error.to_string()),
                    }
                } else {
                    let targets = [target0];
                    invoke_draw_callbacks(
                        &self.eyes,
                        &targets[..self.view_count],
                        self.ui_layer.as_ref(),
                        ui_waited_index,
                        &mut draw_views,
                        &mut draw_ui,
                    )
                }
            }
        };
        if let Err(message) = draw_result {
            let abort_result = if ui_waited {
                self.abort_waited_pair(predicted_display_time)
            } else {
                self.abort_waited_frame(predicted_display_time)
            };
            if let Err(release_error) = abort_result {
                log::error!("aborting the frame after draw callback error failed: {release_error}");
                return Err(release_error);
            }
            return Err(XrGpuError::EyeDraw(message));
        }

        if ui_requested && let Some(layer) = shape_ui(&self.eyes) {
            if let Some(ui) = self.ui_layer.as_mut()
                && layer
                    .validate_for_swapchain(ui.swapchain.width(), ui.swapchain.height())
                    .is_ok()
            {
                ui.layer = layer;
            }
        }

        // The draw callbacks must have finished all GPU work into the waited
        // swapchain images before they are released; wait here as well as
        // before the callbacks so a callback that only submits work cannot
        // race `xrReleaseSwapchainImage`.
        if let Err(error) = self.wait_gpu_idle_after_draw(ui_waited) {
            log::error!("waiting for GPU idle after the draw callbacks failed: {error}");
            // GPU work may still reference the waited images: mark the
            // swapchains unusable without releasing either image, close empty.
            self.swapchain.mark_broken();
            if ui_waited && let Some(ui) = self.ui_layer.as_mut() {
                ui.mark_broken();
            }
            self.end_empty_frame_best_effort(predicted_display_time);
            return Err(self.normalize_swapchain_error("post-draw GPU idle wait", error));
        }

        if let Err(error) = self.release_waited_images(ui_waited) {
            // Always close the begun frame with no layers, even when releasing
            // an image failed.
            self.end_empty_frame_best_effort(predicted_display_time);
            return Err(error);
        }

        let (width, height) = self.view_size;
        let rect = openxr::Rect2Di {
            offset: openxr::Offset2Di { x: 0, y: 0 },
            extent: openxr::Extent2Di {
                width: width as i32,
                height: height as i32,
            },
        };
        // `view_count` is validated to 1 (mono) or 2 (stereo); keep the projection views on
        // the stack so a rendered frame does not allocate a Vec at 72/90 Hz.
        debug_assert!(self.view_count <= 2);
        let layer_view = |eye_index: usize| {
            let view = &views[eye_index];
            let eye = &self.eyes[eye_index];
            openxr::CompositionLayerProjectionView::new()
                .pose(view.pose)
                .fov(fov_to_openxr(eye.fov))
                .sub_image(
                    openxr::SwapchainSubImage::new()
                        .swapchain(self.swapchain.handle())
                        .image_array_index(eye_layer_index(self.view_config, eye_index))
                        .image_rect(rect),
                )
        };
        let second_eye = usize::from(self.view_count > 1);
        let layer_views = [layer_view(0), layer_view(second_eye)];
        let projection = openxr::CompositionLayerProjection::new()
            .space(&self.space)
            .views(&layer_views[..self.view_count]);
        let layer_plan = FrameLayerPlan::for_frame(ui_waited_index.is_some());
        debug_assert_eq!(layer_plan.includes_ui_quad(), ui_waited_index.is_some());
        let ui_quad = if layer_plan.includes_ui_quad() {
            let ui = self.ui_layer.as_ref().expect("UI layer active");
            let space = ui.reference_space(&self.space);
            match build_ui_quad_layer(&ui.layer, space, &ui.swapchain) {
                Ok(quad) => Some(quad),
                Err(error) => {
                    log::error!(
                        "building the UI quad layer failed after drawing: {error}; closing the frame with the projection layer only"
                    );
                    let layers: [&openxr::CompositionLayerBase<'_, openxr::Vulkan>; 1] =
                        [&projection];
                    self.session.frame_stream.end(
                        predicted_display_time,
                        self.blend_mode,
                        &layers,
                    )?;
                    return Err(XrGpuError::UiLayer(error));
                }
            }
        } else {
            None
        };
        match (layer_plan, ui_quad.as_ref()) {
            (FrameLayerPlan::ProjectionAndUiQuad, Some(quad)) => {
                // Projection first, UI quad second: OpenXR composites layers in
                // array order, so the UI draws over the world.
                let layers: [&openxr::CompositionLayerBase<'_, openxr::Vulkan>; 2] =
                    [&projection, quad];
                self.session
                    .frame_stream
                    .end(predicted_display_time, self.blend_mode, &layers)?;
            }
            _ => {
                let layers: [&openxr::CompositionLayerBase<'_, openxr::Vulkan>; 1] = [&projection];
                self.session
                    .frame_stream
                    .end(predicted_display_time, self.blend_mode, &layers)?;
            }
        }
        Ok(FrameOutcome::Rendered)
    }

    /// If a swapchain operation left the swapchain unusable, surface
    /// [`XrGpuError::SwapchainState`] (via [`XrStereoSwapchain::broken_error`])
    /// so callers recreate it, preserving an already-detailed `SwapchainState`.
    fn normalize_swapchain_error(&self, operation: &str, error: XrGpuError) -> XrGpuError {
        normalize_swapchain_failure(self.swapchain.is_usable(), operation, error, || {
            self.swapchain.broken_error()
        })
    }

    /// Like [`Self::normalize_swapchain_error`] for the installed UI
    /// swapchain: preserve an existing `SwapchainState`, otherwise map a
    /// failure that left the UI swapchain unusable to a recoverable
    /// [`XrGpuError::SwapchainState`].
    fn normalize_ui_swapchain_error(&self, operation: &str, error: XrGpuError) -> XrGpuError {
        if self.ui_layer_is_usable() {
            return error;
        }
        if matches!(&error, XrGpuError::SwapchainState(_)) {
            return error;
        }
        log::error!("{operation} failed and marked the UI swapchain unusable: {error}");
        ui_swapchain_broken_error()
    }

    /// Abort a frame containing a waited stereo image after a UI-path failure:
    /// wait GPU idle, release the stereo image and close the frame empty. If
    /// releasing the stereo image also fails, report its broken swapchain
    /// error instead of `original` so the caller recreates it.
    fn abort_stereo_after_error(
        &mut self,
        display_time: openxr::Time,
        original: XrGpuError,
        context: &str,
    ) -> XrGpuError {
        if let Err(release_error) = self.abort_waited_frame(display_time) {
            log::error!("xrReleaseSwapchainImage failed after {context}: {release_error}");
        }
        if !self.swapchain.is_usable() {
            log::error!(
                "{original}; releasing the stereo swapchain image failed and marked it unusable"
            );
            return self.swapchain.broken_error();
        }
        original
    }

    /// Wait for all GPU work submitted by the draw callbacks to finish on both
    /// waited swapchains before either image is released.
    fn wait_gpu_idle_after_draw(&self, ui_waited: bool) -> Result<(), XrGpuError> {
        self.swapchain.wait_gpu_idle()?;
        if ui_waited && let Some(ui) = self.ui_layer.as_ref() {
            ui.swapchain.wait_gpu_idle()?;
        }
        Ok(())
    }

    /// Release the waited stereo image and (when `ui_waited`) the waited UI
    /// image after a successful GPU-idle wait. Both releases are attempted even
    /// if the first fails; a failed release marks its swapchain unusable and is
    /// returned as [`XrGpuError::SwapchainState`].
    fn release_waited_images(&mut self, ui_waited: bool) -> Result<(), XrGpuError> {
        let stereo_release = self.swapchain.release_image();
        let ui_release = if ui_waited {
            self.ui_layer
                .as_mut()
                .map(|ui| ui.swapchain.release_image())
        } else {
            None
        };
        if let Err(error) = stereo_release {
            log::error!("xrReleaseSwapchainImage failed: {error}");
            return Err(self.normalize_swapchain_error("xrReleaseSwapchainImage", error));
        }
        if let Some(Err(error)) = ui_release {
            log::error!("UI xrReleaseSwapchainImage failed: {error}");
            return Err(self.normalize_ui_swapchain_error("UI xrReleaseSwapchainImage", error));
        }
        Ok(())
    }

    /// Abort a frame whose stereo and UI images were both successfully waited:
    /// wait GPU idle for both swapchains, release both images, and close the
    /// frame empty. If either GPU-idle wait fails, neither image is released,
    /// both swapchains are marked unusable, the frame is closed empty and
    /// [`XrGpuError::SwapchainState`] is returned. Any release failure is
    /// returned after both releases were attempted and the frame was closed.
    fn abort_waited_pair(&mut self, display_time: openxr::Time) -> Result<(), XrGpuError> {
        if let Err(error) = self.swapchain.wait_gpu_idle() {
            log::error!(
                "waiting for GPU idle before aborting the stereo+UI frame failed: {error}; marking both swapchains unusable without releasing either image"
            );
            self.swapchain.mark_broken();
            if let Some(ui) = self.ui_layer.as_mut() {
                ui.mark_broken();
            }
            self.end_empty_frame_best_effort(display_time);
            return Err(self.swapchain.broken_error());
        }
        let ui_idle_error = self
            .ui_layer
            .as_ref()
            .and_then(|ui| ui.swapchain.wait_gpu_idle().err());
        if let Some(error) = ui_idle_error {
            log::error!(
                "waiting for GPU idle on the UI swapchain before aborting the frame failed: {error}; marking both swapchains unusable without releasing either image"
            );
            self.swapchain.mark_broken();
            if let Some(ui) = self.ui_layer.as_mut() {
                ui.mark_broken();
            }
            self.end_empty_frame_best_effort(display_time);
            return Err(ui_swapchain_broken_error());
        }
        let stereo_release = self.swapchain.release_image();
        let ui_release = self
            .ui_layer
            .as_mut()
            .map(|ui| ui.swapchain.release_image());
        self.end_empty_frame_best_effort(display_time);
        if let Err(error) = stereo_release {
            log::error!("xrReleaseSwapchainImage failed while aborting the frame: {error}");
            return Err(self.normalize_swapchain_error("xrReleaseSwapchainImage", error));
        }
        if let Some(Err(error)) = ui_release {
            log::error!("UI xrReleaseSwapchainImage failed while aborting the frame: {error}");
            return Err(self.normalize_ui_swapchain_error("UI xrReleaseSwapchainImage", error));
        }
        Ok(())
    }

    /// Abort a frame whose swapchain image was successfully waited: wait for
    /// any GPU work the callback may have submitted (successful or not), release
    /// the image (required for state to return to Idle) and end the frame
    /// empty. Returns any release error while still closing the frame.
    ///
    /// If the GPU idle wait fails, GPU work may still reference the image, so
    /// it is not released: the swapchain is marked unusable, the frame is still
    /// closed empty, and [`XrGpuError::SwapchainState`] is returned so the
    /// caller recreates the swapchain.
    fn abort_waited_frame(&mut self, display_time: openxr::Time) -> Result<(), XrGpuError> {
        if let Err(error) = self.swapchain.wait_gpu_idle() {
            log::error!(
                "waiting for GPU idle before releasing the swapchain image failed: {error}; marking the swapchain unusable without releasing the image"
            );
            self.swapchain.mark_broken();
            self.end_empty_frame_best_effort(display_time);
            return Err(self.swapchain.broken_error());
        }
        let release_result = self.swapchain.release_image();
        self.end_empty_frame_best_effort(display_time);
        release_result
    }

    fn end_empty_frame(&mut self, display_time: openxr::Time) -> Result<(), XrGpuError> {
        self.session
            .frame_stream
            .end(display_time, self.blend_mode, &[])?;
        Ok(())
    }

    /// Best-effort empty `xrEndFrame` for an error path: the frame is always
    /// closed, and any secondary end error is logged without hiding the
    /// original failure.
    fn end_empty_frame_best_effort(&mut self, display_time: openxr::Time) {
        if let Err(error) = self.end_empty_frame(display_time) {
            log::error!("xrEndFrame (empty) failed while aborting an XR frame: {error}");
        }
    }
}

/// Starling-compatible per-eye view and projection matrices for one OpenXR eye.
///
/// `pose` is the OpenXR view pose `stage_from_eye`: the eye's pose in the
/// reference space (`stage` or `local`) returned by `xrLocateViews` as
/// [`EyeFrame::pose`]. OpenXR uses a right-handed convention with `-Z` forward
/// and `+Y` up. The returned view matrix is
/// `view_world = inverse(stage_from_eye)` (also `eye_from_stage`): it maps a
/// point in the OpenXR reference space into eye space.
///
/// That is **not** directly a game-world view when the game world is not the
/// OpenXR stage. For Starling's `View::view` the caller must account for the
/// stage placement (`world_from_stage`, see
/// [`horizon_xr::math::world_from_stage`]): compose the head pose in world space
/// (`head_world = world_from_stage * stage_from_eye`) and use
/// `inverse(head_world) = view_world * inverse(world_from_stage)` (equivalently
/// transform a world point into stage space, or subtract/rotate the camera
/// position/orientation, before applying this view).
///
/// The projection is the asymmetric reversed-Z perspective that
/// `Renderer::render_eye` expects in `View::projection`
/// (`glam::Mat4::perspective_rh(fov, aspect, far, near)` convention). The
/// caller builds `View { view, projection, aspect, tan_half_fov }`.
pub fn starling_eye_matrices(
    pose: horizon_xr::math::Pose,
    fov: horizon_xr::math::Fov,
    near: f32,
    far: f32,
) -> (glam::Mat4, glam::Mat4) {
    (
        horizon_xr::math::eye_view(pose),
        horizon_xr::math::asymmetric_projection(fov, near, far),
    )
}

#[cfg(test)]
mod starling_lens_tests {
    use super::*;
    use glam::{Quat, Vec3};

    #[test]
    fn symmetric_openxr_fov_matches_starlings_world_projection() {
        let fov_y = 70.0f32.to_radians();
        let aspect = 16.0 / 9.0;
        let fov = horizon_xr::math::Fov::symmetric(fov_y, aspect);
        let (view, projection) =
            starling_eye_matrices(horizon_xr::math::Pose::IDENTITY, fov, 0.05, 512.0);
        assert_eq!(view, glam::Mat4::IDENTITY);
        let expected = glam::Mat4::perspective_rh(fov_y, aspect, 512.0, 0.05);
        for (got, want) in projection
            .to_cols_array()
            .iter()
            .zip(expected.to_cols_array().iter())
        {
            assert!((got - want).abs() < 1e-5, "{got} vs {want}");
        }
    }

    #[test]
    fn non_identity_eye_pose_view_maps_stage_and_world_points() {
        let stage_from_eye = horizon_xr::math::Pose::new(
            Vec3::new(1.5, 1.7, -2.25),
            Quat::from_rotation_y(0.8) * Quat::from_rotation_x(-0.25),
        );
        let fov = horizon_xr::math::Fov::symmetric(70f32.to_radians(), 1.0);
        let (view, _projection) = starling_eye_matrices(stage_from_eye, fov, 0.05, 512.0);

        // The returned matrix is inverse(stage_from_eye): points placed in
        // stage space by the pose map back to their eye-space coordinates.
        for eye_point in [
            Vec3::ZERO,
            Vec3::new(0.25, -0.1, -2.0),
            Vec3::new(-1.0, 0.5, -4.0),
        ] {
            let stage_point = stage_from_eye.transform_point(eye_point);
            let eye_again = view.transform_point3(stage_point);
            assert!(
                (eye_again - eye_point).length() < 1e-5,
                "{eye_again:?} != {eye_point:?}"
            );
        }

        // OpenXR forward is -Z in eye space.
        let ahead_stage = stage_from_eye.transform_point(Vec3::new(0.0, 0.0, -1.0));
        let ahead_eye = view.transform_point3(ahead_stage);
        assert!((ahead_eye - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-5);

        // For a game world placed by `world_from_stage`, the caller combines
        // the view with inverse(world_from_stage), i.e. inverse(head_world).
        let world_from_stage = horizon_xr::math::world_from_stage(0.6, Vec3::new(10.0, 64.0, -5.0));
        let world_point = Vec3::new(11.0, 65.0, -6.0);
        let stage_point = world_from_stage.inverse().transform_point(world_point);
        let eye_via_view = view.transform_point3(stage_point);
        let head_world = world_from_stage * stage_from_eye;
        let eye_via_head_inverse = head_world.inverse().transform_point(world_point);
        assert!(
            (eye_via_view - eye_via_head_inverse).length() < 1e-4,
            "{eye_via_view:?} != {eye_via_head_inverse:?}"
        );

        let expected = horizon_xr::math::eye_view(stage_from_eye);
        assert_eq!(view, expected);
    }
}

#[cfg(test)]
mod view_config_tests {
    use super::*;

    #[test]
    fn stereo_requires_two_layers_and_mono_uses_one_layer() {
        assert_eq!(
            validate_swapchain_for_view_config(openxr::ViewConfigurationType::PRIMARY_STEREO, 2)
                .unwrap(),
            2
        );
        assert_eq!(
            validate_swapchain_for_view_config(openxr::ViewConfigurationType::PRIMARY_MONO, 1)
                .unwrap(),
            1
        );
        let error =
            validate_swapchain_for_view_config(openxr::ViewConfigurationType::PRIMARY_STEREO, 1)
                .expect_err(
                    "stereo with a single layer would let the right eye overwrite the left",
                );
        assert!(matches!(error, XrGpuError::InvalidViewConfiguration { .. }));
        assert!(error.to_string().contains("array_size"));

        assert_eq!(
            eye_layer_index(openxr::ViewConfigurationType::PRIMARY_STEREO, 0),
            0
        );
        assert_eq!(
            eye_layer_index(openxr::ViewConfigurationType::PRIMARY_STEREO, 1),
            1
        );
        assert_eq!(
            eye_layer_index(openxr::ViewConfigurationType::PRIMARY_MONO, 0),
            0
        );
    }

    #[test]
    fn visible_and_focused_render_but_other_states_skip() {
        assert!(state_allows_render(openxr::SessionState::FOCUSED));
        assert!(state_allows_render(openxr::SessionState::VISIBLE));
        for state in [
            openxr::SessionState::UNKNOWN,
            openxr::SessionState::IDLE,
            openxr::SessionState::READY,
            openxr::SessionState::SYNCHRONIZED,
            openxr::SessionState::STOPPING,
            openxr::SessionState::LOSS_PENDING,
            openxr::SessionState::EXITING,
        ] {
            assert!(!state_allows_render(state), "{state:?} must skip rendering");
        }
    }

    #[test]
    fn wait_timeout_retry_is_bounded_by_attempts_and_wall_clock() {
        assert_eq!(
            wait_timeout_retry(1, Duration::ZERO),
            WaitTimeoutRetry::Retry
        );
        assert_eq!(
            wait_timeout_retry(MAX_WAIT_IMAGE_TIMEOUTS - 1, Duration::from_millis(1)),
            WaitTimeoutRetry::Retry
        );
        assert_eq!(
            wait_timeout_retry(MAX_WAIT_IMAGE_TIMEOUTS, Duration::ZERO),
            WaitTimeoutRetry::GiveUp
        );
        assert_eq!(
            wait_timeout_retry(1, WAIT_IMAGE_TIMEOUT_BUDGET),
            WaitTimeoutRetry::GiveUp
        );
        assert_eq!(
            wait_timeout_retry(
                MAX_WAIT_IMAGE_TIMEOUTS,
                WAIT_IMAGE_TIMEOUT_BUDGET + Duration::from_secs(1)
            ),
            WaitTimeoutRetry::GiveUp
        );
    }

    #[test]
    fn composition_layer_fov_matches_sanitized_eye_fov() {
        let invalid = openxr::Fovf {
            angle_left: f32::NAN,
            angle_right: 99.0,
            angle_up: 0.7,
            angle_down: -0.6,
        };
        let sanitized = fov_from_openxr(&invalid);
        let layer_fov = fov_to_openxr(sanitized);
        assert_eq!(layer_fov, fov_to_openxr(fov_from_openxr(&invalid)));
        assert!(layer_fov.angle_left.is_finite());
        assert!(layer_fov.angle_right.is_finite());
        assert!(layer_fov.angle_left < layer_fov.angle_right);
        assert_eq!(layer_fov.angle_up, 0.7);
        assert_eq!(layer_fov.angle_down, -0.6);

        let valid = openxr::Fovf {
            angle_left: -0.8,
            angle_right: 0.9,
            angle_up: 0.75,
            angle_down: -0.7,
        };
        let valid_layer = fov_to_openxr(fov_from_openxr(&valid));
        assert_eq!(valid_layer, valid);
    }

    #[test]
    fn rejected_refresh_rate_keeps_previous_remembered_state() {
        assert_eq!(next_requested_refresh_rate(None, &Ok(72.0)), Some(72.0));
        assert_eq!(
            next_requested_refresh_rate(Some(72.0), &Ok(90.0)),
            Some(90.0)
        );
        let rejected = Err(XrGpuError::GraphicsUnavailable("refused".into()));
        assert_eq!(
            next_requested_refresh_rate(Some(72.0), &rejected),
            Some(72.0)
        );
        assert_eq!(next_requested_refresh_rate(None, &rejected), None);
    }

    #[test]
    fn broken_swapchain_error_normalization_covers_acquire_image_errors() {
        let broken = || XrGpuError::SwapchainState("swapchain broken".into());

        // First failure leaves the swapchain Broken and acquire_image returns
        // ImageIndexOutOfRange: must be normalized to SwapchainState.
        let error = XrGpuError::ImageIndexOutOfRange { index: 5, count: 2 };
        let normalized =
            normalize_swapchain_failure(false, "xrAcquireSwapchainImage", error, broken);
        assert!(matches!(normalized, XrGpuError::SwapchainState(_)));

        // Usable swapchain keeps the original error.
        let error = XrGpuError::ImageIndexOutOfRange { index: 5, count: 2 };
        let preserved = normalize_swapchain_failure(true, "xrAcquireSwapchainImage", error, || {
            XrGpuError::SwapchainState("unused".into())
        });
        assert!(matches!(
            preserved,
            XrGpuError::ImageIndexOutOfRange { index: 5, count: 2 }
        ));

        // Detailed SwapchainState errors are preserved as-is.
        let detailed = normalize_swapchain_failure(
            false,
            "xrAcquireSwapchainImage",
            XrGpuError::SwapchainState("detail".into()),
            || XrGpuError::SwapchainState("generic".into()),
        );
        match detailed {
            XrGpuError::SwapchainState(message) => assert_eq!(message, "detail"),
            other => panic!("expected SwapchainState, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod ui_layer_driver_tests {
    use super::*;
    use crate::ui_layer::{UiSpaceSource, UiSubImage, UiSwapchainSource};
    use openxr::sys::Handle as _;
    use openxr::{CompositionLayerFlags, EyeVisibility};

    const FAKE_SPACE_HANDLE: u64 = 0x1111;
    const FAKE_SWAPCHAIN_HANDLE: u64 = 0x2222;

    struct FakeSpace {
        raw_handle: u64,
    }

    impl UiSpaceSource for FakeSpace {
        fn attach_space<'a>(
            &'a self,
            quad: openxr::CompositionLayerQuad<'a, openxr::Vulkan>,
        ) -> openxr::CompositionLayerQuad<'a, openxr::Vulkan> {
            let mut raw = *quad.as_raw();
            raw.space = openxr::sys::Space::from_raw(self.raw_handle);
            // SAFETY: test-only sentinel handle; only inspected through
            // `as_raw()`, never passed to OpenXR.
            unsafe { openxr::CompositionLayerQuad::from_raw(raw) }
        }
    }

    struct FakeSwapchain {
        width: u32,
        height: u32,
        array_size: u32,
        raw_handle: u64,
    }

    impl UiSwapchainSource for FakeSwapchain {
        fn width(&self) -> u32 {
            self.width
        }

        fn height(&self) -> u32 {
            self.height
        }

        fn array_size(&self) -> u32 {
            self.array_size
        }

        fn attach_sub_image<'a>(
            &'a self,
            sub_image: &UiSubImage,
        ) -> openxr::SwapchainSubImage<'a, openxr::Vulkan> {
            let raw = openxr::sys::SwapchainSubImage {
                swapchain: openxr::sys::Swapchain::from_raw(self.raw_handle),
                image_rect: sub_image.image_rect(),
                image_array_index: sub_image.image_array_index(),
            };
            // SAFETY: test-only sentinel handle; only inspected through
            // `as_raw()`, never passed to OpenXR.
            unsafe { openxr::SwapchainSubImage::from_raw(raw) }
        }
    }

    #[test]
    fn frame_layer_plan_orders_projection_before_optional_ui_quad() {
        let projection_only = FrameLayerPlan::for_frame(false);
        assert_eq!(projection_only, FrameLayerPlan::ProjectionOnly);
        assert!(!projection_only.includes_ui_quad());
        assert_eq!(projection_only.order(), &[FrameLayerKind::Projection]);

        let with_ui = FrameLayerPlan::for_frame(true);
        assert_eq!(with_ui, FrameLayerPlan::ProjectionAndUiQuad);
        assert!(with_ui.includes_ui_quad());
        assert_eq!(
            with_ui.order(),
            &[FrameLayerKind::Projection, FrameLayerKind::UiQuad]
        );
        assert_eq!(with_ui.order()[0], FrameLayerKind::Projection);
        assert_eq!(with_ui.order()[1], FrameLayerKind::UiQuad);
    }

    #[test]
    fn ui_space_resolution_uses_driver_stage_local_or_dedicated_view() {
        assert_eq!(
            resolve_ui_space(UiQuadSpace::Stage, false).unwrap(),
            UiSpacePlacement::DriverReferenceSpace
        );
        assert_eq!(
            resolve_ui_space(UiQuadSpace::Local, true).unwrap(),
            UiSpacePlacement::DriverReferenceSpace
        );
        assert_eq!(
            resolve_ui_space(UiQuadSpace::View, false).unwrap(),
            UiSpacePlacement::ViewReferenceSpace
        );
        assert_eq!(
            resolve_ui_space(UiQuadSpace::View, true).unwrap(),
            UiSpacePlacement::ViewReferenceSpace
        );
        assert!(matches!(
            resolve_ui_space(UiQuadSpace::Stage, true),
            Err(XrGpuError::UiSpaceMismatch {
                requested: UiQuadSpace::Stage,
                driver: UiQuadSpace::Local,
            })
        ));
        assert!(matches!(
            resolve_ui_space(UiQuadSpace::Local, false),
            Err(XrGpuError::UiSpaceMismatch {
                requested: UiQuadSpace::Local,
                driver: UiQuadSpace::Stage,
            })
        ));
    }

    #[test]
    fn ui_quad_layer_preserves_flags_visibility_and_full_image_sub_image() {
        let layer = UiQuadLayer::from_quat_pos(1.6, 0.9, [0.0, 0.0, 0.0, 1.0], [0.5, 1.4, -1.8])
            .unwrap()
            .with_layer_flags(
                CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
                    | CompositionLayerFlags::UNPREMULTIPLIED_ALPHA,
            )
            .with_eye_visibility(EyeVisibility::LEFT);
        let space = FakeSpace {
            raw_handle: FAKE_SPACE_HANDLE,
        };
        let swapchain = FakeSwapchain {
            width: 1280,
            height: 720,
            array_size: 1,
            raw_handle: FAKE_SWAPCHAIN_HANDLE,
        };
        let quad = build_ui_quad_layer(&layer, &space, &swapchain).unwrap();
        let raw = quad.as_raw();
        assert_eq!(raw.ty, openxr::sys::StructureType::COMPOSITION_LAYER_QUAD);
        assert_eq!(
            raw.layer_flags,
            CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
                | CompositionLayerFlags::UNPREMULTIPLIED_ALPHA
        );
        assert_eq!(raw.eye_visibility, EyeVisibility::LEFT);
        assert_eq!(
            raw.size,
            openxr::Extent2Df {
                width: 1.6,
                height: 0.9
            }
        );
        assert_eq!(raw.space.into_raw(), FAKE_SPACE_HANDLE);
        assert_eq!(raw.sub_image.swapchain.into_raw(), FAKE_SWAPCHAIN_HANDLE);
        assert_eq!(raw.sub_image.image_array_index, 0);
        assert_eq!(
            raw.sub_image.image_rect,
            openxr::Rect2Di {
                offset: openxr::Offset2Di { x: 0, y: 0 },
                extent: openxr::Extent2Di {
                    width: 1280,
                    height: 720
                },
            }
        );
        assert_eq!(
            openxr::CompositionLayerProjection::<openxr::Vulkan>::new()
                .as_raw()
                .ty,
            openxr::sys::StructureType::COMPOSITION_LAYER_PROJECTION
        );
    }

    #[test]
    fn wait_image_bounded_retries_timeout_then_ready_and_propagates_errors() {
        let mut calls = 0u32;
        let outcome = wait_image_bounded(|_| {
            calls += 1;
            if calls < 3 {
                Ok(WaitImageOutcome::TimeoutExpired)
            } else {
                Ok(WaitImageOutcome::Ready)
            }
        });
        assert!(matches!(outcome, BoundedWait::Ready));
        assert_eq!(calls, 3);

        let outcome = wait_image_bounded(|_| Err(XrGpuError::SwapchainState("wait failed".into())));
        assert!(matches!(
            outcome,
            BoundedWait::Error(XrGpuError::SwapchainState(_))
        ));
    }

    #[test]
    fn wait_image_bounded_gives_up_within_attempt_budget() {
        let mut calls = 0u32;
        let outcome = wait_image_bounded(|_| {
            calls += 1;
            Ok(WaitImageOutcome::TimeoutExpired)
        });
        match outcome {
            BoundedWait::TimeoutExpired { attempts, .. } => {
                assert_eq!(attempts, MAX_WAIT_IMAGE_TIMEOUTS);
                assert_eq!(calls, MAX_WAIT_IMAGE_TIMEOUTS);
            }
            other => panic!("expected bounded timeout give-up, got {other:?}"),
        }
    }

    #[test]
    fn invoke_draw_callbacks_runs_eyes_then_skips_ui_without_layer() {
        let calls = std::cell::RefCell::new(Vec::new());
        let result = invoke_draw_callbacks(
            &[],
            &[],
            None,
            None,
            &mut |_, _| {
                calls.borrow_mut().push("eyes");
                Ok(())
            },
            &mut |_, _| {
                calls.borrow_mut().push("ui");
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(*calls.borrow(), vec!["eyes"]);

        let calls = std::cell::RefCell::new(Vec::new());
        let result = invoke_draw_callbacks(
            &[],
            &[],
            None,
            Some(0),
            &mut |_, _| {
                calls.borrow_mut().push("eyes");
                Err("eye draw failed".into())
            },
            &mut |_, _| {
                calls.borrow_mut().push("ui");
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "eye draw failed");
        assert_eq!(*calls.borrow(), vec!["eyes"]);
    }

    #[test]
    fn ui_target_exposes_image_texture_view_and_size() {
        fn shape<'a>(
            target: UiTarget<'a>,
        ) -> (u32, &'a wgpu::Texture, &'a wgpu::TextureView, (u32, u32)) {
            (target.image_index, target.texture, target.view, target.size)
        }
        let _ = shape;
    }
}
