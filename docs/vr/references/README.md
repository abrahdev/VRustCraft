# Referencias públicas para VRustCraft (solo documentación, en texto)

Fecha de descarga: **2026-12-18** (ampliado 2026-12-19 con comentarios de issue/PR, release 4.0.0 y licencias de Pojlib/QCXR). Rama `vr/mvp`.

Esta carpeta guarda documentación pública de solo texto (Markdown/AsciiDoc convertido)
para diseñar e integrar VR sin depender de la red. **No contiene código fuente** de
Vivecraft ni de QuestCraft, ni binarios, ni imágenes, ni assets de Mojang. Los HTML se
convirtieron a Markdown con `html2text`; los SVG inline en base64 del documento del
loader de Khronos se sustituyeron por un marcador textual. Los bloques de código de
issues/PR/releases de GitHub se omitieron si existían. Tamaño total: 86 archivos, ≈ 1,3 MB
(≈ 1,25 MiB), incluido este índice y `wgpu/OPENXR-NOTES.md`.

Punteros al resto de la documentación VR del repo: `../ARCHITECTURE.md`,
`../INTEGRATION.md`, `../PORTING-PLAN.md`, `../REVIEW.md`, `../VIVECRAFT-REFERENCE.md`,
`../QUESTCRAFT-REFERENCE.md`, `../BUILD.md`, `../DEVICE_TEST.md`, `../AGENT-BRIEF.md`.

## OpenXR (especificación y loader)

Pin: `KhronosGroup/OpenXR-Docs` @ `18ebc0374da23c020ef4c949f9b144ffae6160ef`;
`KhronosGroup/OpenXR-SDK` @ `24a1f2b92d212501a2b1b8d30ffd53abf55fcfa8`.
Cabeceras SPDX de la especificación: `CC-BY-4.0`. Documentación del loader Khronos
(spec 1.1), `https://registry.khronos.org/OpenXR/specs/1.1/loader.html`.

| Archivo | Fuente |
|---|---|
| `openxr/spec/openxr.adoc` | `https://raw.githubusercontent.com/KhronosGroup/OpenXR-Docs/<sha>/specification/sources/openxr.adoc` |
| `openxr/spec/chapters/fundamentals.adoc` | `.../chapters/fundamentals.adoc` |
| `openxr/spec/chapters/api_initialization.adoc` | `.../chapters/api_initialization.adoc` |
| `openxr/spec/chapters/instance.adoc` | `.../chapters/instance.adoc` |
| `openxr/spec/chapters/system.adoc` | `.../chapters/system.adoc` |
| `openxr/spec/chapters/spaces.adoc` | `.../chapters/spaces.adoc` |
| `openxr/spec/chapters/view_configurations.adoc` | `.../chapters/view_configurations.adoc` |
| `openxr/spec/chapters/session.adoc` | `.../chapters/session.adoc` (estados de sesión/ciclo de vida) |
| `openxr/spec/chapters/rendering.adoc` | `.../chapters/rendering.adoc` (swapchains y composition layers) |
| `openxr/spec/chapters/input.adoc` | `.../chapters/input.adoc` (acciones, action spaces, perfiles) |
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

## Meta Quest / Horizon OS (OpenXR nativo Android)

Descargados como Markdown desde el endpoint público `llmstxt` de Meta Developer Center
(acceso 2026-12-18). Base: `https://developers.meta.com/vr/llmstxt/documentation/native/android/`.
El contrato de ciclo de vida no tiene una página Meta dedicada: lo cubren
`mobile-openxr-instance-session.md`, `mobile-openxr-frames.md`, `os-missed-frames.md`,
`mobile-openxr-core-concepts.md` y la especificación `openxr/spec/chapters/session.adoc`.

| Archivo | Tema | URL base + sufijo |
|---|---|---|
| `meta/mobile-native-manifest.md` | manifiesto Android VR-first | `mobile-native-manifest.md` |
| `meta/mobile-openxr.md` | soporte OpenXR, loader Android, extensiones | `mobile-openxr.md` |
| `meta/mobile-openxr-core-concepts.md` | handles, structs, conceptos | `mobile-openxr-core-concepts.md` |
| `meta/mobile-openxr-instance-session.md` | instancia, sistema y sesión | `mobile-openxr-instance-session.md` |
| `meta/mobile-openxr-input.md` | Input API, acciones y bindings | `mobile-openxr-input.md` |
| `meta/mobile-openxr-actions-actionsets-bindings.md` | action sets y bindings sugeridos | `mobile-openxr-actions-actionsets-bindings.md` |
| `meta/mobile-openxr-frames.md` | `xrWaitFrame`/`BeginFrame`/`EndFrame` | `mobile-openxr-frames.md` |
| `meta/mobile-openxr-swapchains.md` | swapchains y formatos | `mobile-openxr-swapchains.md` |
| `meta/mobile-display-refresh-rate.md` | `XR_FB_display_refresh_rate` (72/90 Hz) | `mobile-display-refresh-rate.md` |
| `meta/mobile-experimental-features.md` | manifest de features experimentales | `mobile-experimental-features.md` |
| `meta/mobile-build-run-hello-xr-app.md` | build/run de hello_xr en Quest | `mobile-build-run-hello-xr-app.md` |
| `meta/os-fixed-foveated-rendering.md` | FFR (niveles, extensiones) | `os-fixed-foveated-rendering.md` |
| `meta/os-stereo-with-foveated-inset.md` | quad views / foveated inset | `os-stereo-with-foveated-inset.md` |
| `meta/os-missed-frames.md` | frames perdidos, TimeWarp, recuperación | `os-missed-frames.md` |

## Vivecraft (documentación pública, sin código)

`Vivecraft/VivecraftMod` @ `64ab33eb730962d7764000c49250c174742ffed6` (rama
`Multiloader-26.3`), y `jrbudda/Vivecraft_117` @ `b562f40c326c933b2a01a8268890332c4c43b3b4`
(solo su `LICENSE.md`). Web oficial accedida 2026-12-18. `LICENSE.md` incluido como
documento legal; **no se descargó ningún archivo de `src/`**. El `LICENSE.md` de 1.17 atribuye
Minecrift/Vivecraft a Pete Tabram y Mark Browning 2013 bajo «LGPL 3.0 or later» (las cabeceras
Java lo confirman); el de 26.3 dice «Vivecraft itself is licenced under LGPLv3».

| Archivo | Fuente |
|---|---|
| `vivecraft/website-about.md` | `https://www.vivecraft.org/` |
| `vivecraft/website-how-to-play.md` | `https://www.vivecraft.org/how-to-play/` |
| `vivecraft/website-faq.md` | `https://www.vivecraft.org/faq/` |
| `vivecraft/website-steamvr-input.md` | `https://www.vivecraft.org/vivecraft-steamvr-input/` |
| `vivecraft/wiki-stub.md` | `https://raw.githubusercontent.com/wiki/Vivecraft/VivecraftMod/Home.md` (stub) |
| `vivecraft/github-README.md` | `https://raw.githubusercontent.com/Vivecraft/VivecraftMod/<sha>/README.md` |
| `vivecraft/LICENSE.md` | `https://raw.githubusercontent.com/Vivecraft/VivecraftMod/<sha>/LICENSE.md` (26.3) |
| `vivecraft/LICENSE-1.17.md` | `https://raw.githubusercontent.com/jrbudda/Vivecraft_117/b562f40c326c933b2a01a8268890332c4c43b3b4/LICENSE.md` (1.17; LGPL 3.0 or later) |
| `vivecraft/LGPL-3.0.txt` | `https://www.gnu.org/licenses/lgpl-3.0.txt` (texto canónico) |
| `vivecraft/GPL-3.0.txt` | `https://www.gnu.org/licenses/gpl-3.0.txt` (texto canónico) |
| `vivecraft/releases/26.3-1.3.19.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/26.3-1.3.19` |
| `vivecraft/releases/1.21.9-1.3.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.9-1.3.0` |
| `vivecraft/releases/1.21.1-1.2.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.21.1-1.2.0` |
| `vivecraft/releases/1.19.2-1.0.0.md` | `https://github.com/Vivecraft/VivecraftMod/releases/tag/1.19.2-1.0.0` |
| `vivecraft/github-pr-481.md` | `https://github.com/Vivecraft/VivecraftMod/pull/481` (metadatos, estado draft y comentario) |
| `vivecraft/github-issue-413.md` | `https://github.com/Vivecraft/VivecraftMod/issues/413` (texto y 8 comentarios) |

## QuestCraft (README y documentación; sin código)

`QuestCraftPlusPlus/QuestCraft` @ `70a21e9bd3aa08a22c1a4e748619058898de2817`;
`Pojlib` @ `55b47b7988eb6be355abfd1cd953acdb0b298339`;
`QCXR-XR-Wrapper` @ `5aeb178085f36e3f4db70a548330d05f34bdf897`.
El repo principal no tiene archivo `LICENSE`: solo se guarda documentación/README.
Las notas legales están en `../PORTING-PLAN.md` y `../QUESTCRAFT-REFERENCE.md`.

| Archivo | Fuente |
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

Nota: `https://docs.questcraft.org/getting-started/features/` estaba enlazado en la web
pero devolvía 404 el 2026-12-18; no se incluye.

## wgpu 30 / wgpu-hal / OpenXR

Pin: tag `v30.0.1` (objeto `2b453fca8cdd03f3e24d3d0bb0f591373ac01d7a`, commit
`40f4a34ebaf56f9a046231f54125ad046239d3f3`). Licencia wgpu: MIT/Apache-2.0.
`docs.rs` 30.0.1 convertido a Markdown (se conserva la página completa de cada tipo).

| Archivo | Fuente |
|---|---|
| `wgpu/README.md` | `https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/README.md` |
| `wgpu/CHANGELOG-v30.md` | `https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/CHANGELOG.md` (extracto v30.0.1/v30.0.0) |
| `wgpu/docs/wgpu-instance.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Instance.html` |
| `wgpu/docs/wgpu-adapter.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Adapter.html` |
| `wgpu/docs/wgpu-device.md` | `https://docs.rs/wgpu/30.0.1/wgpu/struct.Device.html` |
| `wgpu/docs/wgpu-hal-vulkan-instance.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Instance.html` |
| `wgpu/docs/wgpu-hal-vulkan-adapter.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Adapter.html` |
| `wgpu/docs/wgpu-hal-vulkan-device.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Device.html` |
| `wgpu/docs/wgpu-hal-vulkan-texture-memory.md` | `https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/enum.TextureMemory.html` |
| `wgpu/issues/10564.md` | `https://github.com/gfx-rs/wgpu/issues/10564` (versión Vulkan del device no limitada a la instancia; caso Quest/OpenXR) |
| `wgpu/issues/6142.md` | `https://github.com/gfx-rs/wgpu/issues/6142` (`drop_guard` en `Instance::from_raw` vs `texture_from_raw`) |
| `wgpu/OPENXR-NOTES.md` | Notas propias que resumen la integración y enlazan lo anterior |

## Uso y atribución

- Los archivos conservan su cabecera `<!-- Fuente: ... -->` (o el copyright original en
  `.adoc`/`LICENSE`); este índice sirve de registro de URLs y fechas.
- Khronos: especificación y loader bajo CC-BY-4.0/Apache-2.0 según cabecera de cada
  archivo; Meta: documentación © Meta Platforms; Vivecraft: documentación y
  `LICENSE.md` LGPLv3; QuestCraft/Pojlib/wrapper: solo README y docs públicos;
  wgpu: MIT/Apache-2.0.
- Estas referencias son material de consulta para reimplementación clean-room. La única
  excepción deliberada es `crates/vr-vivecraft-options`, ya existente como derivado/portado
  LGPL-3.0-or-later aislado (no clean-room) con aviso en `THIRD_PARTY_NOTICES.md`, fuente y textos
  de licencia en el crate y registro en `LICENSES/IMPORTS` (ver `../PORTING-PLAN.md` y
  `../../../LICENSES/IMPORTS`); cualquier traducción nueva de código fuente de Vivecraft (LGPLv3)
  debe seguir esa misma regla. De QuestCraft/Pojlib/QCXR-XR-Wrapper no se reutiliza código sin
  resolver su licencia. Los avisos de Helio/indite del puente `horizon-xr-gpu` están en
  `../../../LICENSES/` y `../../../LICENSES/IMPORTS` con sus commits.
- Estado de las builds VRustCraft: **no hay prueba en visor físico**; ver `../DEVICE_TEST.md` y
  `../REVIEW.md`.
