//! OpenXR frame driver joining a session, stereo/mono swapchain and per-eye drawing.
//!
//! [`XrFrameDriver::run_frame`] polls session/instance events, drives the
//! `xrWaitFrame`/`xrBeginFrame`/`xrEndFrame` lifecycle, locates the views for
//! the session's view configuration, acquires a swapchain image and invokes the
//! caller's callback once per eye with that eye's single-layer view before
//! submitting one projection composition layer (`PRIMARY_MONO`: 1 view and 1
//! sub-image; `PRIMARY_STEREO`: 2 views on distinct array layers).

use crate::XrGpuError;
use crate::session::{
    XrRuntime, XrSession, expected_view_count, fov_from_openxr, pose_from_openxr,
};
use crate::swapchain::XrStereoSwapchain;

/// Result of one [`XrFrameDriver::run_frame`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Both eyes (or the single mono view) were drawn and a projection layer
    /// was submitted.
    Rendered,
    /// No layer was submitted (session not running, not focused, tracking
    /// invalid, ...); the caller decides whether to wait before the next call.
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
    session: XrSession,
    swapchain: XrStereoSwapchain,
    local_fallback: bool,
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

    /// The wrapped swapchain owned by this driver.
    pub fn swapchain(&self) -> &XrStereoSwapchain {
        &self.swapchain
    }

    /// Run one OpenXR frame.
    ///
    /// Polls all pending events, waits for the frame, locates the views for the
    /// session's view configuration and, when the session is `FOCUSED` and
    /// tracking is valid, acquires a swapchain image, calls `draw_eye` once per
    /// view with that eye's [`EyeFrame`] and [`EyeTarget`], releases the image
    /// and submits one projection layer.
    ///
    /// Each callback receives the single-layer `D2` [`wgpu::TextureView`] for
    /// its eye in [`EyeTarget::view`] (plus the full [`wgpu::Texture`] in
    /// [`EyeTarget::texture`] for callers that need metadata or multiview
    /// rendering). `PRIMARY_STEREO` requires `array_size >= 2` and draws the
    /// left eye into layer `0` and the right eye into layer `1`, so the second
    /// eye never overwrites the first. `PRIMARY_MONO` invokes the callback once
    /// (layer `0`) and submits one projection view with one sub-image.
    ///
    /// The callback must leave the GPU finished with its target before
    /// returning: the swapchain image is released to the compositor right after
    /// the callbacks return, and OpenXR requires all rendering into the image to
    /// have completed before `xrReleaseSwapchainImage` (for example
    /// `Renderer::render_eye` waits with `queue.wait()` and `device.poll(Wait)`
    /// before returning). If a callback returns an `Err`, the image is released
    /// and the frame is ended with no layers.
    ///
    /// Returns [`FrameOutcome::Skipped`] without blocking on the swapchain
    /// when the session is not running, not focused, does not want a rendered
    /// frame, or view tracking is invalid. Returns [`FrameOutcome::Exit`] when
    /// the OpenXR session or instance is exiting or lost.
    ///
    /// A failed `xrWaitSwapchainImage` or `xrReleaseSwapchainImage` marks the
    /// swapchain unusable and always ends the XR frame (empty); later calls
    /// return [`XrGpuError::SwapchainState`] instead of blocking forever on the
    /// broken swapchain, so the caller should recreate it.
    pub fn run_frame<F>(&mut self, mut draw_eye: F) -> Result<FrameOutcome, XrGpuError>
    where
        F: FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>,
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
        if views.len() != self.view_count {
            log::warn!(
                "xrLocateViews returned {} views (expected {} for {:?})",
                views.len(),
                self.view_count,
                self.view_config
            );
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
                self.end_empty_frame_best_effort(predicted_display_time);
                return Err(error);
            }
        };
        if let Err(error) = self.swapchain.wait_image(openxr::Duration::INFINITE) {
            // The swapchain marked itself unusable: openxr's Swapchain wrapper
            // did not record the image as waited, so release_image would assert.
            // End the frame empty and surface the error.
            self.end_empty_frame_best_effort(predicted_display_time);
            return Err(error);
        }

        for eye_index in 0..self.view_count {
            let view = &views[eye_index];
            let eye = EyeFrame {
                index: eye_index,
                pose: pose_from_openxr(&view.pose),
                fov: fov_from_openxr(&view.fov),
                pose_xr: view.pose,
                fov_xr: view.fov,
            };
            let layer = eye_layer_index(self.view_config, eye_index);
            let draw_result = match (
                self.swapchain.texture(image_index),
                self.swapchain.layer_view(image_index, layer),
            ) {
                (Ok(texture), Ok(layer_view)) => draw_eye(
                    &eye,
                    &EyeTarget {
                        image_index,
                        layer,
                        texture,
                        view: layer_view,
                    },
                ),
                (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
            };
            if let Err(message) = draw_result {
                let _ = self.swapchain.release_image();
                self.end_empty_frame_best_effort(predicted_display_time);
                return Err(XrGpuError::EyeDraw(message));
            }
        }

        if let Err(error) = self.swapchain.release_image() {
            // Always close the begun frame with no layers, even when releasing
            // the image failed.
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
        let layer_views: Vec<_> = (0..self.view_count)
            .map(|eye_index| {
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
            })
            .collect();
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
}
