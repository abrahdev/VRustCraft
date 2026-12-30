# VRustCraft — arquitectura VR (fork de Starling)

VRustCraft es un fork libre y no oficial de [Starling](https://github.com/starling-client/starling)
para Meta Quest 3 (Horizon OS, arm64-v8a, Snapdragon XR2 Gen 2) con OpenXR y Vulkan. No incluye
código, assets ni binarios de Mojang: el jugador aporta su propia copia legal de Minecraft: Java
Edition. Licencia del fork: PolyForm Shield 1.0.0 + Starling Additional Terms 1.0 (ver `LICENSE`).

## Estado de esta entrega

Fecha 2026-12-19. Base de commits: T1b `e6d8220` (commiteado); primitivas quad OpenXR
`5968efe`/`ec56744`; `horizon-vr-world` `56de8e3`; empaquetado `7b66cf6`/`4a63cb3` y repackaging
provisional `4d8d24f`. Al redactar, `git log`/`git status` muestran además commits y cambios en
curso de otros agentes (`c53a426`, `6c3f05c`, `e4c50f5` y árbol de trabajo) que no se dan por
auditados aquí. **Ninguna build VR se ha probado en visor físico.**

| Fase | Estado | Dónde |
|---|---|---|
| F0 — informe de arquitectura | Hecho | este documento, `docs/vr/F0-REPORT.md` |
| F1 — “hello VR” OpenXR + multiview | Implementado y empaquetado (9 tests host); **no probado en visor físico**; APK release `0.1.0-probe` sin cambios y verificado | `crates/vr-probe`, `packaging/vr/` |
| Núcleo puro VR (matemáticas, config, input, confort, locomoción) | Implementado con tests unitarios (61 tests, T2 commiteado en `e333e32`) | `crates/horizon-xr` |
| F2 — Minecraft de Starling en estéreo dentro de OpenXR | Puente `horizon-xr-gpu` (22 tests de base; primitivas `ui_layer` commiteadas en `5968efe`/`ec56744`), costura del renderer (`8d039ac`) y entrypoint VR-first T1b commiteado (`e6d8220`: `horizon-client/src/vr/` + `game/runtime/vr.rs`, 11 tests `vr::` en la última verificación, host/Android check OK); sin probar en visor. **Integración de driver/UI/láser (T3b) pendiente** pese a que las primitivas quad OpenXR ya existen; interacción con `horizon-vr-world` (T4b, lógica alineada en `56de8e3`), setup/login/recursos en VR (T6) y rendimiento (multiview real/una espera GPU/FFR/72↔90 Hz) pendientes; hay cambios en curso sin commit | `crates/horizon-xr-gpu`, `crates/horizon-client-render`, `crates/horizon-client/src/vr/`, `crates/horizon-client/src/game/runtime/vr.rs`, `packaging/vr/` |
| F3 — UI en quad layer, confort, documentación | Parcial: lógica pura commiteada (`horizon-vr-ui`, 36 tests de base; ampliaciones en curso), **primitivas quad OpenXR commiteadas** (`horizon-xr-gpu/src/ui_layer.rs`, `5968efe`/`ec56744`), confort puro en `horizon-xr`, documentación y referencias al día; **integración de driver/UI/láser pendiente (T3b)** | `crates/horizon-vr-ui`, `crates/horizon-xr-gpu`, `crates/horizon-xr`, `docs/vr/` |

## Piezas

- **`crates/vr-probe`**: cdylib Android que entra por `android_main(AndroidApp)` y abre una sesión
  OpenXR sobre Vulkan con `XR_KHR_vulkan_enable2`. Crea una swapchain estéreo (`arraySize = 2`),
  renderiza cielo + rejilla + cubos en una sola pasada multiview (`VK_KHR_multiview`, máscara
  `0b11`) con proyección asimétrica y pose por ojo desde `xrLocateViews`, y presenta con
  `XrCompositionLayerProjection`. El loader Khronos va empaquetado en
  `packaging/vr/vendor/openxr`. **9 tests** host; sondeo Android durante esperas y cierre ordenado
  (`57927f3`).
- **`crates/horizon-xr`**: capa pura sin FFI: `math` (poses, proyección asimétrica, yaw/pitch,
  snap/smooth turn, altura de suelo), `config` (`vr.json` con `comfort`, `input`, `locomotion` y
  `display_mode`), `input` (mapeo Touch Plus, deadzones, flancos, bindings/resolve_input), `comfort`
  (viñeta, reducción FOV, teletransporte básico, walk-in-place, calibración) y `locomotion`
  (movimiento/giro, sprint, teletransporte con gravedad o plano, validación de destino, energía y
  agotamiento). **61 tests**; es la base testeable de F2/F3.
- **`crates/horizon-xr-gpu`**: puente `unsafe` entre OpenXR y wgpu 30.0.1 sobre Vulkan:
  `create_wgpu_instance` y `create_wgpu_device_for_views(..., stereo_multiview)` (con `true` exige
  `Features::MULTIVIEW`/`max_multiview_view_count >= 2`; con `false`, ruta D2/mono de T1b, no los
  exige), `XrRuntime`/`XrSession` (habilita las extensiones `fb_display_refresh_rate` y
  `meta_touch_controller_plus` si el runtime las ofrece),
  `XrStereoSwapchain::create_vr` (`unsafe`, con `&adapter`) y formato UNORM no-sRGB negociado
  (`negotiate_vr_format`), `wait_image` crudo con `WaitImageOutcome`, vistas `D2` por capa y
  `D2Array`, `XrFrameDriver` con `run_frame`/`run_frame_with_hook`/`run_frame_multi`,
  `EyeFrame.focused`, `replace_swapchain` y `starling_eye_matrices` para vista/proyección asimétrica
  reverse-Z. **22 tests** de base; `ui_layer.rs` añade las primitivas quad OpenXR en
  `5968efe`/`ec56744`. Compila host y Android; no se ha probado aún en visor.
- **`crates/horizon-client-render`**: renderer de Starling. Ya no está atado a una `Window`/surface ni
  a una sola vista: `window: Option<Arc<Window>>`, `VrGpuInit`, `Renderer::new(..., vr:
  Option<VrGpuInit>)`, `Renderer::new_vr(...)` sin ventana, `ViewSet::stereo`, `render_eye` (textura
  2D de una capa) y `render_eye_to_view` (vista `D2` por capa de una swapchain `D2Array`), formatos
  `Bgra8Unorm`/`Rgba8Unorm`, readback/capturas por vista de capa y un único poll tras esperar a la GPU.
  En VR desactiva TAA/FXAA/upscale/frame-gen/HDR/GPU culling/packs y `skins_entities()` es `false`.
  Tests `gfx::vr_eye_tests`: 2 + 1 GPU ignorado (`daily`).
- **`crates/horizon-client/src/vr/` + `game/runtime/vr.rs`** (T1b, commiteado en `e6d8220`): entrypoint
  VR-first (`vr/android.rs`, `android_lib.rs`, `entry.rs`) sobre el preámbulo Android común
  (`android::process_preamble`/`game_preamble`), detección por categorías/`HORIZON_VR`,
  `VrPlatformState` (`vr/runtime.rs`: OpenXR→wgpu→sesión→swapchain→acciones→driver, orden de drop,
  `recreate_swapchain`), cámara/rig f64 (`vr/camera.rs`), input (`vr/input.rs`, `vr/actions.rs`),
  boot/título (`vr/frame.rs`), y `game/runtime/vr.rs`: carga de recursos sin winit con boot/progreso/
  error en estéreo, handoff a `Game` real con `Renderer::new_vr`/`build_vr_renderer` (`window=None`,
  `windowless_vr`), `Game::idle` dentro de `run_frame_multi`, un `Frame` por frame XR dibujado a ambos
  ojos, pausa/back, `pending_save` en estéreo, hooks de cierre y `display_mode` flat/fallback. **11
  tests `vr::`** en la última verificación; fmt/host/Android check OK; **no probado en visor**. Hay
  cambios posteriores en curso sin commit en el árbol de trabajo.
- **`crates/horizon-vr-ui`** (`7c04891`, **36 tests** de base; ampliaciones en `c53a426` y cambios sin
  commit): lógica pura de UI VR: `UiPanel` mundo/head-locked, hit-test rayo→quad, `StarlingScreen`,
  `LaserPointer` (histéresis/arrastre/cancel), `QuadLayerDesc` y layout de textura swapchain. Sin
  consumidor en `horizon-client` todavía. Las **primitivas quad OpenXR** ya están commiteadas en
  `crates/horizon-xr-gpu/src/ui_layer.rs` (`5968efe`/`ec56744`), pero la integración de
  driver/UI/láser (T3b) sigue pendiente.
- **`crates/horizon-vr-world`** (`7c04891`, **29 tests** de base; alcances/reglas alineados en
  `56de8e3`): lógica pura de interacción: raycast DDA, selección aim/mano/cabeza con cooldown,
  máquina `Idle/Placing/Breaking/Using` con AABB f64 y validación de colocación, IK de dos huesos y
  agarre a dos manos. Sin consumidor en `horizon-client` todavía (T4b).
- **`crates/vr-vivecraft-options`** (`da4fdeb`, `2130693`, **92 tests**): crate aislado
  **LGPL-3.0-or-later**, derivado/portado en Rust de los ajustes de Vivecraft 1.17 (no es
  reimplementación independiente): 116 campos de `VRSettings`, 86 `VrOptions`, perfiles, códec, enums,
  overrides de servidor, cámara externa y estilos de teletransporte; aviso en `THIRD_PARTY_NOTICES.md`,
  `LICENSES/IMPORTS` y textos LGPLv3/GPLv3 en el crate.
- **`packaging/vr`**: dos variantes con manifiesto VR (`com.oculus.intent.category.VR` +
  `org.khronos.openxr.intent.category.IMMERSIVE_HMD`, `minSdk 32`, `targetSdk 34`,
  `android.hardware.vr.headtracking`), `android.app.NativeActivity` directa (`hasCode=false`, sin dex
  ni Java/Kotlin de Android; el APK Starling sí lleva código propio de preparación: `prepare-kit.zip`
  con fuentes/clases Java de exportadores Horizon/Starling y lanzadores nativos
  `libhorizon_java.so`/`libhorizon_javac.so` + `libc++_shared.so`, sin JVM embebida), scripts
  `build_vr_apk.py` (`--variant probe|starling`, cargo-ndk, aapt2, zipalign, apksigner con el keystore
  debug público `vrustcraft-debug.keystore`) y `verify_apk.py` (`--variant`, `--signer-sha256`,
  comprobación estática). El APK probe F1 es `dev.vrustcraft.probe` `0.1.0-probe`;
  el APK Starling VR-first es `dev.vrustcraft` `0.2.0-vr-dev`
  (`target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`, 148 816 681 bytes, SHA-256
  `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`): `libhorizon_android.so`,
  `libopenxr_loader.so`, `libhorizon_java.so`, `libhorizon_javac.so`, `libc++_shared.so`,
  `assets/prepare-kit.zip` y `META-INF` del firmante, sin `classes.dex` ni jars/assets de Mojang;
  verificado estáticamente con `verify_apk.py --variant starling`, **se reconstruirá otra vez tras los
  cambios en curso** y **no se ha probado en visor físico**.
  Licencias de terceros: `vr-vivecraft-options` (LGPL-3.0-or-later) y avisos Helio/indite con textos en
  `LICENSES/` y registro con commit en `LICENSES/IMPORTS`.

## Acoplamiento al renderer de Starling y abstracciones

Starling usa wgpu 30.0.1 (Vulkan en Android; wgpu-hal parcheado en `third_party/wgpu-hal`). Su
`Renderer` (`crates/horizon-client-render/src/gfx.rs`) dependía históricamente de una `wgpu::Surface`
de una `Window` y de una sola cámara simétrica (`ViewSet::single`, `views.primary()`). La integración
F2 ya levanta ese acoplamiento en la medida necesaria para VR (estado actual entre paréntesis):

1. **`GpuContext` inyectable** (implementado como `VrGpuInit` + `crates/horizon-xr-gpu`): crear
   `VkInstance`/`VkDevice` con OpenXR y envolverlos en wgpu con `wgpu-hal` (`Instance::from_hal`,
   `expose_adapter`, `device_from_raw`, `create_adapter_from_hal`, `create_device_from_hal`), como
   describe `docs/vr/INTEGRATION.md`. `Features::MULTIVIEW` solo se exige con
   `create_wgpu_device_for_views(..., stereo_multiview = true)`; T1b usa `false` para D2 por ojo.
2. **Presentación VR** (implementada con `XrFrameDriver` + `Renderer::new_vr`/
   `render_eye_to_view`, sin tipo `FrameSink` separado): adquisición/presentación separadas de
   `draw_frame`; fuente plana `wgpu::Surface`, fuente VR `XrStereoSwapchain` +
   `XrCompositionLayerProjection`. `window: Option<Arc<Window>>` permite `None` en VR.
3. **`EyeTargets`** (`EyeTarget` entrega textura `wgpu::Texture` y vista `D2` por capa;
   `render_eye_to_view` dibuja un ojo en esa vista y cachea profundidad por tamaño; readback por capa).
   T1b usa una swapchain `D2Array` con dos capas y dos pasadas D2 por frame; `ViewSet::stereo` existe
   para la futura pasada multiview.
4. **`ViewSet` estéreo** (`ViewSet::stereo` implementado; T1b construye las `View` por ojo desde
   `EyeFrame` y llama a `render_eye_to_view` dos veces con el mismo `Frame`, sin tocar shaders). La
   pasada multiview real (`@builtin(view_index)`, máscara 0b11, `Globals` por vista) queda como
   optimización pendiente.
5. **Bucle XR** (`XrFrameDriver::run_frame_multi` implementado; T1b acopla los ticks del juego):
   `xrWaitFrame`/`xrBeginFrame`/`xrEndFrame` marcan el ritmo y `Game::idle` corre dentro del callback
   de dibujo, por lo que los ticks de 20 TPS van acoplados a los frames XR (el sleep de framerate 2D se
   omite con `windowless_vr`). `EyeFrame.focused=false` congela acciones de juego en `VISIBLE`.
6. **UI** (parcial): lógica pura de paneles/láser/quad layer en `horizon-vr-ui` (36 tests de base;
   ampliaciones en curso) y `horizon-vr-world` (29 tests de base; alineado en `56de8e3`) commiteada;
   las **primitivas quad OpenXR ya están commiteadas** en `horizon-xr-gpu/src/ui_layer.rs`
   (`5968efe`/`ec56744`). **Pendiente T3b/T4b**: integrar esas primitivas en el driver, renderizar
   `HudRenderer`/`Screen` a textura + `XrCompositionLayerQuad`, sintetizar eventos por las rutas de
   `Game`/`InputOrigin::Agent` y consumir la interacción de mundo. En T1b boot/título/HUD/pantallas se
   dibujan dentro del frame de cada ojo.

En VR el TAA funciona por ojo (historial independiente para izquierdo y derecho) y FXAA actúa como
respaldo, incluso sobre la salida final de los shader packs; se desactivan upscaling, HDR, frame
generation, resolución dinámica, packs nativos (`.hshader`), espejo de agua, world views de mods y
skinning GPU (`Renderer::skins_entities()` es `false`); el culling usa un FOV simétrico conservador
que cubre ambos ojos sin contaminar `Frame.fov_degrees`. Los shader packs Iris/OptiFine (`shaders/`)
se ejecutan por ojo con su vista y proyección asimétrica, con el post-procesado dibujando en la
imagen de cada ojo. Los content mods
`.hmod` (datos) no cambian de formato; los mods de código con hooks de render (`world_drawn`,
`hand_drawn`, `world_views`) siguen siendo incompatibles con el MVP estéreo.

## Integración F2 (estado actual)

El puente OpenXR↔wgpu (`22 tests` de base; primitivas `ui_layer` en `5968efe`/`ec56744`), el driver de
frame (`run_frame`/`run_frame_with_hook`/`run_frame_multi`, `EyeFrame.focused`, `replace_swapchain`),
la costura del renderer (`new_vr`/`render_eye_to_view`, `window: Option`) y el pegamento VR-first de
`horizon-client` (T1b commiteado en `e6d8220`; 11 tests `vr::` en la última verificación) están
implementados; el APK Starling VR-first se empaqueta con `build_vr_apk.py --variant starling`
(`dev.vrustcraft`, 148 816 681 bytes, SHA-256
`c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`, verificado estáticamente y se
reconstruirá tras los cambios en curso). **Nada se ha probado en visor.** Quedan la integración de
driver/UI/láser (T3b; primitivas ya commiteadas), T4b (interacción con `horizon-vr-world`), T6
(setup/login/recursos en VR sobre NativeActivity sin dex; el kit y los lanzadores nativos ya se
empaquetan, sin JVM embebida), rendimiento (multiview real/una espera GPU/FFR/72↔90 Hz) y la prueba en
Quest. Ver `docs/vr/INTEGRATION.md` para el estado por archivo y los puntos de riesgo.

## Verificación

- `cargo test -p horizon-xr` (61), `-p horizon-vr-ui` (36 de base), `-p horizon-vr-world` (29 de base),
  `-p vr-vivecraft-options` (92 en la última verificación), `-p vr-probe` (9, host), `-p horizon-xr-gpu`
  (22 de base): tests puros/host; hay ampliaciones/cambios en curso sin commit.
- `cargo test -p horizon-client --lib vr::` (11) y `cargo check -p horizon-client --profile quick`;
  `cargo ndk -t arm64-v8a --platform 32 check --profile quick -p horizon-android`.
- `cargo test -p horizon-client-render --lib gfx::vr_eye_tests` (2 + 1 GPU ignorado `daily` con fila en
  `tools/ci/ignored-tests/daily-horizon-client-render.txt`).
- `python3 packaging/vr/build_vr_apk.py` / `--variant starling` y
  `python3 packaging/vr/verify_apk.py [--variant starling] [--signer-sha256 HEX] <apk>`: compilación
  Android arm64 + APK firmado con el keystore debug público y comprobaciones estáticas; el hash/tamaño
  del APK actual (`c38fc764…4357`, 148 816 681 bytes; repackaging provisional `4d8d24f`, build
  previo `7f65c4a8…c4b2b`) es volátil hasta el rebuild final.
- Revisión documentada en `docs/vr/REVIEW.md`; prueba de visor pendiente en `docs/vr/DEVICE_TEST.md`.
  **No hay prueba en visor físico.**
