//! OpenXR frame driver joining a session, stereo swapchain and per-eye drawing.
//!
//! [`XrFrameDriver::run_frame`] polls session/instance events, drives the
//! `xrWaitFrame`/`xrBeginFrame`/`xrEndFrame` lifecycle, locates both stereo
//! views, acquires a swapchain image and invokes the caller's callback once per
//! eye before submitting a single projection composition layer.

use crate::XrGpuError;
use crate::session::{XrRuntime, XrSession, fov_from_openxr, pose_from_openxr};
use crate::swapchain::XrStereoSwapchain;

/// Result of one [`XrFrameDriver::run_frame`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Both eyes were drawn and a projection layer was submitted.
    Rendered,
    /// No layer was submitted (session not running, not focused, tracking
    /// invalid, ...); the caller decides whether to wait before the next call.
    Skipped,
    /// The OpenXR session/instance is exiting or lost; the caller should tear
    /// down the XR loop.
    Exit,
}

/// Per-eye data handed to the draw callback for one stereo view.
#[derive(Clone, Debug, PartialEq)]
pub struct EyeFrame {
    /// Eye index in the OpenXR view list (`0` left, `1` right for stereo).
    pub index: usize,
    /// Eye pose in the reference space, converted to [`horizon_xr::math::Pose`].
    pub pose: horizon_xr::math::Pose,
    /// Eye asymmetric field of view, converted to [`horizon_xr::math::Fov`].
    pub fov: horizon_xr::math::Fov,
    /// Raw OpenXR pose exactly as returned by `xrLocateViews`.
    pub pose_xr: openxr::Posef,
    /// Raw OpenXR field of view exactly as returned by `xrLocateViews`.
    pub fov_xr: openxr::Fovf,
}

/// Drives one OpenXR session and stereo swapchain frame by frame.
pub struct XrFrameDriver {
    instance: openxr::Instance,
    blend_mode: openxr::EnvironmentBlendMode,
    view_config: openxr::ViewConfigurationType,
    view_size: (u32, u32),
    session_state: openxr::SessionState,
    session_running: bool,
    event_storage: openxr::EventDataBuffer,
    space: openxr::Space,
    session: XrSession,
    swapchain: XrStereoSwapchain,
    local_fallback: bool,
}

impl XrFrameDriver {
    /// Build a frame driver from an initialised runtime, a live session and its
    /// wrapped stereo swapchain.
    ///
    /// Creates a `STAGE` reference space, falling back to `LOCAL` when the
    /// runtime refuses `STAGE` (`local_fallback` is then `true`). The session
    /// starts in [`openxr::SessionState::UNKNOWN`] and is not begun until the
    /// runtime reports `READY`.
    pub fn new(
        runtime: &XrRuntime,
        session: XrSession,
        swapchain: XrStereoSwapchain,
    ) -> Result<Self, XrGpuError> {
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
            view_size,
            session_state: openxr::SessionState::UNKNOWN,
            session_running: false,
            event_storage: openxr::EventDataBuffer::new(),
            space,
            session,
            swapchain,
            local_fallback,
        })
    }

    /// Whether the reference space fell back from `STAGE` to `LOCAL`.
    pub fn space_is_local_fallback(&self) -> bool {
        self.local_fallback
    }

    /// Per-eye swapchain resolution, in pixels.
    pub fn view_size(&self) -> (u32, u32) {
        self.view_size
    }

    /// The wrapped stereo swapchain owned by this driver.
    pub fn swapchain(&self) -> &XrStereoSwapchain {
        &self.swapchain
    }

    /// Run one OpenXR frame.
    ///
    /// Polls all pending events, waits for the frame, locates both stereo
    /// views and, when the session is `FOCUSED` and tracking is valid, acquires
    /// a swapchain image, calls `draw_eye` for eye 0 and eye 1 with the wrapped
    /// [`wgpu::Texture`] of that image, releases the image and submits one
    /// projection layer.
    ///
    /// Returns [`FrameOutcome::Skipped`] without blocking on the swapchain
    /// when the session is not running, not focused, does not want a rendered
    /// frame, or view tracking is invalid. Returns [`FrameOutcome::Exit`] when
    /// the OpenXR session or instance is exiting or lost.
    pub fn run_frame<F>(&mut self, mut draw_eye: F) -> Result<FrameOutcome, XrGpuError>
    where
        F: FnMut(&EyeFrame, &wgpu::Texture) -> Result<(), String>,
    {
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
                        }
                        openxr::SessionState::STOPPING => {
                            if self.session_running {
                                self.session.session.end()?;
                                self.session_running = false;
                            }
                        }
                        openxr::SessionState::EXITING => {
                            log::info!("OpenXR session exiting");
                            return Ok(FrameOutcome::Exit);
                        }
                        openxr::SessionState::LOSS_PENDING => {
                            log::warn!("OpenXR session loss pending");
                            return Ok(FrameOutcome::Exit);
                        }
                        _ => {}
                    }
                }
                Ok(Some(openxr::Event::InstanceLossPending(_))) => {
                    log::warn!("OpenXR instance loss pending");
                    return Ok(FrameOutcome::Exit);
                }
                Ok(Some(openxr::Event::EventsLost(lost))) => {
                    log::warn!("lost {} OpenXR events", lost.lost_event_count());
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => return Err(error.into()),
            }
        }

        if !self.session_running {
            return Ok(FrameOutcome::Skipped);
        }

        let frame_state = self.session.frame_waiter.wait()?;
        self.session.frame_stream.begin()?;

        let predicted_display_time = frame_state.predicted_display_time;
        if !frame_state.should_render || self.session_state != openxr::SessionState::FOCUSED {
            self.end_empty_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }

        let (view_flags, views) = match self.session.session.locate_views(
            self.view_config,
            predicted_display_time,
            &self.space,
        ) {
            Ok(result) => result,
            Err(error) => {
                log::warn!("xrLocateViews failed: {error}");
                self.end_empty_frame(predicted_display_time)?;
                return Ok(FrameOutcome::Skipped);
            }
        };
        if views.len() < 2 {
            log::warn!("xrLocateViews returned {} views (expected 2)", views.len());
            self.end_empty_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }
        if !view_flags.contains(
            openxr::ViewStateFlags::ORIENTATION_VALID | openxr::ViewStateFlags::POSITION_VALID,
        ) {
            log::debug!("view pose invalid ({view_flags:?}); skipping frame");
            self.end_empty_frame(predicted_display_time)?;
            return Ok(FrameOutcome::Skipped);
        }

        let image_index = match self.swapchain.acquire_image() {
            Ok(index) => index,
            Err(error) => {
                let _ = self.end_empty_frame(predicted_display_time);
                return Err(error);
            }
        };
        if let Err(error) = self.swapchain.wait_image(openxr::Duration::INFINITE) {
            // Do not call release_image after a failed wait_image: openxr's
            // Swapchain::release_image asserts wait_image succeeded, and its
            // `waited` flag is still false here.
            let _ = self.end_empty_frame(predicted_display_time);
            return Err(error);
        }

        for eye_index in 0..2usize {
            let view = &views[eye_index];
            let eye = EyeFrame {
                index: eye_index,
                pose: pose_from_openxr(&view.pose),
                fov: fov_from_openxr(&view.fov),
                pose_xr: view.pose,
                fov_xr: view.fov,
            };
            let draw_result = match self.swapchain.textures().get(image_index as usize) {
                Some(texture) => draw_eye(&eye, texture),
                None => Err(format!("swapchain image index {image_index} out of range")),
            };
            if let Err(message) = draw_result {
                let _ = self.swapchain.release_image();
                self.end_empty_frame(predicted_display_time)?;
                return Err(XrGpuError::EyeDraw(message));
            }
        }

        self.swapchain.release_image()?;

        let (width, height) = self.view_size;
        let rect = openxr::Rect2Di {
            offset: openxr::Offset2Di { x: 0, y: 0 },
            extent: openxr::Extent2Di {
                width: width as i32,
                height: height as i32,
            },
        };
        let array_size = self.swapchain.array_size();
        let array_index = |eye: usize| if array_size >= 2 { eye as u32 } else { 0 };
        let layer_views = [
            openxr::CompositionLayerProjectionView::new()
                .pose(views[0].pose)
                .fov(views[0].fov)
                .sub_image(
                    openxr::SwapchainSubImage::new()
                        .swapchain(self.swapchain.handle())
                        .image_array_index(array_index(0))
                        .image_rect(rect),
                ),
            openxr::CompositionLayerProjectionView::new()
                .pose(views[1].pose)
                .fov(views[1].fov)
                .sub_image(
                    openxr::SwapchainSubImage::new()
                        .swapchain(self.swapchain.handle())
                        .image_array_index(array_index(1))
                        .image_rect(rect),
                ),
        ];
        let layer = openxr::CompositionLayerProjection::new()
            .space(&self.space)
            .views(&layer_views);
        self.session
            .frame_stream
            .end(predicted_display_time, self.blend_mode, &[&layer])?;
        Ok(FrameOutcome::Rendered)
    }

    fn end_empty_frame(&mut self, display_time: openxr::Time) -> Result<(), XrGpuError> {
        self.session
            .frame_stream
            .end(display_time, self.blend_mode, &[])?;
        Ok(())
    }
}

/// Starling-compatible per-eye view and projection matrices for one OpenXR eye: the view matrix
/// maps a world point into eye space and the projection is the asymmetric reversed-Z perspective
/// that `Renderer::render_eye` expects in `View::projection` (`glam::Mat4::perspective_rh(fov,
/// aspect, far, near)` convention). The caller builds `View { view, projection, aspect, tan_half_fov }`.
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
}
