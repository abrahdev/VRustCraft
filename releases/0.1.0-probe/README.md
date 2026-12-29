# VRustCraft 0.1.0-probe — OpenXR APK for Meta Quest 3

**F1** test APK: it starts directly in immersive OpenXR mode (no 2D launcher) and renders a stereo
multiview scene (sky, grid and cubes) with head tracking and basic Oculus Touch controls. **It is
not a Minecraft/Starling build**; see `docs/vr/ARCHITECTURE.md`, `docs/vr/INTEGRATION.md` and
`packaging/vr/README.md`.

- File: `VRustCraft-0.1.0-probe-arm64-v8a.apk` (3,494,387 bytes ≈ 3.5 MB; SHA-256
  `2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44`)
- Package: `dev.vrustcraft.probe`, `minSdk 32`, `targetSdk 34`, `arm64-v8a`
- Signing: public, stable debug key (`packaging/vr/vrustcraft-debug.keystore`, certificate
  `CN=VRustCraft Debug`, SHA-256 fingerprint `683163fb…649d`; not secret and not for distribution)
- Controls: left stick moves, right stick snap-turns 30°, right trigger speeds up the animation, A
  recentres, B pauses/resumes the animation; a cube is drawn at each tracked controller's `grip`
  pose. Left trigger removes the last block. Right trigger places a block on the floor aimed by the
  right controller's `aim` ray (0.2 m grid, max 32).
- Install: `adb install -r VRustCraft-0.1.0-probe-arm64-v8a.apk` or Meta Quest Developer Hub.
- No Mojang assets, jars or code; only the Khronos OpenXR 1.1.65 loader (Apache-2.0).

## Licences and attribution

- `LICENSE`: VRustCraft licence (PolyForm Shield 1.0.0 + Starling Additional Terms 1.0), including
  the Starling contributors' copyright notice. VRustCraft is a free, unofficial fork of
  [Starling](https://github.com/starling-client/starling), not affiliated with, sponsored or
  endorsed by Starling, Horizon, Mojang or Microsoft.
- `THIRD_PARTY_NOTICES.md`: third-party notices for the tree, with licence texts/references for
  `openxr` 0.23.0 / `openxr-sys` 0.15.0 (MIT OR Apache-2.0) and `ash` 0.38.0 (Apache-2.0 OR MIT),
  attribution to Helio (MIT) and indite (Apache-2.0 OR MIT) for the OpenXR↔wgpu-hal bridge adapted
  in `horizon-xr-gpu`, and the LGPL-3.0-or-later notice for the isolated derivative crate
  `vr-vivecraft-options` (ported from Vivecraft settings; not part of this probe APK).
- Licence texts included in this directory: `LICENSE` (PolyForm Shield + Starling Additional Terms),
  `LICENSE-OpenXR-Loader-Apache-2.0.txt` (Apache-2.0 for the unmodified Khronos OpenXR 1.1.65 loader
  shipped in the APK as `lib/arm64-v8a/libopenxr_loader.so`, Copyright (c) 2017-2026 The Khronos
  Group Inc. and contributors), `LICENSE-LGPL-3.0.txt`, `LICENSE-GPL-3.0.txt`,
  `LICENSE-MIT-Helio.txt`, `LICENSE-MIT-indite.txt` and `LICENSE-Apache-2.0-indite.txt`. In the
  repository the third-party texts are also in `LICENSES/` and the `vr-vivecraft-options` texts in
  its crate.
- These notices are distributed beside the APK, not as `assets/` inside the ZIP: static APK
  verification requires a strict allowlist (manifest, `resources.arsc`, the two native libraries and
  `META-INF/*`).
