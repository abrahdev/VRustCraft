# horizon-xr-gpu

`unsafe` bridge between OpenXR (`XR_KHR_vulkan_enable2`) and **wgpu 30.0.1** on Vulkan. It isolates in
one crate the creation of the OpenXR-owned `VkInstance`/`VkDevice`, wrapping its handles with
`wgpu-hal`, exposing OpenXR swapchain images as `wgpu::Texture` and the frame loop (`XrFrameDriver`)
that delivers each eye to the renderer.

## Public API

### Context (`context`)

- `unsafe create_wgpu_instance(&openxr::Instance, SystemId) -> Result<wgpu::Instance, XrGpuError>`
  — calls `graphics_requirements::<Vulkan>` first, picks the Vulkan version in the intersection of
  wgpu's 1.3 preference, the loader and the runtime range, requests `wgpu-hal`'s extensions and
  creates the `VkInstance` with `xrCreateVulkanInstanceKHR`; wraps it with `Instance::from_raw` +
  `wgpu::Instance::from_hal::<Vulkan>`.
- `unsafe create_wgpu_device(&Instance, SystemId, &wgpu::Instance, Features, &[&'static CStr])`
  — obtains the `VkPhysicalDevice` with `xrGetVulkanGraphicsDeviceKHR`, creates the `VkDevice` with
  `xrCreateVulkanDeviceKHR`, requires `Features::MULTIVIEW`, checks the real
  `max_multiview_view_count >= 2` limit and clamps `max_buffer_size <= u32::MAX`; returns
  `(wgpu::Adapter, wgpu::Device, wgpu::Queue, DeviceHandles)`.
- `context::DeviceHandles` — raw copy of `VkInstance`, `VkPhysicalDevice`, `VkDevice`,
  `queue_family_index` and `queue_index`; its `Drop` is a no-op (`wgpu-hal` destroys the `VkDevice`
  when the `Device` drops). `DeviceHandles::session_create_info()` builds the OpenXR
  `SessionCreateInfo`.

### Session (`session`)

- `XrRuntime::load(platform_info, &ApplicationInfo)` — loads the OpenXR loader, creates the
  instance/HMD system, picks `PRIMARY_STEREO` (or `PRIMARY_MONO`) and exposes a non-zero recommended
  size, blend mode and available extensions. On Android it requires `XR_KHR_android_create_instance`
  and uses the caller's `AndroidPlatformInfo`.
- `XrRuntime::create_session(&SessionCreateInfo)` /
  `create_session_with_handles(&DeviceHandles)` — create `XrSession` (`session`, `frame_waiter`,
  `frame_stream`, `view_config`, `blend_mode`, recommended size), validating the view count
  (`PRIMARY_STEREO` = 2, `PRIMARY_MONO` = 1). `pose_from_openxr`/`fov_from_openxr` convert to
  `horizon-xr`'s pure types.

### Swapchain (`swapchain`)

- `negotiate_vr_format(runtime_formats, preferred) -> Result<(u32, wgpu::TextureFormat), XrGpuError>`
  — negotiates only non-sRGB UNORM formats (`Bgra8Unorm` or `Rgba8Unorm`): strips the sRGB suffix
  from `preferred` and tries preferred → `Bgra8Unorm` → `Rgba8Unorm`. If the runtime offers only
  sRGB or unknown formats it returns `XrGpuError::NoVrUnormFormat`.
- `XrStereoSwapchain::create_vr(&Session<Vulkan>, &wgpu::Device, width, height, preferred_format, array_size)`
  — creates the swapchain with the format negotiated by `negotiate_vr_format`. `array_size` is
  requested as given (`>= 2` for `PRIMARY_STEREO`, 1 for `PRIMARY_MONO`); it rejects zero geometry and
  formats whose features/usages the device does not support. `XrStereoSwapchain::create` remains as
  the generic constructor accepting any known format.
- Each `VkImage` is wrapped once with `texture_from_raw(..., TextureMemory::External)` (drop callback
  no-op: OpenXR owns the images) and `Device::create_texture_from_hal::<Vulkan>`; the swapchain keeps
  a clone of the `wgpu::Device` so the `VkDevice` outlives the OpenXR swapchain. It exposes
  `textures()`, `array_views()` (`D2Array`), `layer_views()` (`D2` per layer, image→layer order),
  `texture()/array_view()/layer_view(index[, layer])`, `image_index()`, `is_usable()`,
  `acquire_image()`/`wait_image(timeout)`/`release_image()` (and the combined `acquire()`/`release()`),
  plus `format`, `width`, `height`, `array_size`, `image_count` and
  `wgpu_format_to_vk`/`vk_format_to_wgpu`/`map_texture_usage_to_hal`. A `wait_image` or
  `release_image` failure marks the swapchain unusable (`XrGpuError::SwapchainState`) until the caller
  recreates it.

### Frame driver (`driver`)

- `XrFrameDriver::new(&XrRuntime, XrSession, XrStereoSwapchain)` — creates the `STAGE` space with
  fallback to `LOCAL` (`space_is_local_fallback()`), validates the view configuration and requires
  `array_size >= 2` for `PRIMARY_STEREO` (layers 0 and 1) or 1 layer for `PRIMARY_MONO`.
- `XrFrameDriver::run_frame(draw_eye)` — the callback is
  `FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>`. It polls session/instance events
  (`READY`→begin, `STOPPING`→end, `EXITING`/`LOSS_PENDING`→`FrameOutcome::Exit`), drives
  `wait_frame`/`begin_frame`, validates `locate_views` flags, acquires/waits for the swapchain image,
  calls the callback once per view, releases the image and submits `CompositionLayerProjection`
  (`FrameOutcome::Rendered`). Without focus/valid tracking or when not rendering, it closes the frame
  with empty layers and returns `FrameOutcome::Skipped`. If the callback fails, it releases the image
  and closes with empty layers returning `XrGpuError::EyeDraw`; if `wait_image`/`release_image` fails,
  it marks the swapchain broken and always closes the frame.
- `EyeFrame { index, pose, fov, pose_xr, fov_xr }` and
  `EyeTarget { image_index, layer, texture, view }`: `view` is the `D2` view of that eye's layer and
  `texture` is the full `wgpu` texture of the swapchain image.
- `starling_eye_matrices(pose, fov, near, far)` — returns `(view, projection)`
  (`horizon_xr::math::eye_view` + reversed-Z asymmetric projection) for `Renderer::render_eye`; the
  caller must compose the `stage_from_eye` pose with `world_from_stage` (see the function docs).

## Integration order

```rust
let runtime = unsafe { XrRuntime::load(platform_info, &app_info) }?;
let instance = unsafe { create_wgpu_instance(&runtime.instance, runtime.system) }?;
let (adapter, device, queue, handles) = unsafe {
    create_wgpu_device(
        &runtime.instance,
        runtime.system,
        &instance,
        wanted_features, // Features::MULTIVIEW is always required
        &[],
    )
}?;
let session = unsafe { runtime.create_session_with_handles(&handles) }?;
let swapchain = XrStereoSwapchain::create_vr(
    &session.session,
    &device,
    runtime.recommended_width,
    runtime.recommended_height,
    wgpu::TextureFormat::Bgra8Unorm,
    2, // 2 layers for multiview/PRIMARY_STEREO; 1 for PRIMARY_MONO
)?;
// Pass `swapchain.format` to the renderer's VrGpuInit::format (non-sRGB UNORM)
// along with `runtime.recommended_width`/`height`.
let mut driver = XrFrameDriver::new(&runtime, session, swapchain)?;
driver.run_frame(|eye, target| {
    // starling_eye_matrices(eye.pose, eye.fov, near, far) -> View;
    // renderer.render_eye(&frame, target.texture, view)
    Ok(())
})?;
```

## Status

- Compiles for the host (`cargo check -p horizon-xr-gpu`) and
  `aarch64-linux-android` (`cargo check -p horizon-xr-gpu --target aarch64-linux-android`).
- Integrated with `Renderer::new_vr`/`render_eye_to_view` and the VRustCraft Quest runtime
  (`horizon-client/src/game/runtime/vr.rs`). Current limitations are tracked in
  `docs/vr/INTEGRATION.md` and `docs/vr/REVIEW.md`.
- Does not register `set_device_lost_callback`; the caller can do so on the returned `wgpu::Device`.
- `array_size` is respected as given; a runtime rejecting two layers returns an error and
  `PRIMARY_MONO` uses 1 layer.

See the integration architecture and stereo rendering paths in `docs/vr/INTEGRATION.md` (§1
OpenXR↔wgpu bridge and §2 stereo rendering paths).
