# OpenXR loader vendor drop

- Source: Khronos OpenXR-SDK-Source release 1.1.65, artifact `openxr_loader_for_android-1.1.65.aar`
  (`https://github.com/KhronosGroup/OpenXR-SDK-Source/releases/download/release-1.1.65/openxr_loader_for_android-1.1.65.aar`).
- File: `jni/arm64-v8a/libopenxr_loader.so` copied unmodified to `libopenxr_loader.so`.
- SHA-256: `49a3cb45735a23e596711ba3127e407cd34a0ce2ed09dbd4f1d1839006b96d0f`
- Size: 1,661,048 bytes
- License: Apache License 2.0 (`LICENSE` beside this file); the loader AAR manifest carries
  `SPDX-License-Identifier: Apache-2.0 OR MIT`.
- Dependencies (from `llvm-readelf -d`): `libdl.so`, `liblog.so`, `libandroid.so`, `libm.so`, `libc.so`.
- LOAD segments are aligned to 0x4000 (16 KiB pages).

The loader is the only non-Rust binary shipped by the probe APK. It is not a Mojang file and carries
no game data.
