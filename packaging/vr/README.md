# VRustCraft Quest APKs

This directory builds VRustCraft Meta Quest 3 APKs with a native **OpenXR** session and a native
`android.app.NativeActivity` (`android:hasCode="false"`, no Java/Kotlin/dex). The APKs ship no
Minecraft data. Two variants are built by the same script:

- **`probe`** (default): the F1 OpenXR probe (`libvr_probe.so`, package `dev.vrustcraft.probe`, version
  `0.1.0-probe`). It renders a standalone stereo multiview scene with controllers and block placement.
- **`starling`** (`--variant starling`): the VRustCraft game in VR-first mode
  (`libhorizon_android.so`, package `dev.vrustcraft`, version `0.2.0-vr-dev`), with the Khronos
  OpenXR loader, the preparation kit and the VR-first activity manifest
  (`AndroidManifest.starling.xml`). The CLI variant name (`starling`) is kept for compatibility with
  the upstream build tooling.

## Build

Prerequisites on the build machine:

- Rust with the `aarch64-linux-android` target and `rust-src` component
  (`rustup target add aarch64-linux-android`, `rustup component add rust-src`)
- [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk)
- Android SDK with platform `android-36`, build-tools `35.0.0`, and **exactly NDK `28.2.13676358`**
  (`build_vr_apk.py` validates `source.properties` and refuses another NDK instead of falling back)
- JDK 25 (runtime for `apksigner`; the debug keystore is committed, so `keytool` is not needed),
  Python 3.10+
- Repository inputs for the on-device preparation kit (`research-lock.json`,
  `crates/horizon-prepare/src/exporters.rs`, the exporter Java sources under
  `mods/horizon/src/test/java/dev/horizonlab/parity/` and the verified `exporters/` bundle). No
  Mojang jars are downloaded or packaged by this script.

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
export CARGO_TARGET_DIR="$PWD/target/t3b-runtime"   # keep one warm cache
python3 packaging/vr/build_vr_apk.py --variant starling --profile quick
# Fast local edit-build-test loop (incremental, opt-level 1):
python3 packaging/vr/build_vr_apk.py --variant starling --profile iterate
# Package an already built library:
python3 packaging/vr/build_vr_apk.py --variant starling --profile quick --no-build
# Probe variant:
python3 packaging/vr/build_vr_apk.py
# Automatic adb install after building:
python3 packaging/vr/build_vr_apk.py --variant starling --profile iterate --install
```

Use `--profile iterate` while changing code: it enables incremental compilation and builds the
whole graph at `opt-level = 1`. Use `--profile quick` for performance tests and release candidates
(it keeps the renderer at full optimization and builds deterministically), and `--no-build` when
only packaging files changed.

`--label` and `--application-id` overrides are validated and XML-escaped in a single substitution
pass. When compiling the library (without `--no-build`), `build_library` exports
`HORIZON_VR_BUILD=1` for the game variant so it starts in VR-first mode even when the launcher intent
omits the VR category.

### Output

The game APK is written to:

```text
target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
```

It contains:

- `AndroidManifest.xml` and `resources.arsc`
- `assets/prepare-kit.zip`: Horizon/Starling's own exporter sources, `research-lock.json`,
  `exporters/` manifest and verified exporter classes (no jars and no Mojang assets)
- `lib/arm64-v8a/libhorizon_android.so`: the `horizon-android` cdylib exporting
  `ANativeActivity_onCreate` and `android_main`
- `lib/arm64-v8a/libopenxr_loader.so`: the bundled Khronos OpenXR loader (1.1.65, Apache-2.0)
- `lib/arm64-v8a/libhorizon_java.so`, `libhorizon_javac.so` and `libc++_shared.so`: native launchers
  for the JDK 25 runtime fetched during resource preparation
- the signer's `META-INF/*`

There is no `classes.dex`, no Android Java/Kotlin code, no embedded JVM and no Minecraft login or
game data.

The probe APK (`target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk`) contains only `libvr_probe.so`
and the OpenXR loader.

The debug keystore `vrustcraft-debug.keystore` (alias `vrustcraft`, store/key password `android`) is
public and only for development. Release builds need a private keystore and `verify_apk.py
--signer-sha256 <certificate-sha256>`; never publish the debug key.

## Static verification

```sh
python3 packaging/vr/verify_apk.py --variant starling \
  target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
```

`verify_apk.py` checks without a headset:

- **Manifest:** exact package/version/SDKs, exact permission set (no extra permissions), OpenXR broker
  `<queries>`, `hasCode=false`, `extractNativeLibs=true`, `NativeActivity` exported, exactly one
  launch/VR intent-filter containing `MAIN` + `LAUNCHER` + `com.oculus.intent.category.VR` +
  `org.khronos.openxr.intent.category.IMMERSIVE_HMD`, no extra components and no risky XML attributes.
  For the game variant it also requires `allowBackup="false"` and non-enabled `fullBackupContent`.
- **Signature:** `apksigner verify`, APK Signature Scheme v2/v3, single signer, pinned signer SHA-256
  and 16 KiB `zipalign -P 16` alignment.
- **ZIP:** exact allowlist, CRC/no duplicates, `arm64-v8a` only, uncompressed native libraries and
  normalized timestamps/permissions for the game variant.
- **ELF:** AArch64, 16 KiB LOAD alignment, resolved system `NEEDED` libraries, pinned OpenXR loader
  SHA-256, `ANativeActivity_onCreate`/`android_main` exports, PIE flags and pinned launcher/library
  hashes.
- **Prepare kit:** `verify_prepare_kit` pins `research-lock.json`, exporter manifest and exporter key
  hashes, validates every exporter `.class`, compares each entry byte-for-byte against the checkout
  and rejects any `.jar`, unexpected `.java` or unexpected `.class`.

The game variant is reproducible from identical inputs and toolchain versions (fixed ZIP timestamps,
normalized permissions and sorted prepare-kit entries), although host zlib/JDK/`apksigner` versions
still affect compressed bytes; entry contents are anchored by pinned hashes and repository
comparison.

## Sideload on Quest 3

1. Enable **Developer Mode** for the headset in the Meta Horizon mobile app and connect USB.
2. Accept the USB debugging prompt in the headset.
3. `adb devices` should list the headset. Install with:
   ```sh
   packaging/vr/install_quest.sh --variant starling
   packaging/vr/install_quest.sh --variant starling /path/to/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
   packaging/vr/install_quest.sh --variant starling --logs
   ```
   or use `adb install -r <apk>` / Meta Quest Developer Hub → **Add Build** → **Sideload APK**.
4. In the headset, open **Library → Unknown Sources → VRustCraft** (or **VRustCraft VR** for the
   probe). The launch intent carries the VR/OpenXR categories so it starts directly in the headset.
   Launch manually over adb if needed:
   ```sh
   adb shell am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER \
     -c com.oculus.intent.category.VR -n dev.vrustcraft/android.app.NativeActivity
   adb shell am start -n dev.vrustcraft.probe/android.app.NativeActivity
   ```

## Copying packs, mods and worlds to the Quest

The game APK drains an import inbox in its own external files folder instead of using an Android
document picker:

```text
/sdcard/Android/data/dev.vrustcraft/files/import/
```

Use the helper script to push files atomically:

```sh
packaging/vr/import_quest.sh my-resource-pack.zip my-shader-pack.zip my-mod.hmod my-world.zip
# or directly:
adb push my-mod.hmod /sdcard/Android/data/dev.vrustcraft/files/import/
```

The app installs queued files while running (or on the next launch) into `resourcepacks/`,
`shaderpacks/`, `horizon-mods/`, `saves/` or `resources/`, removing the queued file after install.
Iris/OptiFine shader packs run per eye in stereo VR (Horizon `.hshader` packages remain disabled).
Resource packs, data/content mods and worlds use the normal game paths.

## What the probe does

- Loads the bundled Khronos OpenXR loader and creates an OpenXR/Vulkan session via
  `XR_KHR_vulkan_enable2` with `XR_KHR_android_create_instance`.
- Creates a stereo `XrSwapchain` (`arraySize = 2`) and renders sky, grid and rotating cubes in one
  Vulkan multiview pass (`viewMask = 0b11`, `VK_KHR_multiview`), with each eye's asymmetric FOV and
  pose from `xrLocateViews`.
- Runs the programmatic OpenXR frame loop and requests 72 Hz when `XR_FB_display_refresh_rate` is
  available.
- Oculus Touch / Touch Plus controls: left stick moves, right stick snap-turns, A recenters, B
  pauses/resumes, right trigger places a block where the aim ray hits the floor, left trigger removes
  the last block and both tracked controllers draw a marker cube at their grip pose.
- Host tests: `cargo test -p vr-probe`.

## Limitations

- Current APKs are debug-signed development builds (~149 MB for the game APK), not store/release
  distribution builds.
- VRustCraft is an active VR fork: some Vivecraft-style locomotion/UI/convenience features and
  native `.hshader` packs remain in progress. See [docs/vr/CONTROLS.md](../../docs/vr/CONTROLS.md),
  [docs/vr/ARCHITECTURE.md](../../docs/vr/ARCHITECTURE.md) and
  [docs/vr/INTEGRATION.md](../../docs/vr/INTEGRATION.md).
- The probe does not render the game; it is the standalone OpenXR/Vulkan multiview demo. Foveation,
  MSAA and passthrough are not included.
- `crates/vr-vivecraft-options` is an isolated LGPL-3.0-or-later derivative/port. Helio/indite
  notices and MIT/Apache texts are in `LICENSES/` and `LICENSES/IMPORTS`.
