# VRustCraft VR probe (F1)

This directory builds an installable, signed Meta Quest 3 APK that opens an **OpenXR** session and
renders a stereo scene with `VK_KHR_multiview` (one array swapchain, `arraySize = 2`). It is the
first working milestone towards VRustCraft, the VR fork of Starling; it ships no Minecraft data.

## Build

Prerequisites on the build machine:

- Rust with the `aarch64-linux-android` target and `rust-src` component (`rustup target add
  aarch64-linux-android`, `rustup component add rust-src`)
- [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk)
- Android SDK with platform `android-36`, build-tools `35.0.0`, NDK `28.2.13676358`
- JDK 25 (runtime para `apksigner`), Python 3.10+

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
python3 packaging/vr/build_vr_apk.py            # build libvr_probe.so + APK
python3 packaging/vr/build_vr_apk.py --install  # adb install -r the APK (Quest in Developer Mode)
```

Output: `target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk`.

Static checks (manifest categories, signature, ELF, loader, forbidden files):

```sh
python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
```

## Starling VR-first APK

The same script also packages the real Starling game in VR-first mode (NativeActivity, no dex,
`hasCode=false`) with the Khronos OpenXR loader:

```sh
python3 packaging/vr/build_vr_apk.py --variant starling   # libhorizon_android.so + APK
python3 packaging/vr/verify_apk.py --variant starling target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
```

- Output: `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (package `dev.vrustcraft`, label
  `VRustCraft`, versionName `0.2.0-vr-dev`, versionCode 2).
- Contents: `AndroidManifest.xml`, `resources.arsc`, `lib/arm64-v8a/libhorizon_android.so`
  (the `horizon-android` cdylib exporting `ANativeActivity_onCreate`/`android_main`), the OpenXR
  loader, and the signer's `META-INF/*` (plus `libc++_shared.so` only if the ELF needs it).
- The build uses the same pinned debug keystore (`vrustcraft-debug.keystore`, not for
  distribution), flags `-Zbuild-std=std,panic_unwind`, `has-thread-local`, 16 KiB pages and
  `llvm-strip --strip-unneeded`. `verify_apk.py --variant starling` checks the Starling manifest,
  VR categories/permissions, `INTERNET`, Quest devices, exact ZIP allowlist/export symbols,
  signer and ELF alignment.
- No Quest device is available in this environment: the APK is verified statically, not run on a
  headset. The manifest uses `minSdk 32`/`targetSdk 34` and ships no Minecraft data.

## Sideload on Quest 3

1. Enable Developer Mode for the headset in the Meta Horizon mobile app and connect USB.
2. Accept the USB debugging prompt in the headset.
3. `adb devices` shows the headset, then run `python3 packaging/vr/build_vr_apk.py --install`.
4. In the headset: **Library → Unknown Sources → VRustCraft VR** (the label may be localized by
   Horizon OS). The OpenXR runtime is started by the `org.khronos.openxr.intent.category.IMMERSIVE_HMD`
   + `com.oculus.intent.category.VR` categories; `org.khronos.openxr.intent.category.IMMERSIVE_HD`
   does not exist and is not used.

Alternatively use the Meta Quest Developer Hub (MQDH): connect the Quest, pick **Add Build** /
**Sideload APK**, choose the APK above.

## What the probe does

- Loads the bundled Khronos OpenXR loader (`vendor/openxr/libopenxr_loader.so`, 1.1.65, Apache-2.0).
- Creates an OpenXR instance, sessions and spaces (`STAGE` with `LOCAL` fallback) through
  `XR_KHR_vulkan_enable2`; the OpenXR runtime creates the Vulkan instance/device.
- Uses a single stereo `XrSwapchain` (`arraySize = 2`) and a Vulkan multiview render pass
  (`viewMask = 0b11`, `VK_KHR_multiview`) for a sky gradient, a ground grid and rotating cubes, each
  eye with its own asymmetric OpenXR FOV and predicted view pose.
- Runs the OpenXR frame loop (`xrWaitFrame`/`xrBeginFrame`/`xrEndFrame`) and requests 72 Hz when
  `XR_FB_display_refresh_rate` is offered (runtime default otherwise).
- Oculus Touch / Touch Plus controls: left stick moves, right stick snap-turns 30°, right trigger
  speeds the cube animation, A recentres the rig, B pauses/resumes; a small 3D cube is drawn at
  each tracked controller's grip pose. Right trigger places a block where the right aim ray hits
  the floor (grid 0.2 m, max 32); left trigger removes the last one. Each frame has its own depth
  target; OpenXR handles are released before the Vulkan device.

## Not yet in the probe

- It does not render Starling/Minecraft yet. That is the F2 integration tracked in
  `docs/vr/ARCHITECTURE.md` and `docs/vr/INTEGRATION.md`.
- Full Touch Plus action sets for game actions, comfort vignette/teleport settings, foveation and
  the quad-layer UI are F2/F3 work; the pure mapping/comfort/math layer lives in `crates/horizon-xr`.
- Physical headset verification has not been performed in the build environment that produced this
  tree (no Quest was attached over adb). Do not treat static checks as a device run.
