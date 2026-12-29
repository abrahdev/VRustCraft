# Public references for VRustCraft (text documentation only)

Downloaded: **2026-12-18** (updated 2026-12-19 with issue/PR comments, release 4.0.0 and Pojlib/QCXR
licences). Branch `vr/mvp`.

This folder keeps public text-only documentation (Markdown/AsciiDoc converted from HTML) for
designing and integrating VR without depending on the network. **It contains no source code** from
Vivecraft or QuestCraft, no binaries, no images and no Mojang assets. HTML pages were converted to
Markdown with `html2text`; inline base64 SVGs from the Khronos loader document were replaced with a
text marker. Code blocks from GitHub issues/PRs/releases were omitted when present. Total size: 86
files, approximately 1.3 MB (1.25 MiB), including this index and `wgpu/OPENXR-NOTES.md`.

Other VR documentation in the repository: `../ARCHITECTURE.md`, `../INTEGRATION.md`,
`../PORTING-PLAN.md`, `../REVIEW.md`, `../VIVECRAFT-REFERENCE.md`, `../QUESTCRAFT-REFERENCE.md`,
`../BUILD.md`, `../DEVICE_TEST.md` and `../AGENT-BRIEF.md`.

## OpenXR (specification and loader)

Pin: `KhronosGroup/OpenXR-Docs` @ `18ebc0374da23c020ef4c949f9b144ffae6160ef`;
`KhronosGroup/OpenXR-SDK` @ `24a1f2b92d212501a2b1b8d30ffd53abf55fcfa8`.
Specification header SPDX: `CC-BY-4.0`. Khronos loader documentation (spec 1.1):
`https://registry.khronos.org/OpenXR/specs/1.1/loader.html`.

| File | Source |
|---|---|
| `openxr/spec/openxr.adoc` | `https://raw.githubusercontent.com/KhronosGroup/OpenXR-Docs/<sha>/specification/sources/openxr.adoc` |
| `openxr/spec/chapters/fundamentals.adoc` | `.../chapters/fundamentals.adoc` |
| `openxr/spec/chapters/api_initialization.adoc` | `.../chapters/api_initialization.adoc` |
| `openxr/spec/chapters/instance.adoc` | `.../chapters/instance.adoc` |
| `openxr/spec/chapters/system.adoc` | `.../chapters/system.adoc` |
| `openxr/spec/chapters/spaces.adoc` | `.../chapters/spaces.adoc` |
| `openxr/spec/chapters/view_configurations.adoc` | `.../chapters/view_configurations.adoc` |
| `openxr/spec/chapters/session.adoc` | `.../chapters/session.adoc` (session states/lifecycle) |
| `openxr/spec/chapters/rendering.adoc` | `.../chapters/rendering.adoc` (swapchains and composition layers) |
| `openxr/spec/chapters/input.adoc` | `.../chapters/input.adoc` (actions, action spaces, profiles) |
| `openxr/spec/extensions/khr/khr_vulkan_enable2.adoc` | `.../chapters/extensions/khr/khr_vulkan_enable2.adoc` |
| `openxr/spec/extensions/khr/khr_android_create_instance.adoc` | `.../chapters/extensions/khr/khr_android_create_instance.adoc` |
| `openxr/spec/extensions/khr/khr_android_thread_settings.adoc` | `.../chapters/extensions/khr/khr_android_thread_settings.adoc` |
| `openxr/spec/extensions/khr/khr_loader_init.adoc` | `.../chapters/extensions/khr/khr_loader_init.adoc` |
| `openxr/spec/extensions/khr/khr_loader_init_android.adoc` | `.../chapters/extensions/khr/khr_loader_init_android.adoc` |
| `openxr/spec/extensions/khr/khr_vulkan_swapchain_format_list.adoc` | `.../chapters/extensions/khr/khr_vulkan_swapchain_format_list.adoc` |
| `openxr/spec/extensions/fb/fb_display_refresh_rate.adoc` | `.../chapters/extensions/fb/fb_display_refresh_rate.adoc` |
| `openxr/spec/extensions/fb/fb_foveation.adoc` | `.../chapters/extensions/fb/fb_foveation.adoc` |
| `openxr/spec/extensions/fb/fb_foveation_configuration.adoc` | `.../chapters/extensions/fb/fb_foveation_configuration.adoc` |
| `openxr/spec/extensions/fb/fb_foveation_vulkan.adoc` | `.../chapters/extensions/fb/fb_foveation_vulkan.adoc` |
| `openxr/spec/extensions/fb/fb_swapchain_update_state.adoc` | `.../chapters/extensions/fb/fb_swapchain_update_state.adoc` |
| `openxr/spec/extensions/fb/fb_swapchain_update_state_vulkan.adoc` | `.../chapters/extensions/fb/fb_swapchain_update_state_vulkan.adoc` |
| `openxr/spec/extensions/meta/meta_touch_controller_plus.adoc` | `.../chapters/extensions/meta/meta_touch_controller_plus.adoc` |
| `openxr/spec/extensions/meta/meta_vulkan_swapchain_create_info.adoc` | `.../chapters/extensions/meta/meta_vulkan_swapchain_create_info.adoc` |
| `openxr/spec/extensions/meta/meta_foveation_eye_tracked.adoc` | `.../chapters/extensions/meta/meta_foveation_eye_tracked.adoc` |
| `openxr/loader/loader-design.md` | `https://registry.khronos.org/OpenXR/specs/1.1/loader.html` (HTML→MD) |
| `openxr/loader/openxr-sdk-README.md` | `https://raw.githubusercontent.com/KhronosGroup/OpenXR-SDK/<sha>/README.md` |

## Meta Quest / Horizon OS (native Android OpenXR)

Downloaded as Markdown from Meta Developer Center's public `llmstxt` endpoint (accessed 2026-12-18).
Base: `https://developers.meta.com/vr/llmstxt/documentation/native/android/`.
The lifecycle contract has no dedicated Meta page: it is covered by
`mobile-openxr-instance-session.md`, `mobile-openxr-frames.md`, `os-missed-frames.md`,
`mobile-openxr-core-concepts.md` and the specification's `openxr/spec/chapters/session.adoc`.

| File | Topic | Base URL + suffix |
|---|---|---|
| `meta/mobile-native-manifest.md` | Android VR-first manifest | `mobile-native-manifest.md` |
| `meta/mobile-openxr.md` | OpenXR support, Android loader, extensions | `mobile-openxr.md` |
| `meta/mobile-openxr-core-concepts.md` | handles, structs, concepts | `mobile-openxr-core-concepts.md` |
| `meta/mobile-openxr-instance-session.md` | instance, system and session | `mobile-openxr-instance-session.md` |
| `meta/mobile-openxr-input.md` | Input API, actions and bindings | `mobile-openxr-input.md` |
| `meta/mobile-openxr-actions-actionsets-bindings.md` | action sets and suggested bindings | `mobile-openxr-actions-actionsets-bindings.md` |
| `meta/mobile-openxr-frames.md` | `xrWaitFrame`/`BeginFrame`/`EndFrame` | `mobile-openxr-frames.md` |
| `meta/mobile-openxr-swapchains.md` | swapchains and formats | `mobile-openxr-swapchains.md` |
| `meta/mobile-display-refresh-rate.md` | `XR_FB_display_refresh_rate` (72/90 Hz) | `mobile-display-refresh-rate.md` |
| `meta/mobile-experimental-features.md` | experimental feature manifest | `mobile-experimental-features.md` |
| `meta/mobile-build-run-hello-xr-app.md` | build/run hello_xr on Quest | `mobile-build-run-hello-xr-app.md` |
| `meta/os-fixed-foveated-rendering.md` | FFR (levels, extensions) | `os-fixed-foveated-rendering.md` |
| `meta/os-stereo-with-foveated-inset.md` | quad views / foveated inset | `os-stereo-with-foveated-inset.md` |
| `meta/os-missed-frames.md` | missed frames, TimeWarp, recovery | `os-missed-frames.md` |

## Vivecraft (public documentation, no source code)

`Vivecraft/VivecraftMod` @ `64ab33eb730962d7764000c49250c174742ffed6` (branch
`Multiloader-26.3`), and `jrbudda/Vivecraft_117` @ `b562f40c326c933b2a01a8268890332c4c43b3b4`
(its `LICENSE.md` only). Official website accessed 2026-12-18. `LICENSE.md` is included as a legal
document; **no file from `src/` was downloaded**. The 1.17 `LICENSE.md` credits Minecrift/Vivecraft
to Pete Tabram and Mark Browning 2013 under “LGPL 3.0 or later” (the Java headers confirm this); the
26.3 one says “Vivecraft itself is licenced under LGPLv3”.

| File | Source |
|---|---|
| `vivecraft/website-about.md` | `https://www.vivecraft.org/` |
| `vivecraft/website-how-to-play.md` | `https://www.vivecraft.org/how-to-play/` |
| `vivecraft/website-faq.md` | `https://www.vivecraft.org/faq/` |
| `vivecraft/website-steamvr-input.md` | `https://www.vivecraft.org/vivecraft-steamvr-input/` |
| `vivecraft/wiki-stub.md` | `https://raw.githubusercontent.com/wiki/Vivecraft/VivecraftMod/Home.md` (stub) |
| `vivecraft/github-README.md` | `https://raw.githubusercontent.com/Vivecraft/VivecraftMod/<sha>/README.md` |
| `vivecraft/LICENSE.md` | `https://raw.githubusercontent.com/Vivecraft/VivecraftMod/<sha>/LICENSE.md` (26.3) |
| `vivecraft/LICENSE-1.17.md` | `https://raw.githubusercontent.com/jrbudda/Vivecraft_117/b562f40c326c933b2a01a8268890332c4c43b3b4/LICENSE.md` (1.17; LGPL 3.0 or later) |
| `vivecraft/LGPL-3.0.txt` | `https://www.gnu.org/licenses/lgpl-3.0.txt` (canonical text) |
| `vivecraft/GPL-3.0.txt` | `https://www.gnu.org/licenses/gpl-3.0.txt` (canonical text) |
| `vivecraft/releases/26.3-1.3.19.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/26.3-1.3.19` |
| `vivecraft/releases/1.21.9-1.3.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.9-1.3.0` |
| `vivecraft/releases/1.21.1-1.2.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.1-1.2.0` |
| `vivecraft/releases/1.19.2-1.0.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.19.2-1.0.0` |
| `vivecraft/github-pr-481.md` | `https://github.com/Vivecraft/VivecraftMod/pull/481` (metadata, draft state and comment) |
| `vivecraft/github-issue-413.md` | `https://github.com/Vivecraft/VivecraftMod/issues/413` (text and 8 comments) |

## QuestCraft (README and documentation; no source code)

`QuestCraftPlusPlus/QuestCraft` @ `70a21e9bd3aa08a22c1a4e748619058898de2817`;
`Pojlib` @ `55b47b7988eb6be355abfd1cd953acdb0b298339`;
`QCXR-XR-Wrapper` @ `5aeb178085f36e3f4db70a548330d05f34bdf897`.
The main repository has no `LICENSE` file: only documentation/README are stored.
Legal notes are in `../PORTING-PLAN.md` and `../QUESTCRAFT-REFERENCE.md`.

| File | Source |
|---|---|
| `questcraft/README.md` | `https://raw.githubusercontent.com/QuestCraftPlusPlus/QuestCraft/<sha>/README.md` |
| `questcraft/releases/6.0.0.md` | `https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/6.0.0` |
| `questcraft/releases/5.0.0.md` | `https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/5.0.0` |
| `questcraft/releases/4.0.1.md` | `https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/4.0.1` |
| `questcraft/releases/4.0.0.md` | `https://github.com/QuestCraftPlusPlus/QuestCraft/releases/tag/4.0.0` |
| `questcraft/pojlib-README.md` | `https://raw.githubusercontent.com/QuestCraftPlusPlus/Pojlib/<sha>/README.md` |
| `questcraft/pojlib-LICENSE.md` | `https://raw.githubusercontent.com/QuestCraftPlusPlus/Pojlib/<sha>/LICENSE` (LGPLv3) |
| `questcraft/qcxr-wrapper-README.md` | `https://raw.githubusercontent.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/<sha>/README.md` |
| `questcraft/qcxr-wrapper-LICENSE.md` | `https://raw.githubusercontent.com/QuestCraftPlusPlus/QCXR-XR-Wrapper/<sha>/LICENSE` (LGPLv3) |
| `questcraft/docs/getting-started-introduction.md` | `https://docs.questcraft.org/getting-started/introduction/` |
| `questcraft/docs/getting-started-setup.md` | `https://docs.questcraft.org/getting-started/setup/` |
| `questcraft/docs/getting-started-structure.md` | `https://docs.questcraft.org/getting-started/structure/` |
| `questcraft/docs/pojlib-features.md` | `https://docs.questcraft.org/pojlib/features/` |
| `questcraft/docs/wrapper-features.md` | `https://docs.questcraft.org/wrapper/features/` |
| `questcraft/docs/faq.md` | `https://docs.questcraft.org/faq/` |
| `questcraft/docs/changelog.md` | `https://docs.questcraft.org/changelog/` |

Note: `https://docs.questcraft.org/getting-started/features/` was linked from the website but
returned 404 on 2026-12-18; it is not included.

## wgpu 30 / wgpu-hal / OpenXR

Pin: tag `v30.0.1` (object `2b453fca8cdd03f3e24d3d0bb0f591373ac01d7a`, commit
`40f4a34ebaf56f9a046231f54125ad046239d3f3`). wgpu licence: MIT/Apache-2.0.
`docs.rs` 30.0.1 converted to Markdown (the full page of each type is kept).

| File | Source |
|---|---|
| `wgpu/README.md` | `https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/README.md` |
| `wgpu/CHANGELOG-v30.md` | `https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/CHANGELOG.md` (v30.0.1/v30.0.0 excerpt) |
| `wgpu/docs/wgpu-instance.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Instance.html` |
| `wgpu/docs/wgpu-adapter.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Adapter.html` |
| `wgpu/docs/wgpu-device.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Device.html` |
| `wgpu/docs/wgpu-hal-vulkan-instance.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Instance.html` |
| `wgpu/docs/wgpu-hal-vulkan-adapter.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Adapter.html` |
| `wgpu/docs/wgpu-hal-vulkan-device.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Device.html` |
| `wgpu/docs/wgpu-hal-vulkan-texture-memory.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/enum.TextureMemory.html` |
| `wgpu/issues/10564.md` | `https://github.com/gfx-rs/wgpu/issues/10564` (device Vulkan version not limited to instance; Quest/OpenXR case) |
| `wgpu/issues/6142.md` | `https://github.com/gfx-rs/wgpu/issues/6142` (`drop_guard` in `Instance::from_raw` vs `texture_from_raw`) |
| `wgpu/OPENXR-NOTES.md` | Our notes summarizing the integration and linking the above |

## Use and attribution

- Files keep their `<!-- Source: ... -->` header (or original copyright in `.adoc`/`LICENSE`); this
  index serves as a record of URLs and dates.
- Khronos: specification and loader under CC-BY-4.0/Apache-2.0 per each file's header; Meta:
  documentation © Meta Platforms; Vivecraft: documentation and `LICENSE.md` LGPLv3;
  QuestCraft/Pojlib/wrapper: public README and docs only; wgpu: MIT/Apache-2.0.
- These references are consultation material for clean-room reimplementation. The only deliberate
  exception is the existing `crates/vr-vivecraft-options`, an isolated LGPL-3.0-or-later
  derivative/port (not clean-room) with notice in `THIRD_PARTY_NOTICES.md`, source and licence texts
  in the crate and a record in `LICENSES/IMPORTS` (see `../PORTING-PLAN.md` and
  `../../../LICENSES/IMPORTS`); any new translation of Vivecraft source code (LGPLv3) must follow the
  same rule. No code from QuestCraft/Pojlib/QCXR-XR-Wrapper is reused without resolving its licence.
  Helio/indite notices for the `horizon-xr-gpu` bridge are in `../../../LICENSES/` and
  `../../../LICENSES/IMPORTS` with their commits.
- VRustCraft build status and current limitations are tracked in `../REVIEW.md` and
  `../../CONTROLS.md`.
