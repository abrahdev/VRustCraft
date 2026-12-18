# vr-probe

A minimal "hello VR" OpenXR + raw Vulkan probe for Meta Quest 3 (aarch64 Android).

## What it does

- `android_main` (winit `android-native-activity` glue) extracts the JavaVM and Activity pointers
  from `AndroidApp` and runs OpenXR on the `android_main` thread. No winit event loop is created;
  rendering goes directly into OpenXR swapchain images.
- Loads `libopenxr_loader.so` through `openxr` 0.23 (`Entry::load(&AndroidPlatformInfo)`), enables
  `XR_KHR_vulkan_enable2`, `XR_KHR_android_create_instance` and (when available)
  `XR_KHR_vulkan_swapchain_format_list`.
- Creates the Vulkan 1.1 instance/device through `XR_KHR_vulkan_enable2`, with
  `VkPhysicalDeviceMultiviewFeatures::multiview` enabled on a graphics queue.
- Creates a `PRIMARY_STEREO` session, a `STAGE` reference space (falling back to `LOCAL`, with the
  scene shifted down 1.6 m), and a stereo swapchain with `arraySize = 2` and a preferred
  `B8G8R8A8_SRGB` / `R8G8B8A8_SRGB` format (otherwise the runtime's first format).
- Frame loop: `poll_event`, `wait_frame`, `begin_frame`, `locate_views` (per-eye pose and
  asymmetric FOV), `acquire_image`, `wait_image`, one multiview render pass (`viewMask = 0b11`)
  with a gradient sky, procedural grid floor and five rotating/bobbing lit cubes, `release_image`,
  then `end_frame` with `CompositionLayerProjection`.
- Each eye gets its own `view_proj` from the OpenXR pose (inverse) and FOV, selected in GLSL with
  `gl_ViewIndex`; vertex/fragment work is broadcast to both swapchain layers in a single pass.
- Session states: `READY` begins the session, `STOPPING` ends it and destroys the swapchain,
  `VISIBLE`/non-`FOCUSED` still runs `begin_frame`/`end_frame` (empty layer list) without rendering,
  and `EXITING`/`LOSS_PENDING`/`InstanceLossPending` exit the loop. OpenXR handles (actions, spaces,
  frame stream/waiter, session, instance) are released before the Vulkan device/instance.
- Oculus Touch / Touch Plus action set: left stick moves the locomotion rig, right stick
  snap-turns 30° (about the current head position), right trigger speeds up the cube animation, A
  recentres the rig and B pauses/resumes the animation. Both controllers show a small 3D cube at
  their grip pose. Right trigger also places a coloured block where the right aim ray hits the
  floor (snapped to a 0.2 m grid, max 32, oldest recycled); left trigger removes the last block.
  `xrSyncActions` runs every frame after `xrBeginFrame`, including unfocused frames.
- When `XR_FB_display_refresh_rate` is advertised, the probe asks for 72 Hz (falling back to the
  runtime default if the runtime refuses or does not list 72 Hz).
- Each swapchain colour image has its own depth image/view, so two frames in flight never share a
  depth buffer. `horizon-xr`'s pure `asymmetric_projection_zero_to_one` is reused for the eye
  projections, with a Y reflection applied for Vulkan's clip-space convention.
- Logging: `log` + `__android_log_write` under logcat tag `VRustCraftProbe`.

## Files

- `src/lib.rs` — crate root and `android_main` entry point.
- `src/logging.rs` — logcat logger (stderr on host).
- `src/app.rs` — OpenXR setup, session loop and Vulkan multiview renderer.
- `src/shaders/*.{vert,frag}` — GLSL 450 sources; `*.spv` are compiled with the NDK `glslc`
  (`glslc --target-env=vulkan1.1`), checked in beside the sources and embedded with `include_bytes!`.

## Build

APK packaging lives in `packaging/vr/build_vr_apk.py` (expects `libvr_probe.so` and
`packaging/vr/vendor/openxr/libopenxr_loader.so`). Static check without packaging:

```sh
cargo check -p vr-probe --target aarch64-linux-android
```

Host check (`cargo check -p vr-probe`) compiles `app.rs` and its unit tests; only `android_main`
and the winit dependency are Android-gated.

## Known limitations

- **Not yet run on a physical headset.** Compilation/static checks only so far.
- **Swapchain `arraySize = 1` fallback is monoscopic.** If the runtime rejects `arraySize = 2`,
  the probe retries with one layer and both projection views reference layer 0 (no stereo
  parallax); it logs this. On Quest the `arraySize = 2` multiview path is the intended one.
- No hand tracking, passthrough, foveation, MSAA (sample count 1), depth submission, or Vulkan
  validation layers. Oculus Touch input is deliberately limited to move/snap-turn/trigger/A/B; it is
  not a full game control scheme yet (that lives in `horizon-xr` for F2).
- The Android activity is a NativeActivity; lifecycle is driven through OpenXR session state, not
  a winit event loop.
- `khr_vulkan_swapchain_format_list` is enabled when advertised, but the high-level `openxr` crate
  does not expose the format-list chain struct, so only the standard format selection is used.
