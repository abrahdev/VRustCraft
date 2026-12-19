//! Creation of the wgpu Vulkan instance and device through OpenXR.
//!
//! OpenXR (`XR_KHR_vulkan_enable2`) creates the `VkInstance` and `VkDevice` so
//! the runtime can add its required extensions and choose the HMD's GPU. wgpu
//! then adopts those handles with `wgpu-hal`'s `from_raw`, `device_from_raw`,
//! `from_hal`, `create_adapter_from_hal` and `create_device_from_hal`.
//!
//! API shapes follow wgpu 30.0.1 / the patched `third_party/wgpu-hal` in this
//! repository (verified against the local sources, not copied from Helio).

use std::ffi::{CStr, c_void};

use ash::vk::{self, Handle as _};
use wgpu::hal::{Api as HalApi, api::Vulkan};
use wgpu::{
    Adapter, Device, DeviceDescriptor, ExperimentalFeatures, Features, Instance, InstanceFlags,
    MemoryBudgetThresholds, MemoryHints, Queue, Trace,
};

use crate::XrGpuError;

/// Raw Vulkan handles of the device wgpu owns on behalf of OpenXR.
///
/// These values are only valid while the [`wgpu::Adapter`] / [`wgpu::Device`]
/// returned by [`create_wgpu_device`] are alive. Dropping `DeviceHandles` is a
/// no-op: `wgpu-hal` owns the `VkDevice` (and destroys it when the wgpu device
/// is dropped), while OpenXR owns the swapchain images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceHandles {
    /// `VkInstance` created through `xrCreateVulkanInstanceKHR`.
    pub instance: vk::Instance,
    /// `VkPhysicalDevice` returned by `xrGetVulkanGraphicsDeviceKHR`.
    pub physical_device: vk::PhysicalDevice,
    /// `VkDevice` created through `xrCreateVulkanDeviceKHR`.
    pub device: vk::Device,
    /// Graphics queue family index used by the wgpu-hal device.
    pub queue_family_index: u32,
    /// Queue index within `queue_family_index` (always 0 here).
    pub queue_index: u32,
}

impl DeviceHandles {
    /// Build the OpenXR Vulkan session descriptor from these handles.
    ///
    /// The returned pointers are raw/borrowed; the session creation call is
    /// unsafe and requires the underlying device to outlive the session.
    pub fn session_create_info(&self) -> openxr::vulkan::SessionCreateInfo {
        openxr::vulkan::SessionCreateInfo {
            instance: self.instance.as_raw() as usize as *const c_void,
            physical_device: self.physical_device.as_raw() as usize as *const c_void,
            device: self.device.as_raw() as usize as *const c_void,
            queue_family_index: self.queue_family_index,
            queue_index: self.queue_index,
        }
    }
}

fn vk_api_version_to_openxr(version: u32) -> openxr::Version {
    openxr::Version::new(
        vk::api_version_major(version) as u16,
        vk::api_version_minor(version) as u16,
        vk::api_version_patch(version),
    )
}

fn openxr_version_to_vk_api(version: openxr::Version) -> u32 {
    vk::make_api_version(
        0,
        version.major() as u32,
        version.minor() as u32,
        version.patch(),
    )
}

/// Choose the Vulkan API version the instance is created with.
///
/// `third_party/wgpu-hal` caps the physical device's API version at
/// `instance_api_version` (gfx-rs/wgpu#10564), so feature selection and the
/// SPIR-V `lang_version` respect the version of the `VkInstance` OpenXR
/// creates. The target is the intersection of the loader and the OpenXR
/// runtime's maximum (`min(loader, runtime_max)`), checked against the maximum
/// of Vulkan 1.1 (the floor required by this bridge/wgpu-hal; e.g. Quest
/// runtimes report 1.0..=1.2) and the runtime's minimum. That lets Quest use
/// 1.1/1.2 and a runtime requiring e.g. `1.3.1` use a loader/runtime max of
/// `1.4` instead of being capped to `1.3.0`.
fn select_vulkan_api_version(
    loader: openxr::Version,
    runtime_min: openxr::Version,
    runtime_max: openxr::Version,
) -> Result<openxr::Version, XrGpuError> {
    const WGPU_MIN_VULKAN: openxr::Version = openxr::Version::new(1, 1, 0);

    if runtime_min > runtime_max {
        return Err(XrGpuError::GraphicsUnavailable(format!(
            "OpenXR runtime reported an inverted Vulkan range: min {runtime_min} > max {runtime_max}"
        )));
    }
    let target = loader.min(runtime_max);
    let minimum = WGPU_MIN_VULKAN.max(runtime_min);
    if target < minimum {
        return Err(XrGpuError::GraphicsUnavailable(format!(
            "no usable Vulkan API version: loader is {loader}, OpenXR runtime supports {runtime_min}..={runtime_max}, chosen target min(loader, runtime_max) = {target} is below required {minimum} (Vulkan {WGPU_MIN_VULKAN} is the minimum supported by this bridge)"
        )));
    }
    Ok(target)
}

/// Check the adapter limits needed for the OpenXR bridge.
///
/// With `stereo_multiview` the device must really support at least two
/// multiview views (`max_multiview_view_count` is never raised above what the
/// adapter reports); without it (per-eye `D2` layer rendering or
/// `PRIMARY_MONO`), `Features::MULTIVIEW` and a two-view limit are not
/// required. `max_buffer_size` is capped at `u32::MAX` (wgpu-core 30.0.1
/// asserts this while building indirect-draw validation pipelines).
fn validate_device_limits(
    limits: &mut wgpu::Limits,
    stereo_multiview: bool,
) -> Result<(), XrGpuError> {
    if stereo_multiview && limits.max_multiview_view_count < 2 {
        return Err(XrGpuError::GraphicsUnavailable(format!(
            "the HMD Vulkan device reports max_multiview_view_count = {}; stereo multiview needs at least 2",
            limits.max_multiview_view_count
        )));
    }
    limits.max_buffer_size = limits.max_buffer_size.min(u32::MAX as u64);
    Ok(())
}

/// Create a [`wgpu::Instance`] backed by a `VkInstance` created through OpenXR.
///
/// Calls `graphics_requirements::<Vulkan>` first (mandatory before any other
/// Vulkan-via-OpenXR work), chooses a Vulkan API version as
/// `min(loader, runtime_max)` and requires it to be at least Vulkan 1.1 and the
/// runtime minimum (Quest runtimes report 1.0..=1.2; the vendored wgpu-hal
/// caps device features/SPIR-V to the instance version, gfx-rs/wgpu#10564),
/// asks wgpu-hal which instance extensions it needs for that target, then lets
/// OpenXR create the `VkInstance` with the loader's `vkGetInstanceProcAddr` and
/// wraps it with `wgpu::hal::vulkan::Instance::from_raw` and
/// `wgpu::Instance::from_hal`.
///
/// # Safety
///
/// `xr_instance` must be a live OpenXR instance created with
/// `XR_KHR_vulkan_enable2` and `xr_system` must belong to it. The returned
/// wgpu instance owns the Vulkan instance; the caller must drop all wgpu
/// resources before the OpenXR instance is destroyed.
pub unsafe fn create_wgpu_instance(
    xr_instance: &openxr::Instance,
    system: openxr::SystemId,
) -> Result<Instance, XrGpuError> {
    // SAFETY: loading the system Vulkan loader is required to create the
    // OpenXR Vulkan instance; the entry only lives for the duration of this
    // function and wgpu-hal stores a copy of it.
    let vk_entry = unsafe { ash::Entry::load() }
        .map_err(|e| XrGpuError::VulkanLoader(format!("ash::Entry::load: {e}")))?;

    // graphics_requirements is mandatory and must precede every other
    // Vulkan-via-OpenXR call.
    let requirements = xr_instance.graphics_requirements::<openxr::Vulkan>(system)?;

    // SAFETY: `vk_entry` is live.
    let loader_version = unsafe { vk_entry.try_enumerate_instance_version() }
        .map_err(|e| XrGpuError::Vulkan(format!("vkEnumerateInstanceVersion: {e}")))?
        .unwrap_or(vk::API_VERSION_1_0);
    let loader_version = vk_api_version_to_openxr(loader_version);
    let vk_target_version_xr = select_vulkan_api_version(
        loader_version,
        requirements.min_api_version_supported,
        requirements.max_api_version_supported,
    )?;
    let vk_target_version = openxr_version_to_vk_api(vk_target_version_xr);

    let flags = InstanceFlags::empty();
    let extensions =
        <Vulkan as HalApi>::Instance::desired_extensions(&vk_entry, vk_target_version, flags)
            .map_err(|e| XrGpuError::Hal(format!("desired_extensions: {e}")))?;
    let extension_ptrs: Vec<_> = extensions.iter().map(|ext| ext.as_ptr()).collect();

    let application_info = vk::ApplicationInfo::default()
        .application_version(0)
        .engine_version(0)
        .api_version(vk_target_version);
    let instance_info = vk::InstanceCreateInfo::default()
        .application_info(&application_info)
        .enabled_extension_names(&extension_ptrs);

    // SAFETY: the returned function pointer is the Vulkan loader's
    // `vkGetInstanceProcAddr` with the exact ABI OpenXR expects
    // (`VkGetInstanceProcAddr` in openxr::sys::platform).
    let get_instance_proc_addr = unsafe {
        std::mem::transmute::<
            ash::vk::PFN_vkGetInstanceProcAddr,
            openxr::sys::platform::VkGetInstanceProcAddr,
        >(vk_entry.static_fn().get_instance_proc_addr)
    };

    // SAFETY: `xr_instance` is live, `get_instance_proc_addr` is valid, and
    // `instance_info` plus its pointed-to arrays outlive the FFI call.
    let vk_instance_raw = unsafe {
        xr_instance.create_vulkan_instance(
            system,
            get_instance_proc_addr,
            &instance_info as *const _ as *const c_void,
        )
    }
    .map_err(XrGpuError::OpenXr)?
    .map_err(|code| XrGpuError::Vulkan(format!("xrCreateVulkanInstanceKHR (VkResult {code})")))?;

    // SAFETY: `vk_instance_raw` was created through the same entry point we
    // pass to `Instance::load`, and wgpu-hal takes ownership of it below.
    let vk_instance = unsafe {
        ash::Instance::load(
            vk_entry.static_fn(),
            vk::Instance::from_raw(vk_instance_raw as u64),
        )
    };
    // Keep a loaded ash dispatch-table wrapper for cleanup if `from_raw`
    // fails before taking ownership.
    let vk_instance_cleanup = vk_instance.clone();

    // SAFETY: the raw instance was created with `vk_entry`, the chosen
    // `vk_target_version`, `extensions`, and `flags`; wgpu-hal takes ownership
    // and will destroy it when the wgpu instance is dropped.
    let hal_instance = match unsafe {
        <Vulkan as HalApi>::Instance::from_raw(
            vk_entry,
            vk_instance,
            vk_target_version,
            0,
            None,
            extensions,
            flags,
            MemoryBudgetThresholds::default(),
            false,
            None,
        )
    } {
        Ok(instance) => instance,
        Err(error) => {
            // SAFETY: `Instance::from_raw` returned an error without taking
            // ownership of the OpenXR-created VkInstance (there is no drop
            // callback); destroy it through the ash dispatch table loaded above
            // instead of leaking the raw handle.
            unsafe { vk_instance_cleanup.destroy_instance(None) };
            return Err(XrGpuError::Hal(format!(
                "wgpu-hal Instance::from_raw: {error}"
            )));
        }
    };

    // SAFETY: `hal_instance` is a valid Vulkan hal instance for this wgpu
    // build. `from_hal` takes ownership of it.
    Ok(unsafe { Instance::from_hal::<Vulkan>(hal_instance) })
}

/// Create a wgpu [`Adapter`], [`Device`], [`Queue`] and raw [`DeviceHandles`]
/// on the GPU OpenXR assigns to the HMD, requiring stereo multiview support.
///
/// This is the compatibility wrapper around
/// [`create_wgpu_device_for_views`] with `stereo_multiview = true`: it always
/// requires [`Features::MULTIVIEW`] and `max_multiview_view_count >= 2`. Use
/// [`create_wgpu_device_for_views`] with `stereo_multiview = false` for the
/// per-eye `D2` layer path (which the frame driver uses) or `PRIMARY_MONO`,
/// where neither is required.
///
/// # Safety
///
/// `xr_instance`/`system` must be live; `instance` must have been created by
/// [`create_wgpu_instance`] for the same `xr_instance`/`system`, and the
/// OpenXR graphics requirements call must already have happened.
pub unsafe fn create_wgpu_device(
    xr_instance: &openxr::Instance,
    system: openxr::SystemId,
    instance: &Instance,
    wanted_features: Features,
    optional_extensions: &[&'static CStr],
) -> Result<(Adapter, Device, Queue, DeviceHandles), XrGpuError> {
    // SAFETY: forwarded verbatim from this function's contract.
    unsafe {
        create_wgpu_device_for_views(
            xr_instance,
            system,
            instance,
            wanted_features,
            optional_extensions,
            true,
        )
    }
}

/// Create a wgpu [`Adapter`], [`Device`], [`Queue`] and raw [`DeviceHandles`]
/// on the GPU OpenXR assigns to the HMD for a given view configuration.
///
/// The physical device comes from `xr_instance.vulkan_graphics_device` and the
/// logical device from `xr_instance.create_vulkan_device` so the runtime's
/// required device extensions/features are enabled. wgpu-hal wraps that
/// `VkDevice` with `device_from_raw`.
///
/// `wanted_features` is intersected with the adapter's supported features.
/// `stereo_multiview` selects the feature and limit requirements derived from
/// the view configuration:
///
/// - `true` (stereo multiview rendering): [`Features::MULTIVIEW`] is required
///   and force-enabled, and the adapter must report
///   `max_multiview_view_count >= 2` (the limit is never raised artificially).
/// - `false` (per-eye `D2` layer rendering or `PRIMARY_MONO`): [`Features::MULTIVIEW`]
///   is neither required nor enabled (it is removed from the requested
///   features), and any adapter `max_multiview_view_count` (including 0 or 1)
///   is accepted.
///
/// `optional_extensions` are enabled in addition to wgpu-hal's required
/// extensions when the physical device supports them.
///
/// Limits are taken from the adapter, with `max_buffer_size` capped at
/// `u32::MAX` (wgpu-core 30.0.1 asserts this while building indirect-draw
/// validation pipelines).
///
/// # Safety
///
/// `xr_instance`/`system` must be live; `instance` must have been created by
/// [`create_wgpu_instance`] for the same `xr_instance`/`system`, and the
/// OpenXR graphics requirements call must already have happened.
pub unsafe fn create_wgpu_device_for_views(
    xr_instance: &openxr::Instance,
    system: openxr::SystemId,
    instance: &Instance,
    wanted_features: Features,
    optional_extensions: &[&'static CStr],
    stereo_multiview: bool,
) -> Result<(Adapter, Device, Queue, DeviceHandles), XrGpuError> {
    // SAFETY: caller upholds that `instance` is a Vulkan-backed wgpu instance.
    let hal_instance = unsafe { instance.as_hal::<Vulkan>() }
        .ok_or_else(|| XrGpuError::GraphicsUnavailable("wgpu instance is not Vulkan".into()))?;
    let shared = hal_instance.shared_instance();
    let raw_instance = shared.raw_instance();
    let vk_entry = shared.entry();

    // SAFETY: `raw_instance` is the live Vulkan instance created through
    // OpenXR; `system` belongs to `xr_instance`.
    let vk_physical_device_raw = unsafe {
        xr_instance.vulkan_graphics_device(system, raw_instance.handle().as_raw() as usize as _)
    }
    .map_err(|e| XrGpuError::GraphicsUnavailable(format!("vulkan_graphics_device: {e}")))?;
    let vk_physical_device = vk::PhysicalDevice::from_raw(vk_physical_device_raw as u64);

    // SAFETY: `vk_physical_device` belongs to `raw_instance`.
    let vk_device_properties =
        unsafe { raw_instance.get_physical_device_properties(vk_physical_device) };
    if vk_device_properties.api_version < vk::API_VERSION_1_1 {
        return Err(XrGpuError::GraphicsUnavailable(format!(
            "Vulkan physical device does not support Vulkan 1.1 required by wgpu-hal: got {:?}",
            vk_device_properties.api_version
        )));
    }

    let hal_adapter = hal_instance
        .expose_adapter(vk_physical_device)
        .ok_or_else(|| {
            XrGpuError::GraphicsUnavailable("wgpu-hal could not expose the HMD adapter".into())
        })?;

    let adapter_features = hal_adapter.features;
    let required_features = if stereo_multiview {
        if !adapter_features.contains(Features::MULTIVIEW) {
            return Err(XrGpuError::GraphicsUnavailable(
                "the HMD Vulkan device does not support Features::MULTIVIEW required for stereo multiview".into(),
            ));
        }
        Features::MULTIVIEW | (wanted_features & adapter_features)
    } else {
        // Per-layer D2 views and PRIMARY_MONO do not use multiview; do not
        // force the feature or its device extension.
        (wanted_features & adapter_features) & !Features::MULTIVIEW
    };

    let mut limits = hal_adapter.capabilities.limits.clone();
    validate_device_limits(&mut limits, stereo_multiview)?;

    let mut device_extensions = hal_adapter
        .adapter
        .required_device_extensions(required_features);
    for &extension in optional_extensions {
        if !device_extensions.contains(&extension)
            && hal_adapter
                .adapter
                .physical_device_capabilities()
                .supports_extension(extension)
        {
            device_extensions.push(extension);
        }
    }
    let device_extension_ptrs: Vec<_> = device_extensions.iter().map(|ext| ext.as_ptr()).collect();

    let mut enabled_features = hal_adapter
        .adapter
        .physical_device_features(&device_extensions, required_features);

    // SAFETY: `vk_physical_device` belongs to `raw_instance`.
    let queue_family_index = unsafe {
        raw_instance
            .get_physical_device_queue_family_properties(vk_physical_device)
            .into_iter()
            .enumerate()
            .find_map(|(index, info)| {
                (info.queue_flags.contains(vk::QueueFlags::GRAPHICS) && info.queue_count > 0)
                    .then_some(index as u32)
            })
            .ok_or_else(|| {
                XrGpuError::GraphicsUnavailable("Vulkan device has no graphics queue family".into())
            })?
    };
    let queue_priorities = [1.0f32];
    let queue_info = vk::DeviceQueueCreateInfo::default()
        .queue_family_index(queue_family_index)
        .queue_priorities(&queue_priorities);
    let queue_infos = [queue_info];

    // `PhysicalDeviceFeatures::add_to_device_create` chains the requested
    // feature structs onto the VkDeviceCreateInfo. For stereo multiview
    // `required_features` contains MULTIVIEW so
    // PhysicalDeviceMultiviewFeatures::multiview is enabled and
    // VK_KHR_multiview is requested when the device API is below 1.1.
    let device_info = {
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .enabled_extension_names(&device_extension_ptrs);
        enabled_features.add_to_device_create(info)
    };

    // SAFETY: transmute between identical Vulkan loader function pointer
    // types; `vk_entry` is the same entry used to create the VkInstance.
    let get_instance_proc_addr = unsafe {
        std::mem::transmute::<
            ash::vk::PFN_vkGetInstanceProcAddr,
            openxr::sys::platform::VkGetInstanceProcAddr,
        >(vk_entry.static_fn().get_instance_proc_addr)
    };

    // SAFETY: `xr_instance` is live, handles belong to it, and
    // `device_info` plus its pointed-to arrays/feature chains stay alive for
    // the call.
    let vk_device_raw = unsafe {
        xr_instance.create_vulkan_device(
            system,
            get_instance_proc_addr,
            vk_physical_device.as_raw() as usize as _,
            &device_info as *const _ as *const c_void,
        )
    }
    .map_err(XrGpuError::OpenXr)?
    .map_err(|code| XrGpuError::Vulkan(format!("xrCreateVulkanDeviceKHR (VkResult {code})")))?;

    // SAFETY: `vk_device_raw` was created through OpenXR with the Vulkan
    // instance `raw_instance`; loading through its dispatch table is valid.
    let vk_device = unsafe {
        ash::Device::load(
            raw_instance.fp_v1_0(),
            vk::Device::from_raw(vk_device_raw as u64),
        )
    };
    // Keep a loaded ash dispatch-table wrapper so the raw VkDevice can be
    // destroyed by wgpu-hal's drop callback. `device_from_raw` moves the raw
    // device into `DeviceShared` before its later fallible steps
    // (`RelaySemaphores::new(...)`, `Allocator::new(...)`), so
    // `DeviceShared::drop` already destroys it on those errors when no
    // drop callback is supplied; destroying it again in the `Err` arm would
    // double-destroy the VkDevice. Passing a drop callback instead makes
    // wgpu-hal invoke our destroy exactly once on every path: the
    // `DropGuard` is created before the first fallible operation inside
    // `device_from_raw` (so early errors run it too), later errors drop
    // `DeviceShared` (whose `Drop` skips its own destroy when a callback is
    // present), and on success it runs after wgpu-hal destroys the device's
    // Vulkan resources when the wgpu device is dropped.
    let vk_device_cleanup = vk_device.clone();
    let device_drop_callback: Box<dyn FnOnce() + Send + Sync> = Box::new(move || {
        // SAFETY: this callback runs exactly once, after wgpu-hal has finished
        // with the VkDevice (all resources destroyed); the cloned ash dispatch
        // table refers to the same live OpenXR-created VkDevice.
        unsafe { vk_device_cleanup.destroy_device(None) };
    });

    let handles = DeviceHandles {
        instance: raw_instance.handle(),
        physical_device: vk_physical_device,
        device: vk_device.handle(),
        queue_family_index,
        queue_index: 0,
    };

    let memory_hints = MemoryHints::default();
    // SAFETY: `vk_device` was created from this adapter with the same
    // extensions, features and queue family/index. Ownership is transferred
    // through `device_drop_callback`, which destroys the raw device exactly
    // once after wgpu-hal finishes with it; no manual cleanup is done on Err.
    let hal_device = unsafe {
        hal_adapter.adapter.device_from_raw(
            vk_device,
            Some(device_drop_callback),
            &device_extensions,
            required_features,
            &limits,
            &memory_hints,
            queue_family_index,
            0,
        )
    }
    .map_err(|error| XrGpuError::Hal(format!("wgpu-hal device_from_raw: {error}")))?;

    // SAFETY: `hal_adapter` was created from `instance`'s internal hal
    // instance; converting it adopts the adapter.
    let wgpu_adapter = unsafe { instance.create_adapter_from_hal(hal_adapter) };
    let device_descriptor = DeviceDescriptor {
        label: Some("horizon-xr-gpu"),
        required_features,
        required_limits: limits,
        experimental_features: ExperimentalFeatures::default(),
        memory_hints,
        trace: Trace::default(),
    };
    // If this fails, wgpu-core drops `hal_device`; with a `None` drop callback
    // wgpu-hal destroys the raw VkDevice on that drop, so no extra cleanup is
    // needed here.
    // SAFETY: `hal_device` was created from `wgpu_adapter`'s hal adapter with
    // matching features/limits.
    let (device, queue) =
        unsafe { wgpu_adapter.create_device_from_hal(hal_device, &device_descriptor) }?;

    Ok((wgpu_adapter, device, queue, handles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_conversion_round_trips() {
        let xr = openxr::Version::new(1, 2, 3);
        assert_eq!(vk_api_version_to_openxr(openxr_version_to_vk_api(xr)), xr);
        assert_eq!(
            vk_api_version_to_openxr(vk::API_VERSION_1_3),
            openxr::Version::new(1, 3, 0)
        );
    }

    #[test]
    fn vulkan_target_uses_min_of_loader_and_runtime_max() {
        let min = openxr::Version::new(1, 1, 0);
        let max = openxr::Version::new(1, 4, 0);

        // Loader and runtime maximum are both 1.4: use it (not capped to 1.3).
        assert_eq!(
            select_vulkan_api_version(openxr::Version::new(1, 4, 0), min, max).unwrap(),
            openxr::Version::new(1, 4, 0)
        );
        // Loader caps the target to its own version.
        assert_eq!(
            select_vulkan_api_version(openxr::Version::new(1, 3, 7), min, max).unwrap(),
            openxr::Version::new(1, 3, 7)
        );
        // Runtime maximum caps the target when the loader is newer.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 5, 0),
                min,
                openxr::Version::new(1, 3, 2)
            )
            .unwrap(),
            openxr::Version::new(1, 3, 2)
        );
    }

    #[test]
    fn vulkan_target_accepts_quest_1_2_loader_1_3_runtime_1_4_and_1_1() {
        let quest_min = openxr::Version::new(1, 0, 0);

        // Quest: runtime reports 1.0..=1.2 while the loader is 1.3+; target 1.2
        // must be accepted now that wgpu-hal caps device API version at it.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 3, 0),
                quest_min,
                openxr::Version::new(1, 2, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 2, 0)
        );
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 4, 0),
                quest_min,
                openxr::Version::new(1, 2, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 2, 0)
        );
        // Vulkan 1.1 is the floor: accepted when loader or runtime caps at 1.1.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 3, 0),
                openxr::Version::new(1, 1, 0),
                openxr::Version::new(1, 1, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 1, 0)
        );
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 1, 0),
                quest_min,
                openxr::Version::new(1, 2, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 1, 0)
        );
        // Loader 1.3 caps a runtime max of 1.4 to 1.3.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 3, 0),
                quest_min,
                openxr::Version::new(1, 4, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 3, 0)
        );
        // Runtime 1.4 with loader 1.4 is accepted verbatim.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 4, 0),
                quest_min,
                openxr::Version::new(1, 4, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 4, 0)
        );
        // Loader 1.2 is no longer rejected on its own.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 2, 0),
                openxr::Version::new(1, 1, 0),
                openxr::Version::new(1, 4, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 2, 0)
        );
    }

    #[test]
    fn vulkan_target_rejects_below_1_1_and_checks_min_of_loader_runtime_max() {
        let min = openxr::Version::new(1, 1, 0);

        // A runtime capped at Vulkan 1.0 cannot satisfy the 1.1 floor.
        let error = select_vulkan_api_version(
            openxr::Version::new(1, 4, 0),
            openxr::Version::new(1, 0, 0),
            openxr::Version::new(1, 0, 0),
        )
        .expect_err("Vulkan 1.0 targets are below the 1.1 minimum");
        assert!(matches!(error, XrGpuError::GraphicsUnavailable(_)));
        assert!(error.to_string().contains("1.1.0"), "{error}");

        // Loader below 1.1 is rejected too.
        assert!(matches!(
            select_vulkan_api_version(
                openxr::Version::new(1, 0, 5),
                min,
                openxr::Version::new(1, 4, 0),
            ),
            Err(XrGpuError::GraphicsUnavailable(_))
        ));

        // Runtime minimum 1.3.1 with loader/runtime max 1.4 chooses 1.4, which
        // satisfies the minimum (capping at 1.3.0 would wrongly reject it).
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 4, 0),
                openxr::Version::new(1, 3, 1),
                openxr::Version::new(1, 4, 0),
            )
            .unwrap(),
            openxr::Version::new(1, 4, 0)
        );
        // Same runtime minimum with a loader capped at 1.3.0 is genuinely below.
        assert!(matches!(
            select_vulkan_api_version(
                openxr::Version::new(1, 3, 0),
                openxr::Version::new(1, 3, 1),
                openxr::Version::new(1, 4, 0),
            ),
            Err(XrGpuError::GraphicsUnavailable(_))
        ));
        // A runtime maximum with a patch component is honoured verbatim.
        assert_eq!(
            select_vulkan_api_version(
                openxr::Version::new(1, 4, 0),
                min,
                openxr::Version::new(1, 3, 2),
            )
            .unwrap(),
            openxr::Version::new(1, 3, 2)
        );
        // Inverted runtime range is rejected.
        assert!(matches!(
            select_vulkan_api_version(
                openxr::Version::new(1, 4, 0),
                openxr::Version::new(1, 3, 0),
                openxr::Version::new(1, 2, 0),
            ),
            Err(XrGpuError::GraphicsUnavailable(_))
        ));
    }

    #[test]
    fn device_limits_multiview_required_only_for_stereo_multiview() {
        let mut low = wgpu::Limits {
            max_multiview_view_count: 1,
            max_buffer_size: u64::MAX,
            ..Default::default()
        };
        let error = validate_device_limits(&mut low, true)
            .expect_err("stereo multiview limit below 2 must be rejected, not raised");
        assert!(matches!(error, XrGpuError::GraphicsUnavailable(_)));
        assert!(error.to_string().contains("max_multiview_view_count"));
        assert_eq!(low.max_multiview_view_count, 1);

        // Per-view D2/MONO path does not need multiview capacity, but still
        // caps max_buffer_size.
        let mut non_stereo = wgpu::Limits {
            max_multiview_view_count: 0,
            max_buffer_size: u64::MAX,
            ..Default::default()
        };
        validate_device_limits(&mut non_stereo, false).unwrap();
        assert_eq!(non_stereo.max_multiview_view_count, 0);
        assert_eq!(non_stereo.max_buffer_size, u32::MAX as u64);

        let mut ok = wgpu::Limits {
            max_multiview_view_count: 2,
            max_buffer_size: u64::MAX,
            ..Default::default()
        };
        validate_device_limits(&mut ok, true).unwrap();
        assert_eq!(ok.max_multiview_view_count, 2);
        assert_eq!(ok.max_buffer_size, u32::MAX as u64);
    }
}
