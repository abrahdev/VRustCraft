//! OpenXR-first runtime for Starling VR on Android.
//!
//! Opens OpenXR through [`horizon_xr_gpu::XrRuntime`], creates the Vulkan-backed wgpu
//! instance/device with [`create_wgpu_instance`]/[`create_wgpu_device_for_views`], creates the
//! OpenXR session, stereo swapchain and frame driver, and builds windowless Starling
//! renderers with [`horizon_client_render::gfx::Renderer::new_vr`] (no window: the OpenXR eye
//! targets are the only render targets).
//!
//! [`VrPlatformState`] owns the XR/wgpu resources in the destruction order OpenXR and Vulkan
//! require: actions and the frame driver (swapchain and session) before the wgpu device/queue,
//! adapter, wgpu instance and finally the OpenXR runtime/instance. The caller drops its
//! `Renderer` and `Game` before dropping this state.
//!
//! Remaining work after T1b: quad-layer UI/laser (T3), interaction with the world through
//! hands/rays (T4), full locomotion/comfort (T2), setup/login flows and the 2D-to-VR handoff.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use horizon_xr::VrConfig;
use horizon_xr_gpu::{
    XrFrameDriver, XrGpuError, XrRuntime, XrStereoSwapchain, create_wgpu_device_for_views,
    create_wgpu_instance,
};
use wgpu::Features;

use super::actions::VrActions;
use crate::gfx::{DisplayReading, FrameRequest, Renderer, VrGpuInit};
use crate::graphics::{Graphics, GraphicsApi};
use crate::hud::HudAtlas;

const NO_GLINT: [u8; 4] = [0; 4];
const NO_FORCEFIELD: [u8; 4] = [0; 4];
const WHITE_SPRITE: [u8; 4] = [255; 4];

/// Features the renderer may use when the HMD's Vulkan device offers them (the bridge always
/// enables `MULTIVIEW` on top). Mirrors `gfx/surface_setup.rs`'s device features, intersected
/// with the adapter inside `create_wgpu_device_for_views`.
fn vr_device_features() -> Features {
    Features::MULTIVIEW
        | Features::INDIRECT_FIRST_INSTANCE
        | Features::MULTI_DRAW_INDIRECT_COUNT
        | Features::MAPPABLE_PRIMARY_BUFFERS
        | Features::TEXTURE_FORMAT_16BIT_NORM
        | Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | Features::RG11B10UFLOAT_RENDERABLE
        | Features::SUBGROUP
        | Features::VERTEX_WRITABLE_STORAGE
        | Features::CLEAR_TEXTURE
        | Features::TEXTURE_ATOMIC
        | Features::DEPTH_CLIP_CONTROL
        | Features::FLOAT32_FILTERABLE
}

/// The live OpenXR session, swapchain/frame driver, actions and matching wgpu objects.
///
/// Fields are declared in destruction order (Rust drops top to bottom): actions and the frame
/// driver (swapchain before session) are destroyed before the wgpu device/queue, adapter,
/// instance and OpenXR runtime instance.
pub struct VrPlatformState {
    pub(crate) actions: Option<VrActions>,
    pub(crate) frame_driver: XrFrameDriver,
    /// A clone of the OpenXR session handle used to recreate the swapchain. The last session
    /// reference is dropped here, after the frame driver, and before the Vulkan objects.
    session_handle: openxr::Session<openxr::Vulkan>,
    queue: wgpu::Queue,
    device_lost: Arc<AtomicBool>,
    device: wgpu::Device,
    adapter: wgpu::Adapter,
    wgpu_instance: wgpu::Instance,
    /// Kept alive last; the OpenXR instance owns the Vulkan instance wgpu wraps.
    _runtime: XrRuntime,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    array_size: u32,
}

impl VrPlatformState {
    /// Open OpenXR, the Vulkan-backed wgpu device, the session, swapchain, actions and frame
    /// driver. Returns `Ok(None)` when `should_exit` asks to stop during initialisation (for
    /// example Android's `Destroy` event), with every created object already released.
    pub fn open(
        platform_info: &openxr::AndroidPlatformInfo,
        config: &VrConfig,
        should_exit: &mut impl FnMut() -> bool,
    ) -> Result<Option<Self>, String> {
        if should_exit() {
            return Ok(None);
        }
        let app_info = openxr::ApplicationInfo {
            application_name: "Starling VR",
            application_version: 1,
            engine_name: "Horizon",
            engine_version: 1,
            api_version: openxr::Version::new(1, 0, 0),
        };
        // SAFETY: `platform_info` is valid for the loader on this thread for the duration of
        // this call and runtime creation; it lives in the caller's thread-local scope.
        let runtime = unsafe { XrRuntime::load(platform_info, &app_info) }
            .map_err(|error| format!("OpenXR runtime: {error}"))?;
        log::info!(
            "VR: OpenXR system {:?}, view config {:?}, recommended eye {}x{}, blend {:?}",
            runtime.system,
            runtime.view_config,
            runtime.recommended_width,
            runtime.recommended_height,
            runtime.blend_mode
        );
        if should_exit() {
            return Ok(None);
        }

        // SAFETY: `runtime.instance`/`system` are live; the wgpu instance is dropped before the
        // runtime field (field order above).
        let wgpu_instance = unsafe { create_wgpu_instance(&runtime.instance, runtime.system) }
            .map_err(|error| format!("wgpu instance over OpenXR Vulkan: {error}"))?;
        // SAFETY: the instance was created above for the same runtime/system, and graphics
        // requirements were queried inside create_wgpu_instance. The per-eye `D2` layer path
        // does not use multiview, so do not require it from the device.
        let (adapter, device, queue, handles) = unsafe {
            create_wgpu_device_for_views(
                &runtime.instance,
                runtime.system,
                &wgpu_instance,
                vr_device_features(),
                &[],
                false,
            )
        }
        .map_err(|error| format!("wgpu device over OpenXR Vulkan: {error}"))?;
        let info = adapter.get_info();
        log::info!(
            "VR: wgpu device {} ({:?}, {:?})",
            info.name,
            info.backend,
            info.device_type
        );
        let device_lost = Arc::new(AtomicBool::new(false));
        {
            let lost = device_lost.clone();
            device.set_device_lost_callback(move |reason, message| {
                if reason != wgpu::DeviceLostReason::Destroyed {
                    log::error!("VR: graphics device lost ({reason:?}): {message}");
                    lost.store(true, Ordering::Relaxed);
                }
            });
        }
        if should_exit() {
            return Ok(None);
        }

        // SAFETY: `handles` came from the live wgpu device on this runtime's system; the device
        // outlives the session (dropped later in this scope, session in `frame_driver` first).
        let session = unsafe { runtime.create_session_with_handles(&handles) }
            .map_err(|error| format!("OpenXR session: {error}"))?;
        let scale = config.eye_resolution_scale.clamp(0.5, 1.0);
        let width = ((session.recommended_width as f32 * scale).round() as u32).max(1);
        let height = ((session.recommended_height as f32 * scale).round() as u32).max(1);
        let array_size = if runtime.view_config == openxr::ViewConfigurationType::PRIMARY_STEREO {
            2
        } else {
            1
        };
        if should_exit() {
            return Ok(None);
        }

        // SAFETY: `device`/`adapter` are the wgpu wrappers of the OpenXR session's own Vulkan
        // device (`handles`), created above on this runtime/system.
        let preferred_format = wgpu::TextureFormat::Bgra8Unorm;
        let swapchain = unsafe {
            XrStereoSwapchain::create_vr(
                &session.session,
                &device,
                &adapter,
                width,
                height,
                preferred_format,
                array_size,
            )
        }
        .map_err(|error| format!("OpenXR swapchain {width}x{height} x{array_size}: {error}"))?;
        let format = swapchain.format;
        log::info!("VR: swapchain {width}x{height}, array_size {array_size}, format {format:?}");

        let actions = match VrActions::new(
            &runtime.instance,
            &session.session,
            runtime.available_extensions.meta_touch_controller_plus,
        ) {
            Ok(actions) => Some(actions),
            Err(error) => {
                log::warn!("VR: controller actions unavailable: {error}");
                None
            }
        };
        let session_handle = session.session.clone();
        let frame_driver = match XrFrameDriver::new(&runtime, session, swapchain) {
            Ok(driver) => driver,
            Err(error) => {
                // The failed driver construction dropped the session wrapper; destroy the action
                // set before the last session reference (drop order on `?` would reverse them).
                drop(actions);
                drop(session_handle);
                return Err(format!("OpenXR frame driver: {error}"));
            }
        };
        if frame_driver.space_is_local_fallback() {
            log::warn!(
                "VR: STAGE reference space unavailable, using LOCAL; floor/eye-height calibration is T2"
            );
        }
        if should_exit() {
            // Drop the driver/actions/session/device/runtime through the local drop order.
            drop(actions);
            drop(frame_driver);
            drop(session_handle);
            return Ok(None);
        }
        Ok(Some(Self {
            actions,
            frame_driver,
            session_handle,
            queue,
            device_lost,
            device,
            adapter,
            wgpu_instance,
            _runtime: runtime,
            format,
            width,
            height,
            array_size,
        }))
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn eye_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The `VrGpuInit` handed to `Renderer::new_vr`/the windowless renderer builder.
    pub fn vr_gpu_init(&self) -> VrGpuInit {
        VrGpuInit {
            instance: self.wgpu_instance.clone(),
            adapter: self.adapter.clone(),
            device: self.device.clone(),
            queue: self.queue.clone(),
            device_lost: self.device_lost.clone(),
            format: self.format,
            width: self.width,
            height: self.height,
        }
    }

    /// Build the boot/loading renderer (boot HUD atlas over a flat-colour panorama) on the
    /// OpenXR device, with no window surface.
    pub fn build_boot_renderer(&self, atlas: &HudAtlas) -> Result<Renderer, String> {
        atlas.font.reset_cache();
        let panorama = Arc::new(crate::gfx::panorama::Faces::colour([24, 32, 48, 255]));
        let mut renderer = pollster::block_on(Renderer::new_vr(
            &WHITE_SPRITE,
            1,
            1,
            1,
            &[],
            &[],
            (atlas.pixels.as_slice(), atlas.width, atlas.height),
            (&NO_GLINT, 1, 1),
            (&NO_GLINT, 1, 1),
            (&NO_FORCEFIELD, 1),
            panorama,
            None,
            GraphicsApi::Vulkan,
            false,
            false,
            &Graphics::default(),
            FrameRequest::default(),
            DisplayReading::default(),
            self.vr_gpu_init(),
        ))
        .map_err(|error| format!("boot renderer: {error}"))?;
        renderer.hud.sprite_animations = atlas
            .sprite_animations
            .iter()
            .map(|(rect, animation)| (*rect, animation.clone(), (usize::MAX, 0, 0)))
            .collect();
        Ok(renderer)
    }

    /// Recreate the OpenXR swapchain at the same size/format after a `SwapchainState` failure
    /// and install it in the frame driver (`XrFrameDriver::replace_swapchain`).
    pub fn recreate_swapchain(&mut self) -> Result<(), String> {
        // SAFETY: `session_handle`, `device` and `adapter` all belong to the same live OpenXR
        // session/Vulkan device; the old swapchain is dropped after its replacement is installed.
        let replacement = unsafe {
            XrStereoSwapchain::create_vr(
                &self.session_handle,
                &self.device,
                &self.adapter,
                self.width,
                self.height,
                self.format,
                self.array_size,
            )
        }
        .map_err(|error| format!("recreate OpenXR swapchain: {error}"))?;
        if replacement.format != self.format {
            return Err(format!(
                "recreated OpenXR swapchain changed format {:?} -> {:?}",
                self.format, replacement.format
            ));
        }
        let old = self
            .frame_driver
            .replace_swapchain(replacement)
            .map_err(|error| format!("replace OpenXR swapchain: {error}"))?;
        drop(old);
        Ok(())
    }
}

/// Whether a swapchain error is recoverable by recreating the swapchain.
pub fn is_swapchain_state(error: &XrGpuError) -> bool {
    matches!(error, XrGpuError::SwapchainState(_))
}
