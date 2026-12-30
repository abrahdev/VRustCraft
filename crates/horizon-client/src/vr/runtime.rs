//! OpenXR-first runtime for VRustCraft on Android.
//!
//! Opens OpenXR through [`horizon_xr_gpu::XrRuntime`], creates the Vulkan-backed wgpu
//! instance/device with [`create_wgpu_instance`]/[`create_wgpu_device_for_views`], creates the
//! OpenXR session, stereo swapchain and frame driver, and builds windowless Horizon
//! renderers with [`horizon_client_render::gfx::Renderer::new_vr`] (no window: the OpenXR eye
//! targets are the only render targets).
//!
//! [`VrPlatformState`] owns the XR/wgpu resources in the destruction order OpenXR and Vulkan
//! require: actions and the frame driver (its optional UI layer/swapchain before the stereo
//! swapchain and session) before the wgpu device/queue, adapter, wgpu instance and finally the
//! OpenXR runtime/instance. The caller drops its `Renderer` and `Game` before dropping this
//! state.
//!
//! T3b adds the head-locked 2D UI quad layer (`XrUiSwapchain` + `UiQuadLayer` in `VIEW` space)
//! and its UI render path; the virtual keyboard/radial menu and full roomscale/hand world
//! interaction (T4), locomotion/comfort (T2), setup/login and the 2D-to-VR handoff remain.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use horizon_xr::VrConfig;
use horizon_xr_gpu::{
    EyeFrame, EyeTarget, FrameOutcome, UiQuadLayer, UiQuadSpace, UiTarget, XrFrameDriver,
    XrGpuError, XrRuntime, XrStereoSwapchain, XrUiSwapchain, create_wgpu_device_for_views,
    create_wgpu_instance,
};
use wgpu::Features;

use super::actions::VrActions;
use super::input::HandPoses;
use crate::gfx::{DisplayReading, FrameRequest, Renderer, VrGpuInit};
use crate::graphics::{Graphics, GraphicsApi};
use crate::hud::HudAtlas;
use crate::vr::frame::{
    VR_UI_HEIGHT, VR_UI_HEIGHT_M, VR_UI_QUAD_OFFSET, VR_UI_QUAD_ORIENTATION, VR_UI_WIDTH,
    VR_UI_WIDTH_M,
};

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

/// Wrapper around [`XrFrameDriver`] that forwards the frame's predicted display time to the
/// action adapter before invoking the caller's `before_locate` hook.
///
/// The T1b hook in `game/runtime/vr.rs` calls `VrActions::sync_and_read(session)` without a
/// time argument; installing the time in the shared slot lets that hook sample the aim/grip
/// pose action spaces with the correct prediction while keeping the existing input signature
/// and behavior unchanged. `VrActions::sync_and_read_ext`/`read_hand_poses` remain available
/// for callers that pass the predicted display time explicitly.
pub(crate) struct VrFrameDriver {
    inner: XrFrameDriver,
    frame_time: Rc<Cell<Option<openxr::Time>>>,
}

impl VrFrameDriver {
    fn new(inner: XrFrameDriver, frame_time: Rc<Cell<Option<openxr::Time>>>) -> Self {
        Self { inner, frame_time }
    }

    pub fn run_frame_multi<H, F>(
        &mut self,
        mut before_locate: H,
        draw_views: F,
    ) -> Result<FrameOutcome, XrGpuError>
    where
        H: FnMut(&openxr::Session<openxr::Vulkan>, openxr::Time) -> Result<(), XrGpuError>,
        F: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>,
    {
        let frame_time = self.frame_time.clone();
        self.inner.run_frame_multi(
            move |session, predicted_display_time| {
                frame_time.set(Some(predicted_display_time));
                let result = before_locate(session, predicted_display_time);
                // Clear after the hook whether it consumed the time or failed early.
                frame_time.set(None);
                result
            },
            draw_views,
        )
    }

    /// Like [`Self::run_frame_multi`], also driving the spatial UI quad layer installed with
    /// [`Self::set_ui_layer`], and letting `shape_ui` choose its pose/quad for each frame
    /// (head-locked menu panel or wrist HUD).
    pub fn run_frame_multi_ui_with_pose<H, F, U, P>(
        &mut self,
        mut before_locate: H,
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
        let frame_time = self.frame_time.clone();
        self.inner.run_frame_multi_ui_with_pose(
            move |session, predicted_display_time| {
                frame_time.set(Some(predicted_display_time));
                let result = before_locate(session, predicted_display_time);
                frame_time.set(None);
                result
            },
            draw_views,
            draw_ui,
            shape_ui,
        )
    }

    pub fn set_ui_layer(
        &mut self,
        swapchain: XrUiSwapchain,
        layer: UiQuadLayer,
        space: UiQuadSpace,
    ) -> Result<(), XrGpuError> {
        self.inner.set_ui_layer(swapchain, layer, space)
    }

    pub fn ui_layer_is_usable(&self) -> bool {
        self.inner.ui_layer_is_usable()
    }

    pub fn ui_swapchain(&self) -> Option<&XrUiSwapchain> {
        self.inner.ui_swapchain()
    }

    pub fn ui_quad_layer(&self) -> Option<&UiQuadLayer> {
        self.inner.ui_quad_layer()
    }

    pub fn ui_quad_space(&self) -> Option<UiQuadSpace> {
        self.inner.ui_quad_space()
    }

    pub fn poll_session_events(&mut self) -> Result<Option<FrameOutcome>, XrGpuError> {
        self.inner.poll_session_events()
    }

    pub fn replace_swapchain(
        &mut self,
        swapchain: XrStereoSwapchain,
    ) -> Result<XrStereoSwapchain, XrGpuError> {
        self.inner.replace_swapchain(swapchain)
    }

    pub fn space_is_local_fallback(&self) -> bool {
        self.inner.space_is_local_fallback()
    }

    /// Request the first offered refresh rate in `preferred_hz` (best effort).
    pub fn request_preferred_refresh_rate(&mut self, preferred_hz: &[f32]) -> Option<f32> {
        self.inner.request_preferred_refresh_rate(preferred_hz)
    }

    /// Refresh rates the OpenXR runtime currently offers (empty when the extension is
    /// unavailable).
    pub fn available_refresh_rates(&self) -> Vec<f32> {
        self.inner.available_refresh_rates().unwrap_or_default()
    }
}

/// The live OpenXR session, swapchain/frame driver, actions and matching wgpu objects.
///
/// Fields are declared in destruction order (Rust drops top to bottom): actions and the frame
/// driver (swapchain before session) are destroyed before the wgpu device/queue, adapter,
/// instance and OpenXR runtime instance.
///
/// Controller poses: `actions` samples the Touch/Touch Plus aim/grip action spaces each frame
/// (the frame driver wrapper supplies the predicted display time to the T1b hook), and
/// [`Self::hand_poses`] exposes the cached [`HandPoses`] for future T3b/T4b consumers. Poses
/// are in the action set's OpenXR reference space (`STAGE`, or `LOCAL` when STAGE is
/// unavailable; the same space as [`EyeFrame::pose`]) with OpenXR conventions (`+Y` up, `-Z`
/// forward, metres). Transform them into the Minecraft world with the active `VrRig`'s
/// stage-to-world transform (`VrRig::stage_world()` / `world_from_stage`).
pub struct VrPlatformState {
    pub(crate) actions: Option<VrActions>,
    pub(crate) frame_driver: VrFrameDriver,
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
    recommended_width: u32,
    recommended_height: u32,
    eye_resolution_scale: f32,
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
            application_name: "VRustCraft",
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
        log::info!(
            "VR: OpenXR frame synthesis extensions: XR_FB_space_warp={}, XR_EXT_frame_synthesis={}",
            runtime.available_extensions.fb_space_warp,
            runtime.available_extensions.ext_frame_synthesis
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
        let scale = config.eye_resolution_scale.clamp(0.5, 1.5);
        let recommended_width = session.recommended_width;
        let recommended_height = session.recommended_height;
        let width = ((recommended_width as f32 * scale).round() as u32).max(1);
        let height = ((recommended_height as f32 * scale).round() as u32).max(1);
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
        let frame_time = actions
            .as_ref()
            .map(VrActions::frame_time_slot)
            .unwrap_or_default();
        let mut frame_driver = match XrFrameDriver::new(&runtime, session, swapchain) {
            Ok(driver) => VrFrameDriver::new(driver, frame_time),
            Err(error) => {
                // The failed driver construction dropped the session wrapper; destroy the action
                // set before the last session reference (drop order on `?` would reverse them).
                drop(actions);
                drop(session_handle);
                return Err(format!("OpenXR frame driver: {error}"));
            }
        };
        // Request the configured headset refresh rate (90 Hz default; 72 Hz fallback).
        // Quest 3 on Horizon OS 2.7+ also offers extended rates up to 207 Hz.
        let offered = frame_driver.available_refresh_rates();
        log::info!(
            "VR: OpenXR refresh rates offered: {}",
            offered
                .iter()
                .map(|hz| format!("{hz:.0}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let preferred = [config.refresh_hz as f32, 90.0, 72.0];
        frame_driver.request_preferred_refresh_rate(&preferred);
        let actions_local_fallback = actions
            .as_ref()
            .is_some_and(VrActions::reference_space_is_local_fallback);
        if frame_driver.space_is_local_fallback() || actions_local_fallback {
            log::warn!(
                "VR: STAGE reference space unavailable, using LOCAL; floor/eye-height calibration is T2"
            );
        }
        // Head-locked 2D UI quad layer: a fixed-resolution UI swapchain on the same OpenXR
        // session/wgpu device as the eye swapchain, installed with a VIEW-space panel pose.
        let ui_layer = match UiQuadLayer::from_quat_pos(
            VR_UI_WIDTH_M,
            VR_UI_HEIGHT_M,
            VR_UI_QUAD_ORIENTATION,
            VR_UI_QUAD_OFFSET,
        ) {
            Ok(layer) => layer,
            Err(error) => {
                drop(actions);
                drop(frame_driver);
                drop(session_handle);
                return Err(format!("OpenXR UI quad layer: {error}"));
            }
        };
        let ui_swapchain = match unsafe {
            XrUiSwapchain::create(
                &session_handle,
                &device,
                &adapter,
                VR_UI_WIDTH,
                VR_UI_HEIGHT,
                horizon_xr_gpu::DEFAULT_UI_FORMAT,
            )
        } {
            Ok(swapchain) => swapchain,
            Err(error) => {
                drop(actions);
                drop(frame_driver);
                drop(session_handle);
                return Err(format!(
                    "OpenXR UI swapchain {VR_UI_WIDTH}x{VR_UI_HEIGHT}: {error}"
                ));
            }
        };
        let ui_format = ui_swapchain.format();
        if ui_format != format {
            drop(ui_swapchain);
            drop(actions);
            drop(frame_driver);
            drop(session_handle);
            return Err(format!(
                "OpenXR UI swapchain format {ui_format:?} does not match the eye renderer format {format:?}"
            ));
        }
        // The UI layer lives in the driver's reference space (STAGE, or LOCAL fallback) so
        // each frame can place it either head-locked (menus/title) or on the left wrist (HUD).
        let ui_space = if frame_driver.space_is_local_fallback() {
            UiQuadSpace::Local
        } else {
            UiQuadSpace::Stage
        };
        let ui_log = format!(
            "VR: UI layer {VR_UI_WIDTH}x{VR_UI_HEIGHT} ({ui_format:?}), {VR_UI_WIDTH_M}x{VR_UI_HEIGHT_M} m head-locked / wrist ({ui_space:?})"
        );
        if let Err(error) = frame_driver.set_ui_layer(ui_swapchain, ui_layer, ui_space) {
            drop(actions);
            drop(frame_driver);
            drop(session_handle);
            return Err(format!("install OpenXR UI layer: {error}"));
        }
        log::info!("{ui_log}");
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
            recommended_width,
            recommended_height,
            eye_resolution_scale: scale,
            array_size,
        }))
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn eye_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The runtime's recommended per-eye resolution before `eye_resolution_scale`.
    pub fn recommended_eye_size(&self) -> (u32, u32) {
        (self.recommended_width, self.recommended_height)
    }

    /// The eye resolution scale currently backing the stereo swapchain.
    pub fn eye_resolution_scale(&self) -> f32 {
        self.eye_resolution_scale
    }

    /// Resize the stereo swapchain live to `scale` times the runtime's recommended eye size,
    /// replacing the OpenXR swapchain in place and preserving the UI quad layer. Returns the
    /// new eye size when the swapchain was recreated, or `None` when the size was unchanged.
    pub fn set_eye_resolution(&mut self, scale: f32) -> Result<Option<(u32, u32)>, String> {
        let scale = if scale.is_finite() {
            scale.clamp(0.5, 1.5)
        } else {
            1.0
        };
        let width = ((self.recommended_width as f32 * scale).round() as u32).max(1);
        let height = ((self.recommended_height as f32 * scale).round() as u32).max(1);
        if (width, height) == (self.width, self.height) {
            self.eye_resolution_scale = scale;
            return Ok(None);
        }
        // SAFETY: same live session/Vulkan device as the installed stereo swapchain.
        let replacement = unsafe {
            XrStereoSwapchain::create_vr(
                &self.session_handle,
                &self.device,
                &self.adapter,
                width,
                height,
                self.format,
                self.array_size,
            )
        }
        .map_err(|error| format!("resize OpenXR swapchain to {width}x{height}: {error}"))?;
        if replacement.format != self.format {
            return Err(format!(
                "resized OpenXR swapchain changed format {:?} -> {:?}",
                self.format, replacement.format
            ));
        }
        let old = self
            .frame_driver
            .replace_swapchain(replacement)
            .map_err(|error| format!("replace resized OpenXR swapchain: {error}"))?;
        drop(old);
        self.width = width;
        self.height = height;
        self.eye_resolution_scale = scale;
        Ok(Some((width, height)))
    }

    /// The flat UI quad texture size (pixels) when the UI layer is installed.
    pub fn ui_size(&self) -> (u32, u32) {
        self.frame_driver
            .ui_swapchain()
            .map(XrUiSwapchain::resolution)
            .unwrap_or((VR_UI_WIDTH, VR_UI_HEIGHT))
    }

    /// The latest synchronized left/right aim and grip controller poses.
    ///
    /// Poses are in the OpenXR reference space (`STAGE`, or `LOCAL` fallback), in metres with
    /// `+Y` up and `-Z` forward (`HandPose::pose` gives the usable `horizon_xr::math::Pose`
    /// and `HandPose::forward` the aim ray direction). Each pose's `valid` flag must be
    /// checked: a missing/tracking-lost controller yields `valid = false` with finite fields.
    /// Returns all-invalid poses when controller actions are unavailable.
    ///
    /// Future `game/runtime/vr.rs` wiring can read this from `VrPlatformState` (or
    /// `actions.as_ref().map(VrActions::hand_poses)`) once per frame; the T1b frame loop
    /// already updates it from the hook.
    pub fn hand_poses(&self) -> HandPoses {
        self.actions
            .as_ref()
            .map(VrActions::hand_poses)
            .unwrap_or_default()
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

    /// Build the boot/loading renderer (boot HUD atlas over the fallback landscape) on the
    /// OpenXR device, with no window surface.
    pub fn build_boot_renderer(&self, atlas: &HudAtlas) -> Result<Renderer, String> {
        atlas.font.reset_cache();
        let panorama = Arc::new(crate::gfx::panorama::Faces::environment_fallback(128));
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
    /// and install it in the frame driver (`XrFrameDriver::replace_swapchain`). When the UI
    /// layer's swapchain is the unusable one, recreate it too on the same session/device with
    /// the installed `UiQuadLayer` pose/size/space preserved (`XrFrameDriver::set_ui_layer`).
    pub fn recreate_swapchain(&mut self) -> Result<(), String> {
        // Preserve the installed UI quad descriptor/space before replacing anything. Only
        // recreate the UI swapchain when it exists and the driver marked it unusable.
        let ui_recreate = if self.frame_driver.ui_swapchain().is_some()
            && !self.frame_driver.ui_layer_is_usable()
        {
            let ui = self
                .frame_driver
                .ui_swapchain()
                .expect("checked UI swapchain");
            let layer = *self
                .frame_driver
                .ui_quad_layer()
                .ok_or("UI swapchain installed without a quad layer")?;
            let space = self
                .frame_driver
                .ui_quad_space()
                .ok_or("UI swapchain installed without a quad space")?;
            Some((ui.width(), ui.height(), ui.format(), layer, space))
        } else {
            None
        };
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
        let ui_replacement = match ui_recreate {
            Some((width, height, format, layer, space)) => {
                // SAFETY: same live session/Vulkan device as the stereo swapchain above.
                let ui = unsafe {
                    XrUiSwapchain::create(
                        &self.session_handle,
                        &self.device,
                        &self.adapter,
                        width,
                        height,
                        format,
                    )
                }
                .map_err(|error| {
                    format!("recreate OpenXR UI swapchain {width}x{height}: {error}")
                })?;
                if ui.format() != self.format {
                    return Err(format!(
                        "recreated OpenXR UI swapchain changed format {:?} -> {:?}",
                        self.format,
                        ui.format()
                    ));
                }
                Some((ui, layer, space))
            }
            None => None,
        };
        let old = self
            .frame_driver
            .replace_swapchain(replacement)
            .map_err(|error| format!("replace OpenXR swapchain: {error}"))?;
        drop(old);
        if let Some((ui, layer, space)) = ui_replacement {
            self.frame_driver
                .set_ui_layer(ui, layer, space)
                .map_err(|error| format!("reinstall OpenXR UI layer: {error}"))?;
            log::info!("VR: recreated UI swapchain and reinstalled the quad layer");
        }
        Ok(())
    }
}

/// Whether a swapchain error is recoverable by recreating the swapchain.
pub fn is_swapchain_state(error: &XrGpuError) -> bool {
    matches!(error, XrGpuError::SwapchainState(_))
}
