# VRustCraft VR APKs (F1 probe and Starling VR-first)

This directory builds installable, debug-signed Meta Quest 3 APKs with an **OpenXR** session and a
native `android.app.NativeActivity` (`android:hasCode="false"`, no Java/Kotlin/dex). It ships no
Minecraft data. There are two variants built from the same script:

- **`probe`** (default): the F1 probe (`libvr_probe.so`, package `dev.vrustcraft.probe`, version
  `0.1.0-probe`). It renders a stereo scene with `VK_KHR_multiview` (one array swapchain,
  `arraySize = 2`), controllers and block placement.
- **`starling`** (`--variant starling`): the Starling game in VR-first mode
  (`libhorizon_android.so`, package `dev.vrustcraft`, version `0.2.0-vr-dev`), with the Khronos OpenXR
  loader, the Starling Java launchers, the preparation kit and the hardened VR-first activity manifest
  (`AndroidManifest.starling.xml`).

Neither APK has been run on a physical headset in the environment that produced this tree.

## Build

Prerequisites on the build machine:

- Rust with the `aarch64-linux-android` target and `rust-src` component (`rustup target add
  aarch64-linux-android`, `rustup component add rust-src`)
- [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk)
- Android SDK with platform `android-36`, build-tools `35.0.0`, and **exactly NDK `28.2.13676358`**
  (`build_vr_apk.py` validates `source.properties` and refuses another NDK instead of falling back)
- JDK 25 (runtime for `apksigner`; no `keytool` is needed: the debug keystore is committed), Python 3.10+
- The repo-side prepare-kit inputs (`research-lock.json`, `crates/horizon-prepare/src/exporters.rs`,
  `mods/horizon/src/test/java/dev/horizonlab/parity/*.java` and the verified `exporters/` bundle);
  no Mojang jars are downloaded or packaged by this script.

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
python3 packaging/vr/build_vr_apk.py                    # probe: libvr_probe.so + APK
python3 packaging/vr/build_vr_apk.py --variant starling # Starling VR-first: libhorizon_android.so + APK
python3 packaging/vr/build_vr_apk.py --no-build          # package the already built library
python3 packaging/vr/build_vr_apk.py --variant starling --no-build
python3 packaging/vr/build_vr_apk.py --install          # adb install -r the probe APK
python3 packaging/vr/build_vr_apk.py --variant starling --install
```

`--label` and `--application-id` overrides are validated (package/library-name shape, no control
characters) and XML-escaped with `xml.sax.saxutils` in a single substitution pass, so they cannot
inject manifest elements or accidentally re-expand another placeholder.

When compiling the library (not with `--no-build`), `build_library` exports
`HORIZON_VR_BUILD=1` for `--variant starling` only (it is removed from the probe environment). The
T1b Starling entrypoint uses it to default to VR-first mode even when a launcher starts the
activity without `com.oculus.intent.category.VR`; `install_quest.sh` still passes that category
explicitly for Starling.

Outputs:

- Probe: `target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk` (unchanged release `0.1.0-probe`,
  3 494 387 bytes, SHA-256 `2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44`).
- Starling: `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (provisional repackaging before the
  final T1b rebuild, including `ACCESS_NETWORK_STATE`: 148 816 681 bytes, SHA-256
  `b54bc57ce288ce269b4956ebbd47fd4946e99483e23040c684dfff3607183154`). The final APK after the T1b
  rebuild will have a new hash and size; use the value printed by the final build
  (`build_vr_apk: wrote ... sha256 ...`) and update this line then.

Both variants are signed with the public debug-only keystore
[`vrustcraft-debug.keystore`](vrustcraft-debug.keystore) (alias `vrustcraft`, store/key password
`android`; certificate `CN=VRustCraft Debug`, SHA-256
`683163fb51386d1fdbae68c94c4e475e204ddeba13583b5eb7b4d81dc60b464d`; not a secret, never use it for
a release build). `build_vr_apk.py` requires that file and does not generate `target/vr/debug.keystore`;
there is no release-keystore option yet. APKs signed with another key can be checked explicitly with
`verify_apk.py --signer-sha256 <64-hex>`.

## Static verification

```sh
python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
python3 packaging/vr/verify_apk.py --variant starling \
  target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
# Override the expected signer certificate SHA-256 (defaults to the committed debug key):
python3 packaging/vr/verify_apk.py --variant starling --signer-sha256 <64-hex> <apk>
```

`verify_apk.py` checks, without needing a headset:

- Manifest: exact package/version/SDKs; **exact permission set** (no extra permissions);
  OpenXR broker `<queries>` exact; `hasCode=false`; `extractNativeLibs=true`; `NativeActivity`
  `exported=true`; **exactly one launch/VR intent-filter** containing `MAIN` + `LAUNCHER` +
  `com.oculus.intent.category.VR` + `org.khronos.openxr.intent.category.IMMERSIVE_HMD` together;
  no components (`service`/`receiver`/`provider`/extra activity) outside `<queries>`; no risky XML
  attributes (`debuggable`, `testOnly`, cleartext traffic, network security config, data extraction
  rules, legacy external storage, shared user ID, application custom class, …). For Starling it
  requires `android:allowBackup="false"` and non-enabled `fullBackupContent`; the unchanged probe
  release is allowed to omit `allowBackup` (never explicit `true`).
- Signature: `apksigner verify`, APK Signature Scheme v2/v3, single signer, pinned signer SHA-256,
  and 16 KiB `zipalign -P 16` alignment.
- ZIP: exact allowlist for every entry (manifest, resources, exact native libs/assets, signer
  `META-INF/*`), CRC/no duplicates, only `arm64-v8a`, stored uncompressed native libraries, and
  normalized timestamps/permissions for Starling. `verify_prepare_kit` checks the inner
  `assets/prepare-kit.zip` (see below).
- ELF: AArch64, 16 KiB LOAD alignment, resolved `NEEDED` libraries, pinned Khronos OpenXR loader
  SHA-256, Starling exports (`ANativeActivity_onCreate`/`android_main`), launcher `PT_INTERP` +
  `DT_FLAGS_1 PIE`, undefined `dlopen`/`dlsym` imports and Java/launcher markers, and pinned
  SHA-256 for `libstarling_java.so`, `libstarling_javac.so` and `libc++_shared.so`.

## Starling VR-first APK

```sh
python3 packaging/vr/build_vr_apk.py --variant starling
python3 packaging/vr/verify_apk.py --variant starling target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
```

- Output: `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (package `dev.vrustcraft`, label
  `VRustCraft`, versionName `0.2.0-vr-dev`, versionCode 2, `minSdk 32`/`targetSdk 34`).
- Contents: `AndroidManifest.xml`; `resources.arsc`; `assets/prepare-kit.zip` (only Horizon/Starling
  `research-lock.json`, `crates/horizon-prepare/src/exporters.rs`, the exporter Java sources under
  `mods/horizon/src/test/java/dev/horizonlab/parity/` and the verified Horizon exporter classes);
  `lib/arm64-v8a/libhorizon_android.so` (the `horizon-android` cdylib exporting
  `ANativeActivity_onCreate`/`android_main`); `lib/arm64-v8a/libopenxr_loader.so`;
  `lib/arm64-v8a/libstarling_java.so`; `lib/arm64-v8a/libstarling_javac.so`;
  `lib/arm64-v8a/libc++_shared.so`; and the signer's `META-INF/*`. No `classes.dex`, no
  Java/Kotlin code (`hasCode=false`), no Mojang jars/assets, no Minecraft assets or login.
- **`libc++_shared.so` is always packaged in Starling**: `libstarling_java.so`/`libstarling_javac.so`
  `dlopen` it first because the downloaded JDK runtime libraries need it and do not carry it, even
  though `libhorizon_android.so` does not list it in `NEEDED` (`build_vr_apk.py` prints a notice for
  this; `verify_apk.py` requires it).
- Security manifest: Starling sets `android:allowBackup="false"` and
  `android:fullBackupContent="false"` because the app stores sign-in tokens/refresh tokens
  (targetSdk 34 would otherwise default to backup enabled); `dataExtractionRules` is not declared
  (and must be absent in verify) because backups are off. `android:debuggable` is absent, the single
  `NativeActivity` is `exported="true"` with `extractNativeLibs="true"`, and permissions are limited
  to `INTERNET`, `ACCESS_NETWORK_STATE` (needed for DNS/SRV resolution through
  `ConnectivityManager`), `OPENXR` and `OPENXR_SYSTEM`.
- Prepare-kit provenance: `verify_apk.py` does not trust the kit's own manifest. It pins
  `research-lock.json` SHA-256 `aa017053e406df8428676b17da8196f7d31cf75046c15b2d1377276625d68942`,
  `exporters/manifest.json` SHA-256 `1bfbf75e8d4782cf83d206e4528980ac9ae4ca4d8094d5133701b076f337a01c`
  and exporter key `ff776c170bc5d71ccd68068a00842b985dbd38cb0370d31bd3e12731fb08032a`, and compares
  every kit entry byte-for-byte with the repo checkout. It requires `minecraft.version`,
  `minecraft.java_major` (> 0), `minecraft.client_sha1`/`server_sha1` (40 lowercase hex),
  validates every exporter `.class` (`CAFEBABE` magic and internal name matching
  `dev/horizonlab/parity/...`), and rejects any `.jar`, any `.java` outside
  `mods/horizon/src/test/java/dev/horizonlab/parity/` and any `.class` outside
  `exporters/{server,client}/dev/horizonlab/parity/`. `build_vr_apk.py` applies the same
  exact-`.class`-set + magic/package validation to the cached `exporters/` bundle and regenerates it
  from local pinned inputs if it does not match. If those repo sources/classes/launchers change
  deliberately, update the corresponding pinned hashes in `verify_apk.py` in the same change.
- **Determinism and reproducibility**: Starling ZIP entries (including the native libraries and
  signer `META-INF` entries) are written with fixed timestamp `2026-01-01 00:00:00` and normalized
  `0644` permissions (libraries stored uncompressed before `zipalign -P 16`; `apksigner` preserves
  those timestamps). `prepare-kit.zip` entries are sorted with the same fixed timestamp/permissions.
  The exporter key strips CR from `exporters.rs`, the parity `.java` sources and
  `research-lock.json` (same normalization as Rust). The launcher/`libc++_shared.so` SHA-256 values
  are reproducible with NDK `28.2.13676358`, build-tools `35.0.0`, and the current
  `packaging/android/native/java_launcher.c`; `libc++_shared.so` is the NDK sysroot copy
  (`ab4e6c71...`). Two consecutive `--variant starling --no-build` builds from the same inputs
  produced identical APK bytes (`b54bc57c...`). However **zlib/Python and the JDK/`apksigner` are not
  pinned by the repo**: the compressed bytes of `prepare-kit.zip` (and thus its whole-file SHA-256)
  can vary across host zlib versions, and `apksigner`/`aapt2`/JDK versions must match for cross-host
  byte identity; entry contents are anchored by pinned per-file hashes/repo comparison instead.
  Byte-for-byte determinism is applied to the Starling variant; the probe packaging path is kept
  unchanged so its release hash does not move.
- **Starling now starts in VR (T1b)**: the T1b work in the working tree (uncommitted) wires the shared
  Android preamble and lifecycle (Pause/Resume/Stop/Destroy), the stereo boot/progress/error screen
  without a winit window, handoff to the real `Game` with a windowless `Renderer::new_vr`, and the
  OpenXR frame loop (`run_frame_multi` + `Game::idle`, one `Frame` per XR frame drawn to both eyes with
  `render_eye_to_view`). The provisional APK above was repackaged from the existing
  `target/pack-starling/.../quick/libhorizon_android.so` before the latest T1b fixes, and none of it
  has been run on a headset. Still pending: spatial quad-layer UI + laser (T3b), world interaction
  with `horizon-vr-world` (T4b), setup/login/resource download in VR without dex (T6), real multiview
  / one GPU wait / FFR / 72↔90 Hz, and the physical Quest test.

## Sideload on Quest 3

1. Enable Developer Mode for the headset in the Meta Horizon mobile app and connect USB.
2. Accept the USB debugging prompt in the headset.
3. `adb devices` shows the headset, then run `python3 packaging/vr/build_vr_apk.py --install` (probe)
   or `python3 packaging/vr/build_vr_apk.py --variant starling --install`, or install a built APK via
   the helper:
   ```sh
   packaging/vr/install_quest.sh --variant starling
   packaging/vr/install_quest.sh --variant probe /path/to/probe.apk
   packaging/vr/install_quest.sh --starling /path/to/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
   packaging/vr/install_quest.sh --variant starling --logs
   ```
   (`install_quest.sh` accepts `--variant probe|starling` or `--probe`/`--starling`, a positional APK
   or `--apk PATH`, and `--logs`; it only installs with `adb install -r`, clears logcat, force-stops
   and starts the activity, with no destructive commands. For Starling it launches with
   `am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -c
   com.oculus.intent.category.VR -n dev.vrustcraft/android.app.NativeActivity` so it selects the VR
   intent-filter instead of falling back to the flat path; the probe keeps its plain
   `am start -n dev.vrustcraft.probe/android.app.NativeActivity`.)
4. In the headset: **Library → Unknown Sources → VRustCraft VR** (probe) or **VRustCraft** (Starling)
   (labels may be localized by Horizon OS). The OpenXR runtime is started by the
   `org.khronos.openxr.intent.category.IMMERSIVE_HMD` + `com.oculus.intent.category.VR` categories;
   `org.khronos.openxr.intent.category.IMMERSIVE_HD` does not exist and is not used.

Launch manually over adb if needed:

```sh
adb shell am start -n dev.vrustcraft.probe/android.app.NativeActivity
adb shell am start -n dev.vrustcraft/android.app.NativeActivity
```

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
  each tracked controller's grip pose. Right trigger places a block where the right aim ray hits the
  floor (grid 0.2 m, max 32); left trigger removes the last one. Each frame has its own depth
  target; OpenXR handles are released before the Vulkan device.
- 9 host tests (`cargo test -p vr-probe`); Android event polling during waits and clean shutdown.

## Limitations (both variants)

- **No physical headset run**: neither APK has been executed on a Quest in this environment; static
  checks and host tests are not a device run. See `docs/vr/DEVICE_TEST.md` for the pending checklists.
- **Starling APK size and signing**: the Starling VR-first APK is a ~149 MB debug build signed with
  the public debug key (`vrustcraft-debug.keystore`, alias `vrustcraft`), not for distribution. It
  has no `classes.dex`/Java (`hasCode=false`) and ships no Minecraft assets or login. The logged
  provisional hash/size predates the final T1b rebuild.
- **Unfinished Starling features**: spatial quad-layer UI/laser (T3b), `horizon-vr-world` interaction
  (T4b), setup/login/resources in VR (T6), full locomotion/comfort wiring, real multiview/one GPU
  wait, FFR and 72↔90 Hz switching are pending. T1b is uncommitted in the working tree; the built
  Starling APK predates its latest fixes.
- **Probe scope**: the probe does not render Starling/Minecraft; it is the F1 stereo/controller demo.
  Foveation, MSAA and passthrough are not included.
- Licences: `crates/vr-vivecraft-options` is an isolated LGPL-3.0-or-later derivative/port (not
  clean-room); Helio/indite notices and MIT/Apache texts are in `LICENSES/` and `LICENSES/IMPORTS`.
