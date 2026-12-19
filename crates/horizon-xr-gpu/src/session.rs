//! OpenXR runtime/instance/system setup and Vulkan session creation.
//!
//! This module only covers initialisation (entry, instance, system, view
//! configuration and `xrCreateSession` with a Vulkan binding). Frame pacing
//! and composition stay in the game's XR driver.

use crate::XrGpuError;

/// Convert an OpenXR pose to the pure [`horizon_xr::Pose`] type.
///
/// OpenXR pose positions are metres in the requested reference space; the
/// quaternion is normalised by `Pose::from_xr_quat_pos` (invalid quaternions
/// fall back to identity).
pub fn pose_from_openxr(pose: &openxr::Posef) -> horizon_xr::Pose {
    horizon_xr::Pose::from_xr_quat_pos(
        [
            pose.orientation.x,
            pose.orientation.y,
            pose.orientation.z,
            pose.orientation.w,
        ],
        [pose.position.x, pose.position.y, pose.position.z],
    )
}

/// Safe symmetric half-angle used when a runtime-provided FOV axis is
/// invalid: 45°, giving a 90°×90° field of view.
const FALLBACK_HALF_FOV: f32 = std::f32::consts::FRAC_PI_4;
/// Largest accepted absolute half-angle: 85°, safely below π/2 where
/// `tan(angle)` diverges and the projection would overflow.
const MAX_HALF_FOV: f32 = 85.0 * (std::f32::consts::PI / 180.0);
/// Smallest accepted total field of view on one axis (0.057°), rejecting
/// degenerate/zero spans.
const MIN_AXIS_FOV: f32 = 1.0e-3;
/// Largest accepted total field of view on one axis: 170°.
const MAX_AXIS_FOV: f32 = 2.0 * MAX_HALF_FOV;

fn sanitize_fov_axis(left: f32, right: f32) -> (f32, f32) {
    let span = right - left;
    let valid = left.is_finite()
        && right.is_finite()
        && left < 0.0
        && right > 0.0
        && left >= -MAX_HALF_FOV
        && right <= MAX_HALF_FOV
        && span.is_finite()
        && (MIN_AXIS_FOV..=MAX_AXIS_FOV).contains(&span);
    if valid {
        (left, right)
    } else {
        (-FALLBACK_HALF_FOV, FALLBACK_HALF_FOV)
    }
}

/// Sanitize a runtime-provided field of view before it reaches projection math.
///
/// Every angle must be finite and follow the OpenXR convention (`left`/`down`
/// negative, `right`/`up` positive), with `left < right`, `up > down` and each
/// half-angle within 85° (so `tan` stays finite) and total span in
/// `[0.001, 170]°`. Invalid horizontal and vertical axes fall back independently
/// to a safe symmetric ±45° (90° total) axis.
pub fn sanitize_fov(fov: horizon_xr::Fov) -> horizon_xr::Fov {
    let (angle_left, angle_right) = sanitize_fov_axis(fov.angle_left, fov.angle_right);
    let (angle_down, angle_up) = sanitize_fov_axis(fov.angle_down, fov.angle_up);
    horizon_xr::Fov {
        angle_left,
        angle_right,
        angle_up,
        angle_down,
    }
}

/// Convert an OpenXR asymmetric field of view to [`horizon_xr::Fov`].
///
/// The runtime-provided values are validated and sanitized with
/// [`sanitize_fov`]: non-finite, inverted, negative-outside-convention or
/// absurdly wide/narrow angles are replaced by a safe finite fallback.
pub fn fov_from_openxr(fov: &openxr::Fovf) -> horizon_xr::Fov {
    sanitize_fov(horizon_xr::Fov {
        angle_left: fov.angle_left,
        angle_right: fov.angle_right,
        angle_up: fov.angle_up,
        angle_down: fov.angle_down,
    })
}

/// Tolerance (Hz) when matching a requested display refresh rate to one the
/// runtime offers (72/90 Hz profiles are reported with at most small decimal
/// differences).
const REFRESH_RATE_TOLERANCE_HZ: f32 = 0.5;
const MIN_REFRESH_RATE_HZ: f32 = 1.0;
const MAX_REFRESH_RATE_HZ: f32 = 1000.0;

fn validate_refresh_rate(hz: f32) -> Result<(), XrGpuError> {
    if hz.is_finite() && (MIN_REFRESH_RATE_HZ..=MAX_REFRESH_RATE_HZ).contains(&hz) {
        Ok(())
    } else {
        Err(XrGpuError::GraphicsUnavailable(format!(
            "invalid display refresh rate {hz} Hz: expected a finite value in {MIN_REFRESH_RATE_HZ}..={MAX_REFRESH_RATE_HZ} Hz"
        )))
    }
}

fn sanitize_refresh_rates(rates: impl IntoIterator<Item = f32>) -> Vec<f32> {
    let mut rates: Vec<f32> = rates
        .into_iter()
        .filter(|rate| {
            rate.is_finite() && (MIN_REFRESH_RATE_HZ..=MAX_REFRESH_RATE_HZ).contains(rate)
        })
        .collect();
    rates.sort_by(f32::total_cmp);
    rates.dedup();
    rates
}

fn match_refresh_rate(offered: &[f32], requested_hz: f32) -> Option<f32> {
    if !requested_hz.is_finite() {
        return None;
    }
    offered
        .iter()
        .copied()
        .filter(|rate| {
            rate.is_finite()
                && (MIN_REFRESH_RATE_HZ..=MAX_REFRESH_RATE_HZ).contains(rate)
                && (*rate - requested_hz).abs() <= REFRESH_RATE_TOLERANCE_HZ
        })
        .min_by(|a, b| {
            (a - requested_hz)
                .abs()
                .total_cmp(&(b - requested_hz).abs())
        })
}

/// Number of views expected for a view configuration supported by this crate.
pub(crate) fn expected_view_count(
    view_config: openxr::ViewConfigurationType,
) -> Result<usize, XrGpuError> {
    if view_config == openxr::ViewConfigurationType::PRIMARY_MONO {
        Ok(1)
    } else if view_config == openxr::ViewConfigurationType::PRIMARY_STEREO {
        Ok(2)
    } else {
        Err(XrGpuError::InvalidViewConfiguration {
            view_config,
            reason: "only PRIMARY_MONO (1 view) and PRIMARY_STEREO (2 views) are supported".into(),
        })
    }
}

/// An initialised OpenXR runtime bound to a head-mounted display system.
pub struct XrRuntime {
    /// Loaded OpenXR entry points.
    pub entry: openxr::Entry,
    /// OpenXR instance created with `XR_KHR_vulkan_enable2` (and Android
    /// instance creation on Android when available).
    pub instance: openxr::Instance,
    /// The HMD system id belonging to `instance`.
    pub system: openxr::SystemId,
    /// Chosen view configuration (`PRIMARY_STEREO` when offered, else
    /// `PRIMARY_MONO`).
    pub view_config: openxr::ViewConfigurationType,
    /// Preferred environment blend mode for `view_config`.
    pub blend_mode: openxr::EnvironmentBlendMode,
    /// Recommended per-eye swapchain width reported by the runtime.
    pub recommended_width: u32,
    /// Recommended per-eye swapchain height reported by the runtime.
    pub recommended_height: u32,
    /// Extension set reported as available by the runtime (not the set that
    /// was enabled, see [`XrRuntime::load`]).
    pub available_extensions: openxr::ExtensionSet,
}

impl XrRuntime {
    /// Whether the runtime advertises (and `XrRuntime::load` enabled)
    /// `XR_FB_display_refresh_rate`, allowing sessions created from it to query
    /// and request a 72/90 Hz display refresh profile.
    pub fn supports_display_refresh_rate(&self) -> bool {
        self.available_extensions.fb_display_refresh_rate
    }

    /// Load the OpenXR loader, create an instance, find the HMD system and
    /// select its view configuration.
    ///
    /// Enables `XR_KHR_vulkan_enable2`, `XR_KHR_android_create_instance` on
    /// Android, and optionally `XR_KHR_vulkan_swapchain_format_list`,
    /// `XR_FB_display_refresh_rate` and `XR_META_touch_controller_plus` when
    /// the runtime advertises them.
    ///
    /// # Safety
    ///
    /// `platform_info` must be valid for the loader: on desktop `&()`, on
    /// Android an `openxr::AndroidPlatformInfo` backed by a live JNI
    /// `JavaVM`/Activity reference.
    pub unsafe fn load(
        platform_info: &(impl openxr::PlatformInfo + ?Sized),
        app_info: &openxr::ApplicationInfo<'_>,
    ) -> Result<Self, XrGpuError> {
        // SAFETY: the caller guarantees `platform_info` is valid for the
        // loader on this thread.
        let entry = unsafe { openxr::Entry::load(platform_info) }?;

        let available_extensions = entry.enumerate_extensions()?;
        if !available_extensions.khr_vulkan_enable2 {
            return Err(XrGpuError::GraphicsUnavailable(
                "OpenXR runtime does not support XR_KHR_vulkan_enable2".into(),
            ));
        }

        let mut enabled_extensions = openxr::ExtensionSet::default();
        enabled_extensions.khr_vulkan_enable2 = true;
        #[cfg(target_os = "android")]
        {
            if !available_extensions.khr_android_create_instance {
                return Err(XrGpuError::GraphicsUnavailable(
                    "OpenXR runtime does not support XR_KHR_android_create_instance".into(),
                ));
            }
            enabled_extensions.khr_android_create_instance = true;
        }
        enabled_extensions.khr_vulkan_swapchain_format_list =
            available_extensions.khr_vulkan_swapchain_format_list;
        enabled_extensions.fb_display_refresh_rate = available_extensions.fb_display_refresh_rate;
        // Quest 3's Touch Plus controllers advertise their own interaction profile; enabling the
        // extension lets the action set suggest it as well as the classic Oculus Touch profile.
        enabled_extensions.meta_touch_controller_plus =
            available_extensions.meta_touch_controller_plus;

        let instance = entry.create_instance(app_info, &enabled_extensions, &[], platform_info)?;

        let system = instance.system(openxr::FormFactor::HEAD_MOUNTED_DISPLAY)?;

        let configs = instance.enumerate_view_configurations(system)?;
        let view_config = [
            openxr::ViewConfigurationType::PRIMARY_STEREO,
            openxr::ViewConfigurationType::PRIMARY_MONO,
        ]
        .into_iter()
        .find(|config| configs.contains(config))
        .ok_or(XrGpuError::NoViewConfiguration)?;

        let expected_views = expected_view_count(view_config)?;
        let views = instance.enumerate_view_configuration_views(system, view_config)?;
        if views.len() != expected_views {
            return Err(XrGpuError::InvalidViewConfiguration {
                view_config,
                reason: format!(
                    "runtime returned {} ViewConfigurationView entry/entries, expected {expected_views}",
                    views.len()
                ),
            });
        }
        let first_view = views
            .first()
            .ok_or_else(|| XrGpuError::InvalidViewConfiguration {
                view_config,
                reason: "runtime returned no ViewConfigurationView entries".into(),
            })?;
        if first_view.recommended_image_rect_width == 0
            || first_view.recommended_image_rect_height == 0
        {
            return Err(XrGpuError::InvalidViewConfiguration {
                view_config,
                reason: format!(
                    "runtime recommended a zero-sized swapchain image ({}x{})",
                    first_view.recommended_image_rect_width,
                    first_view.recommended_image_rect_height
                ),
            });
        }
        let (recommended_width, recommended_height) = (
            first_view.recommended_image_rect_width,
            first_view.recommended_image_rect_height,
        );

        let blend_mode = instance
            .enumerate_environment_blend_modes(system, view_config)?
            .into_iter()
            .next()
            .unwrap_or(openxr::EnvironmentBlendMode::OPAQUE);

        Ok(Self {
            entry,
            instance,
            system,
            view_config,
            blend_mode,
            recommended_width,
            recommended_height,
            available_extensions,
        })
    }

    /// Create an OpenXR session for the Vulkan device described by
    /// `create_info`.
    ///
    /// # Safety
    ///
    /// `create_info` must reference the live Vulkan instance, physical device
    /// and VkDevice that back the wgpu device, with matching queue family and
    /// queue index, and wgpu must not use the device concurrently in a way
    /// that violates OpenXR's external synchronization rules.
    pub unsafe fn create_session(
        &self,
        create_info: &openxr::vulkan::SessionCreateInfo,
    ) -> Result<XrSession, XrGpuError> {
        // SAFETY: forwarded to the caller's contract.
        let (session, frame_waiter, frame_stream) =
            unsafe { create_vulkan_session(&self.instance, self.system, create_info) }?;
        Ok(XrSession {
            session,
            frame_waiter,
            frame_stream,
            view_config: self.view_config,
            blend_mode: self.blend_mode,
            recommended_width: self.recommended_width,
            recommended_height: self.recommended_height,
            refresh_rate_supported: self.available_extensions.fb_display_refresh_rate,
        })
    }

    /// Create an OpenXR session from the handles returned by
    /// [`crate::create_wgpu_device`].
    ///
    /// # Safety
    ///
    /// `handles` must come from a live wgpu device created on this runtime's
    /// system, and that device must stay alive for the lifetime of the
    /// returned session.
    pub unsafe fn create_session_with_handles(
        &self,
        handles: &crate::DeviceHandles,
    ) -> Result<XrSession, XrGpuError> {
        // SAFETY: forwarded to the caller's contract.
        unsafe { self.create_session(&handles.session_create_info()) }
    }
}

/// A live Vulkan-backed OpenXR session plus the values needed to start its
/// frame loop.
pub struct XrSession {
    /// The OpenXR session.
    pub session: openxr::Session<openxr::Vulkan>,
    /// Per-frame wait handle (`FrameWaiter::wait`).
    pub frame_waiter: openxr::FrameWaiter,
    /// Per-frame stream used to begin/end frames.
    pub frame_stream: openxr::FrameStream<openxr::Vulkan>,
    /// View configuration selected for this session (validated when created:
    /// `PRIMARY_MONO` has 1 view, `PRIMARY_STEREO` has 2).
    pub view_config: openxr::ViewConfigurationType,
    /// Environment blend mode negotiated at initialisation.
    pub blend_mode: openxr::EnvironmentBlendMode,
    /// Recommended per-eye swapchain width.
    pub recommended_width: u32,
    /// Recommended per-eye swapchain height.
    pub recommended_height: u32,
    /// Whether `XR_FB_display_refresh_rate` is available and loaded for this
    /// session (matching the runtime's available extensions at creation).
    refresh_rate_supported: bool,
}

impl XrSession {
    /// Whether this session can query/request display refresh rates through
    /// `XR_FB_display_refresh_rate`.
    pub fn supports_display_refresh_rate(&self) -> bool {
        self.refresh_rate_supported
    }

    /// Enumerate the display refresh rates (Hz) offered by the runtime.
    ///
    /// Returns a sorted list with non-finite/out-of-range entries removed.
    /// Fails with [`XrGpuError::GraphicsUnavailable`] when the runtime does not
    /// support `XR_FB_display_refresh_rate`.
    pub fn available_refresh_rates(&self) -> Result<Vec<f32>, XrGpuError> {
        if !self.refresh_rate_supported {
            return Err(XrGpuError::GraphicsUnavailable(
                "OpenXR runtime does not support XR_FB_display_refresh_rate".into(),
            ));
        }
        let rates = self.session.enumerate_display_refresh_rates()?;
        Ok(sanitize_refresh_rates(rates))
    }

    /// Resolve `hz` to an offered rate without calling into the runtime yet.
    pub(crate) fn resolve_refresh_rate(&self, hz: f32) -> Result<f32, XrGpuError> {
        validate_refresh_rate(hz)?;
        if !self.refresh_rate_supported {
            return Err(XrGpuError::GraphicsUnavailable(
                "OpenXR runtime does not support XR_FB_display_refresh_rate".into(),
            ));
        }
        let offered = self.available_refresh_rates()?;
        match_refresh_rate(&offered, hz).ok_or_else(|| {
            XrGpuError::GraphicsUnavailable(format!(
                "OpenXR runtime does not offer {hz} Hz (offered: {offered:?})"
            ))
        })
    }

    pub(crate) fn send_refresh_rate_request(&self, rate: f32) -> Result<(), XrGpuError> {
        self.session.request_display_refresh_rate(rate)?;
        Ok(())
    }

    /// Request a display refresh rate in Hz (`72.0` or `90.0`, for example).
    ///
    /// The requested rate is matched to an offered rate within 0.5 Hz and sent
    /// with `xrRequestDisplayRefreshRateFB`. Returns the matched rate on
    /// success. Fails when the extension is unavailable, `hz` is non-finite or
    /// out of range, the runtime does not offer it, or the OpenXR call fails.
    ///
    /// For a non-fatal convenience wrapper, use
    /// [`Self::try_request_refresh_rate`]. When driving frames with
    /// [`crate::XrFrameDriver`], prefer
    /// [`crate::XrFrameDriver::request_preferred_refresh_rate`], which also
    /// remembers the rate and reapplies it when the session becomes `READY`
    /// again after resume.
    pub fn request_refresh_rate(&self, hz: f32) -> Result<f32, XrGpuError> {
        let rate = self.resolve_refresh_rate(hz)?;
        self.send_refresh_rate_request(rate)?;
        Ok(rate)
    }

    /// Best-effort [`Self::request_refresh_rate`]: logs and returns `None`
    /// instead of failing when the extension is unavailable, the rate is not
    /// offered, or the runtime refuses the request.
    pub fn try_request_refresh_rate(&self, hz: f32) -> Option<f32> {
        match self.request_refresh_rate(hz) {
            Ok(rate) => {
                log::info!("Requested OpenXR display refresh rate {rate} Hz");
                Some(rate)
            }
            Err(error) => {
                log::warn!("Could not request OpenXR display refresh rate {hz} Hz: {error}");
                None
            }
        }
    }
}

/// Create an OpenXR Vulkan session from an explicit
/// `openxr::vulkan::SessionCreateInfo`.
///
/// # Safety
///
/// The `VkInstance`/`VkPhysicalDevice`/`VkDevice` in `create_info` must be
/// valid for `xr_instance`/`system`, correspond to the wgpu device that will
/// render into the session's swapchains, and outlive the session.
pub unsafe fn create_vulkan_session(
    xr_instance: &openxr::Instance,
    system: openxr::SystemId,
    create_info: &openxr::vulkan::SessionCreateInfo,
) -> Result<
    (
        openxr::Session<openxr::Vulkan>,
        openxr::FrameWaiter,
        openxr::FrameStream<openxr::Vulkan>,
    ),
    XrGpuError,
> {
    // SAFETY: caller guarantees the Vulkan handles are valid for this
    // instance/system and externally synchronised.
    let (session, frame_waiter, frame_stream) =
        unsafe { xr_instance.create_session::<openxr::Vulkan>(system, create_info) }?;
    Ok((session, frame_waiter, frame_stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_view_count_covers_mono_and_stereo_only() {
        assert_eq!(
            expected_view_count(openxr::ViewConfigurationType::PRIMARY_MONO).unwrap(),
            1
        );
        assert_eq!(
            expected_view_count(openxr::ViewConfigurationType::PRIMARY_STEREO).unwrap(),
            2
        );
        let error =
            expected_view_count(openxr::ViewConfigurationType::PRIMARY_STEREO_WITH_FOVEATED_INSET)
                .expect_err("unsupported view configuration must be rejected");
        assert!(matches!(error, XrGpuError::InvalidViewConfiguration { .. }));
    }

    fn assert_safe_fov(fov: horizon_xr::Fov) {
        for angle in [
            fov.angle_left,
            fov.angle_right,
            fov.angle_up,
            fov.angle_down,
        ] {
            assert!(angle.is_finite(), "FOV angle must be finite: {fov:?}");
            assert!(angle.abs() <= MAX_HALF_FOV, "FOV angle too wide: {fov:?}");
        }
        assert!(fov.angle_left < fov.angle_right, "inverted {fov:?}");
        assert!(fov.angle_up > fov.angle_down, "inverted {fov:?}");
    }

    #[test]
    fn sanitize_fov_preserves_valid_asymmetric_values() {
        let fov = horizon_xr::Fov {
            angle_left: -0.8,
            angle_right: 0.9,
            angle_up: 0.75,
            angle_down: -0.7,
        };
        assert_eq!(sanitize_fov(fov), fov);
        let raw = openxr::Fovf {
            angle_left: -0.8,
            angle_right: 0.9,
            angle_up: 0.75,
            angle_down: -0.7,
        };
        assert_eq!(fov_from_openxr(&raw), fov);
    }

    #[test]
    fn sanitize_fov_falls_back_for_non_finite_and_inverted_axes() {
        let valid_up = 0.7;
        let valid_down = -0.6;
        let cases = [
            (f32::NAN, 0.8),
            (-0.7, f32::INFINITY),
            (f32::NEG_INFINITY, 0.8),
            (0.8, -0.8),
            (0.8, 0.8),
            (0.8, 0.9),
            (-0.9, -0.8),
            (-0.7, 2.5),
            (-2.5, 0.7),
            (0.0, 0.8),
            (-0.7, 0.0),
            (-0.0001, 0.0001),
        ];
        for (left, right) in cases {
            let sanitized = sanitize_fov(horizon_xr::Fov {
                angle_left: left,
                angle_right: right,
                angle_up: valid_up,
                angle_down: valid_down,
            });
            assert_safe_fov(sanitized);
            assert_eq!(sanitized.angle_left, -FALLBACK_HALF_FOV);
            assert_eq!(sanitized.angle_right, FALLBACK_HALF_FOV);
            assert_eq!(sanitized.angle_up, valid_up);
            assert_eq!(sanitized.angle_down, valid_down);
        }

        let raw = openxr::Fovf {
            angle_left: -0.7,
            angle_right: 0.8,
            angle_up: f32::NAN,
            angle_down: -0.6,
        };
        let sanitized = fov_from_openxr(&raw);
        assert_safe_fov(sanitized);
        assert_eq!(sanitized.angle_left, -0.7);
        assert_eq!(sanitized.angle_right, 0.8);
        assert_eq!(sanitized.angle_up, FALLBACK_HALF_FOV);
        assert_eq!(sanitized.angle_down, -FALLBACK_HALF_FOV);
    }

    #[test]
    fn refresh_rate_validation_and_matching_are_pure_and_bounded() {
        for hz in [72.0, 90.0, 120.0] {
            validate_refresh_rate(hz).unwrap();
        }
        for hz in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -72.0,
            1001.0,
        ] {
            assert!(
                matches!(
                    validate_refresh_rate(hz),
                    Err(XrGpuError::GraphicsUnavailable(_))
                ),
                "{hz} must be rejected"
            );
        }

        let offered = sanitize_refresh_rates([
            0.0,
            f32::NAN,
            90.0,
            72.0,
            72.0,
            f32::INFINITY,
            -1.0,
            120.0,
            2000.0,
        ]);
        assert_eq!(offered, vec![72.0, 90.0, 120.0]);
        assert_eq!(match_refresh_rate(&offered, 72.0), Some(72.0));
        assert_eq!(match_refresh_rate(&offered, 90.0), Some(90.0));
        assert_eq!(match_refresh_rate(&offered, 72.2), Some(72.0));
        assert_eq!(match_refresh_rate(&offered, 75.0), None);
        assert_eq!(match_refresh_rate(&offered, f32::NAN), None);
    }
}
