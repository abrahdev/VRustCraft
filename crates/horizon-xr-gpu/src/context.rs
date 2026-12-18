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

/// Create a [`wgpu::Instance`] backed by a `VkInstance` created through OpenXR.
///
/// Calls `graphics_requirements::<Vulkan>` first (mandatory before any other
/// Vulkan-via-OpenXR work), asks wgpu-hal which instance extensions it needs,
/// then lets OpenXR create the `VkInstance` with the loader's
/// `vkGetInstanceProcAddr` and wraps it with
/// `wgpu::hal::vulkan::Instance::from_raw` and `wgpu::Instance::from_hal`.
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

    // Match wgpu-hal's own instance version: it asks for 1.3 and relies on
    // 1.3 core behaviour. Older loaders are rejected rather than creating an
    // instance with fewer guarantees than wgpu assumes.
    // SAFETY: `vk_entry` is live.
    let loader_version = unsafe { vk_entry.try_enumerate_instance_version() }
        .map_err(|e| XrGpuError::Vulkan(format!("vkEnumerateInstanceVersion: {e}")))?
        .unwrap_or(vk::API_VERSION_1_0);
    if loader_version < vk::API_VERSION_1_1 {
        return Err(XrGpuError::GraphicsUnavailable(
            "the Vulkan loader is older than Vulkan 1.1".into(),
        ));
    }
    let vk_target_version = vk::API_VERSION_1_3;
    let vk_target_version_xr = openxr::Version::new(1, 3, 0);

    // graphics_requirements is mandatory and must precede every other
    // Vulkan-via-OpenXR call.
    let requirements = xr_instance.graphics_requirements::<openxr::Vulkan>(system)?;
    if vk_target_version_xr < requirements.min_api_version_supported
        || vk_target_version_xr.major() > requirements.max_api_version_supported.major()
    {
        return Err(XrGpuError::GraphicsUnavailable(format!(
            "OpenXR runtime requires Vulkan >= {} and <= {}, requested 1.3.0",
            requirements.min_api_version_supported, requirements.max_api_version_supported
        )));
    }

    let flags = InstanceFlags::empty();
    let extensions =
        <Vulkan as HalApi>::Instance::desired_extensions(&vk_entry, loader_version, flags)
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
    .map_err(|e| XrGpuError::OpenXr(e))?
    .map_err(|code| XrGpuError::Vulkan(format!("xrCreateVulkanInstanceKHR (VkResult {code})")))?;

    // SAFETY: `vk_instance_raw` was created through the same entry point we
    // pass to `Instance::load`, and wgpu-hal takes ownership of it below.
    let vk_instance = unsafe {
        ash::Instance::load(
            vk_entry.static_fn(),
            vk::Instance::from_raw(vk_instance_raw as u64),
        )
    };

    // SAFETY: the raw instance was created with `vk_entry`, the advertised
    // api version, `extensions`, and `flags`; wgpu-hal takes ownership and
    // will destroy it when the wgpu instance is dropped.
    let hal_instance = unsafe {
        <Vulkan as HalApi>::Instance::from_raw(
            vk_entry,
            vk_instance,
            loader_version,
            0,
            None,
            extensions,
            flags,
            MemoryBudgetThresholds::default(),
            false,
            None,
        )
    }
    .map_err(|e| XrGpuError::Hal(format!("wgpu-hal Instance::from_raw: {e}")))?;

    // SAFETY: `hal_instance` is a valid Vulkan hal instance for this wgpu
    // build. `from_hal` takes ownership of it.
    Ok(unsafe { Instance::from_hal::<Vulkan>(hal_instance) })
}

/// Create a wgpu [`Adapter`], [`Device`], [`Queue`] and raw [`DeviceHandles`]
/// on the GPU OpenXR assigns to the HMD.
///
/// The physical device comes from `xr_instance.vulkan_graphics_device` and the
/// logical device from `xr_instance.create_vulkan_device` so the runtime's
/// required device extensions/features are enabled. wgpu-hal wraps that
/// `VkDevice` with `device_from_raw`.
///
/// `wanted_features` is intersected with the adapter's supported features and
/// [`Features::MULTIVIEW`] is always required (the runtime must expose it).
/// `optional_extensions` are enabled in addition to wgpu-hal's required
/// extensions when the physical device supports them.
///
/// Limits are taken from the adapter, with `max_buffer_size` capped at
/// `u32::MAX` (wgpu-core 30.0.1 asserts this while building indirect-draw
/// validation pipelines) and `max_multiview_view_count` raised to at least 2.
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
            "Vulkan physical device does not support Vulkan 1.1 (multiview): got {:?}",
            vk_device_properties.api_version
        )));
    }

    let hal_adapter = hal_instance
        .expose_adapter(vk_physical_device)
        .ok_or_else(|| {
            XrGpuError::GraphicsUnavailable("wgpu-hal could not expose the HMD adapter".into())
        })?;

    let adapter_features = hal_adapter.features;
    if !adapter_features.contains(Features::MULTIVIEW) {
        return Err(XrGpuError::GraphicsUnavailable(
            "the HMD Vulkan device does not support Features::MULTIVIEW".into(),
        ));
    }
    let required_features = Features::MULTIVIEW | (wanted_features & adapter_features);

    let mut limits = hal_adapter.capabilities.limits.clone();
    limits.max_multiview_view_count = limits.max_multiview_view_count.max(2);
    limits.max_buffer_size = limits.max_buffer_size.min(u32::MAX as u64);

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

    // `PhysicalDeviceFeatures::add_to_device_create` chains multiview and the
    // other required feature structs onto the VkDeviceCreateInfo. In
    // particular `required_features` contains MULTIVIEW so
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

    let handles = DeviceHandles {
        instance: raw_instance.handle(),
        physical_device: vk_physical_device,
        device: vk_device.handle(),
        queue_family_index,
        queue_index: 0,
    };

    let memory_hints = MemoryHints::default();
    // SAFETY: `vk_device` was created from this adapter with the same
    // extensions, features and queue family/index; wgpu-hal takes ownership
    // of the VkDevice (drop_callback None).
    let hal_device = unsafe {
        hal_adapter.adapter.device_from_raw(
            vk_device,
            None,
            &device_extensions,
            required_features,
            &limits,
            &memory_hints,
            queue_family_index,
            0,
        )
    }
    .map_err(|e| XrGpuError::Hal(format!("wgpu-hal device_from_raw: {e}")))?;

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
    // SAFETY: `hal_device` was created from `wgpu_adapter`'s hal adapter with
    // matching features/limits.
    let (device, queue) =
        unsafe { wgpu_adapter.create_device_from_hal(hal_device, &device_descriptor) }?;

    Ok((wgpu_adapter, device, queue, handles))
}
