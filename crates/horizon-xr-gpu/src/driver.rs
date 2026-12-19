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
use crate::swapchain::{WaitImageOutcome, XrStereoSwapchain};

/// Maximum number of consecutive `XR_TIMEOUT_EXPIRED` results accepted for one
/// acquired swapchain image before the frame aborts and the swapchain is marked
/// unusable.
const MAX_WAIT_IMAGE_TIMEOUTS: u32 = 256;
/// Wall-clock budget for retrying `XR_TIMEOUT_EXPIRED` results for one image.
const WAIT_IMAGE_TIMEOUT_BUDGET: Duration = Duration::from_secs(5);

/// Pure retry decision for repeated `XR_TIMEOUT_EXPIRED` results from
/// `xrWaitSwapchainImage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitTimeoutRetry {
    Retry,
    GiveUp,
}

fn wait_timeout_retry(attempts: u32, elapsed: Duration) -> WaitTimeoutRetry {
    if attempts < MAX_WAIT_IMAGE_TIMEOUTS && elapsed < WAIT_IMAGE_TIMEOUT_BUDGET {
        WaitTimeoutRetry::Retry
    } else {
        WaitTimeoutRetry::GiveUp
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
        // Remember the matched rate before sending so a transient refusal is
        // retried when the session next becomes READY (for example on resume).
        self.requested_refresh_rate = Some(rate);
        self.session.send_refresh_rate_request(rate)?;
        Ok(rate)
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
        self.run_frame_inner(before_locate, |eyes, targets| {
            for (eye, target) in eyes.iter().zip(targets.iter()) {
                draw_eye(eye, target)?;
            }
            Ok(())
        })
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
        self.run_frame_inner(before_locate, draw_views)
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

    /// Shared implementation of [`Self::run_frame_with_hook`] and
    /// [`Self::run_frame_multi`]: one event-pump/frame-acquire/locate path
    /// handing all views to a single callback.
    fn run_frame_inner<H, F>(
        &mut self,
        mut before_locate: H,
        mut draw_views: F,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
    {
        if let Some(outcome) = self.poll_events_inner()? {
            return Ok(outcome);
        }

        // A broken swapchain must fail before xrWaitFrame/xrBeginFrame/
        // xrLocateViews so the caller can recreate it without blocking.
        if !self.swapchain.is_usable() {
            return Err(self.swapchain.broken_error());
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
                return Err(error);
            }
        };
        let wait_started = Instant::now();
        let mut timeout_count = 0u32;
        loop {
            match self.swapchain.wait_image(openxr::Duration::INFINITE) {
                Ok(WaitImageOutcome::Ready) => break,
                Ok(WaitImageOutcome::TimeoutExpired) => {
                    // `INFINITE` should not expire; the image stays acquired
                    // (not waited) so retrying is valid, but a runtime that
                    // keeps returning `XR_TIMEOUT_EXPIRED` must not spin the
                    // frame loop forever.
                    timeout_count = timeout_count.saturating_add(1);
                    let elapsed = wait_started.elapsed();
                    if wait_timeout_retry(timeout_count, elapsed) == WaitTimeoutRetry::GiveUp {
                        log::error!(
                            "xrWaitSwapchainImage returned XR_TIMEOUT_EXPIRED {timeout_count} time(s) over {elapsed:?} despite Duration::INFINITE; marking the swapchain unusable and aborting the frame"
                        );
                        // The image is only acquired, never waited: do NOT call
                        // release_image (OpenXR forbids releasing a non-waited
                        // image). Mark the swapchain broken and close the frame
                        // empty; the caller recreates the swapchain.
                        self.swapchain.mark_broken();
                        self.end_empty_frame_best_effort(predicted_display_time);
                        return Err(self.swapchain.broken_error());
                    }
                    std::thread::yield_now();
                }
                Err(error) => {
                    // The wait did not succeed: never release the image, and
                    // end the frame empty. A failed wait marks the swapchain
                    // broken; surface `SwapchainState` so callers recreate it.
                    self.end_empty_frame_best_effort(predicted_display_time);
                    return Err(self.normalize_swapchain_error("xrWaitSwapchainImage", error));
                }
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
                            draw_views(&self.eyes, &targets[..self.view_count])
                        }
                        Err(error) => Err(error.to_string()),
                    }
                } else {
                    let targets = [target0];
                    draw_views(&self.eyes, &targets[..self.view_count])
                }
            }
        };
        if let Err(message) = draw_result {
            if let Err(release_error) = self.abort_waited_frame(predicted_display_time) {
                log::error!(
                    "xrReleaseSwapchainImage failed after draw callback error: {release_error}"
                );
            }
            let error = XrGpuError::EyeDraw(message);
            if !self.swapchain.is_usable() {
                // Releasing the waited image failed, so the swapchain is broken:
                // report SwapchainState so the caller recreates it instead of
                // treating the frame as a fatal draw error.
                log::error!("{error}; swapchain is unusable and must be recreated");
                return Err(self.swapchain.broken_error());
            }
            return Err(error);
        }

        // The draw callback must have finished all GPU work into the waited swapchain image
        // before it is released; wait here as well as before the callback so a callback that
        // only submits work cannot race `xrReleaseSwapchainImage`.
        if let Err(error) = self.swapchain.wait_gpu_idle() {
            log::error!("waiting for GPU idle after the draw callback failed: {error}");
            if let Err(release_error) = self.abort_waited_frame(predicted_display_time) {
                log::error!(
                    "xrReleaseSwapchainImage failed after post-draw GPU idle wait error: {release_error}"
                );
            }
            return Err(self.normalize_swapchain_error("post-draw GPU idle wait", error));
        }

        if let Err(error) = self.swapchain.release_image() {
            // Always close the begun frame with no layers, even when releasing
            // the image failed.
            self.end_empty_frame_best_effort(predicted_display_time);
            return Err(self.normalize_swapchain_error("xrReleaseSwapchainImage", error));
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
            openxr::CompositionLayerProjectionView::new()
                .pose(view.pose)
                .fov(view.fov)
                .sub_image(
                    openxr::SwapchainSubImage::new()
                        .swapchain(self.swapchain.handle())
                        .image_array_index(eye_layer_index(self.view_config, eye_index))
                        .image_rect(rect),
                )
        };
        let second_eye = usize::from(self.view_count > 1);
        let layer_views = [layer_view(0), layer_view(second_eye)];
        let layer = openxr::CompositionLayerProjection::new()
            .space(&self.space)
            .views(&layer_views[..self.view_count]);
        self.session
            .frame_stream
            .end(predicted_display_time, self.blend_mode, &[&layer])?;
        Ok(FrameOutcome::Rendered)
    }

    /// If a swapchain operation left the swapchain unusable, surface
    /// [`XrGpuError::SwapchainState`] (via [`XrStereoSwapchain::broken_error`])
    /// so callers recreate it, preserving an already-detailed `SwapchainState`.
    fn normalize_swapchain_error(&self, operation: &str, error: XrGpuError) -> XrGpuError {
        if self.swapchain.is_usable() {
            return error;
        }
        if matches!(&error, XrGpuError::SwapchainState(_)) {
            return error;
        }
        log::error!("{operation} failed and marked the swapchain unusable: {error}");
        self.swapchain.broken_error()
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
}
