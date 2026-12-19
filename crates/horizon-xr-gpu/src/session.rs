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

/// Convert an OpenXR asymmetric field of view to [`horizon_xr::Fov`].
pub fn fov_from_openxr(fov: &openxr::Fovf) -> horizon_xr::Fov {
    horizon_xr::Fov {
        angle_left: fov.angle_left,
        angle_right: fov.angle_right,
        angle_up: fov.angle_up,
        angle_down: fov.angle_down,
    }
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
}
