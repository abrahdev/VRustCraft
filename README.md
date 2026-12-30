<p align="center">
  <img src="https://img.shields.io/badge/Minecraft-Java%2026.3-5D9C3F" alt="Minecraft Java 26.3">
  <img src="https://img.shields.io/badge/Rust-stable-B7410E?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/platform-Meta%20Quest%203-1B1F23" alt="Meta Quest 3">
  <img src="https://img.shields.io/badge/OpenXR-native%20VR-7B2CBF" alt="OpenXR">
  <a href="https://github.com/starling-client/starling"><img src="https://img.shields.io/badge/fork%20of-Starling-F0795A" alt="Fork of Starling"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm%20Shield%20%2B%20Starling%20terms-3B2F7E" alt="PolyForm Shield licence with the Starling Additional Terms"></a>
</p>

<p align="center">
  <a href="#features"><b>Features</b></a> ·
  <a href="docs/vr/CONTROLS.md"><b>Controls</b></a> ·
  <a href="#install-on-quest"><b>Install</b></a> ·
  <a href="packaging/vr/README.md"><b>Build the APK</b></a> ·
  <a href="#project-layout"><b>Project layout</b></a> ·
  <a href="docs/vr/ARCHITECTURE.md"><b>VR docs</b></a> ·
  <a href="https://github.com/starling-client/starling"><b>Starling</b></a> ·
  <a href="https://github.com/ludovic111/horizon"><b>Horizon</b></a>
</p>

# VRustCraft

**VRustCraft** is an unofficial native **OpenXR** VR fork of
[Starling](https://github.com/starling-client/starling), the Android port of
[Horizon](https://github.com/ludovic111/horizon): **Minecraft: Java Edition 26.3 rewritten in Rust**.
It targets **Meta Quest 3** (Horizon OS, `arm64-v8a`) and renders directly to the headset with
OpenXR, Vulkan and `wgpu` — no Java virtual machine, no OpenGL translation layer and no hidden 2D
Android window.

> **Not an official Minecraft product.** VRustCraft is not affiliated with, sponsored or endorsed by
> the Starling project, Horizon, Mojang or Microsoft. It contains no Minecraft code, assets or data:
> use your own legally obtained copy of Minecraft: Java Edition 26.3. Prepared game resources stay on
> your device and are never published.

## Features

- **Native stereo VR:** OpenXR session with per-eye asymmetric projections, Vulkan/`wgpu` rendering,
  stereo title panorama and a boot/loading UI in an OpenXR quad layer.
- **VR Touch Plus controls (remappable):** left stick moves (click sprints), right stick turns
  (click crouches), left trigger places/uses, right trigger breaks/grabs, left/right grab scroll the
  hotbar, X opens inventory, Y teleports, A opens the radial menu, B jumps and Menu pauses; the Meta
  button stays with the system. See [VR controls](docs/vr/CONTROLS.md).
- **Laser-driven UI:** the controller aim beam selects and clicks the headset UI, wrist HUD and
  inventory screens through the normal game screens.
- **Aligned head-following menus:** the title, pause, options and inventory panels follow the
  head square-on by default (no tilt, roll or perspective skew), posed fresh from the current
  eye frame on the 1280×720 UI panel; upright fixed and forearm panels remain available.
- **Procedural title environment fallback:** if the prepared resources lack the vanilla title
  panorama, a generated sky/clouds/sun/hills environment is drawn instead of the old grey
  placeholder.
- **First-person VR body and hand items:** body hidden by default (head and duplicated arms hidden),
  tracked floating forearms or shoulder-anchored arms, and held items placed at the controller palm
  with the bow/tool axis aligned to the aim ray.
- **Roomscale and live settings:** physical horizontal movement walks the player with collision;
  lowering the headset lowers the view naturally, with hands, items, aim and shoulders following.
  Eye resolution, 72–207 Hz refresh rate (Horizon OS 2.7+ Quest 3 extended rates included),
  world scale, HUD placement, Standing/Seated mode, player height, interface placement, body
  visibility, arm mode, auto-sprint, turn mode and every VR controller mapping apply live in
  **Options → Horizon Settings → VR Settings** (stored in `vr.json`). Visual calibration
  offsets (wrist hotbar, menu panel, height bias, world-scale override) can be edited live in
  `vr-tuning.json` beside the import inbox.
- **Stereo anti-aliasing:** per-eye TAA is the VR default, with an FXAA fallback (also applied over
  shader-pack output); eye resolution can be raised to 1.25×/1.5× live for supersampling.
- **Inventory quick actions:** VR buttons for **Pick Block**, **Take Stack** and creative
  **Duplicate** on inventory, container and creative screens.
- **Package import inbox:** copy resource packs, data/content mods (`.hmod`), worlds, prepared
  resource bundles and shader pack files over USB/`adb` without storage permissions or a document
  picker.
- **Built on Starling/Horizon:** vanilla world generation, mobs, redstone, commands, servers,
  resource packs, shader packs and the Horizon mod API come from the Starling/Horizon codebase.

## Status

VRustCraft is in active VR development. Builds have been run and profiled on a physical Meta Quest 3.
Some areas are still in progress:

- Iris/OptiFine world shader packs (`shaders/` format) run per eye in stereo VR; Horizon's own
  `.hshader` packages are not enabled in VR yet. Resource packs and data/content mods use the normal
  game paths.
- Y teleports to the aimed block surface and A opens the existing radial menu; physical
  sneak/jump trackers and advanced arc-teleport tuning are still being completed. The default
  bindings and settings are documented in [docs/vr/CONTROLS.md](docs/vr/CONTROLS.md).
- FSR 3.1 frame generation still targets flat-window presentation only; VR frame synthesis needs
  runtime-level support and is not enabled yet.
- Native Rust mods use `horizon-mod-api` and must match the exact game build; VR mod management and
  compilation inside the headset are not wired yet.
- Release signing is not configured yet; current APKs are debug-signed for sideloading and testing.

## Requirements

- Meta Quest 3 (the manifest also lists Quest 3S, Quest 2 and Quest Pro).
- A legally obtained copy of Minecraft: Java Edition 26.3, either prepared on the headset by the VR
  setup flow or imported as a prepared resource bundle generated from your own copy.
- For building: Linux, Rust 1.95+ with the `aarch64-linux-android` target and `rust-src`, `cargo-ndk`,
  Android SDK platform 36 and build-tools 35.0.0, NDK `28.2.13676358`, JDK 25, Python 3.10+ and
  `adb`.

## Install on Quest

Build the debug APK from source (see [packaging/vr/README.md](packaging/vr/README.md)):

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
python3 packaging/vr/build_vr_apk.py --variant starling --profile quick
python3 packaging/vr/verify_apk.py --variant starling target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
packaging/vr/install_quest.sh --variant starling
```

You can also sideload the APK with `adb install -r <apk>` or Meta Quest Developer Hub (**Add Build** /
**Sideload APK**). After installing, enable Quest Developer Mode if needed and launch **VRustCraft**
from **Library → Unknown Sources**. Package and build details are in
[packaging/vr/README.md](packaging/vr/README.md).

### Adding packs, mods and worlds

The VR APK has no Android document picker. Queue files in the external import inbox:

```text
/sdcard/Android/data/dev.vrustcraft/files/import/
```

The running game installs them into `resourcepacks/`, `shaderpacks/`, `horizon-mods/`, `saves/` or
`resources/` and removes the queued file; files left there are installed on the next launch. From a
PC:

```sh
packaging/vr/import_quest.sh my-resource-pack.zip my-mod.hmod my-world.zip
```

## Project layout

- `crates/horizon-*` — the Horizon engine and platform crates, inherited through Starling.
- `crates/horizon-xr` — pure OpenXR math, comfort settings, input mapping and locomotion policy.
- `crates/horizon-xr-gpu` — isolated `unsafe` OpenXR/Vulkan/`wgpu` bridge and frame driver.
- `crates/horizon-vr-ui` — spatial panel, laser pointer and OpenXR quad-layer logic.
- `crates/horizon-vr-world` — voxel raycast, world interaction and arm IK logic.
- `crates/vr-vivecraft-options` — isolated **LGPL-3.0-or-later** Vivecraft settings port.
- `crates/vr-probe` — standalone OpenXR + Vulkan multiview probe.
- `crates/horizon-android` / `crates/horizon-client/src/vr/` — Android `NativeActivity` entrypoint
  and VR runtime integration (session, boot/setup, UI quad, input, lifecycle).
- `packaging/vr/` — Quest APK manifests, build/verify scripts, OpenXR loader, install and import
  helpers.
- `docs/vr/` — VR architecture, integration notes, controls, build and device-test documentation.
- `mods/horizon/` — Horizon exporter Java sources bundled into the on-device preparation kit.

## Mods

- **Content mods (`.hmod`):** data-only mods with blocks, items, recipes, world generation and assets;
  import them into the inbox and turn them on in **Options → Mods**.
- **Native mods:** Rust crates built against the exact VRustCraft build with `horizon-mod-api`, loaded
  by the mod host after build-identity and hash verification. See the upstream
  [modding documentation](docs/modding/src/introduction.md).

## Upstream and credits

VRustCraft is a fork of [Starling](https://github.com/starling-client/starling), which combines
Starling and Horizon Android; Starling is a fork of [Horizon](https://github.com/ludovic111/horizon)
by Ludovic Marie. Starling was co-founded by JuanLuci ([@JuanLuci](https://github.com/JuanLuci)) and
Vasysik ([@Vasysik](https://github.com/Vasysik)). VRustCraft builds on their Android port, renderer
and game engine. The `horizon-xr-gpu` bridge is adapted from Helio/indite work; the
`vr-vivecraft-options` crate is a Rust port/derivative of Vivecraft 1.17's VR settings and remains
isolated under LGPL-3.0-or-later.

See [docs/vr/ARCHITECTURE.md](docs/vr/ARCHITECTURE.md),
[docs/vr/INTEGRATION.md](docs/vr/INTEGRATION.md),
[docs/vr/BUILD.md](docs/vr/BUILD.md) and [docs/vr/CONTROLS.md](docs/vr/CONTROLS.md) for details.

## Licence

The [PolyForm Shield licence with the Starling Additional Terms](LICENSE) covers this fork
(VRustCraft). Code published before the change, Horizon's included, stays under its
[MIT licence](LICENSES/MIT-Horizon.txt). Dependencies keep their own licences; the isolated
`crates/vr-vivecraft-options` crate is **LGPL-3.0-or-later** (see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [LICENSES/IMPORTS](LICENSES/IMPORTS)).
No QuestCraft/Pojlib/Unity code is used. Minecraft is a trademark of Mojang Synergies AB; Minecraft
code and assets belong to Mojang and Microsoft and are covered by the
[Minecraft EULA](https://www.minecraft.net/en-us/eula). Prepared resources stay on your device and
are never published.
