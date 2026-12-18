# VRustCraft — arquitectura VR (fork de Starling)

VRustCraft es un fork libre y no oficial de [Starling](https://github.com/starling-client/starling)
para Meta Quest 3 (Horizon OS, arm64-v8a, Snapdragon XR2 Gen 2) con OpenXR y Vulkan. No incluye
código, assets ni binarios de Mojang: el jugador aporta su propia copia legal de Minecraft: Java
Edition. Licencia del fork: PolyForm Shield 1.0.0 + Starling Additional Terms 1.0 (ver `LICENSE`).

## Estado de esta entrega

| Fase | Estado | Dónde |
|---|---|---|
| F0 — informe de arquitectura | Hecho | este documento, `docs/vr/F0-REPORT.md` |
| F1 — “hello VR” OpenXR + multiview | Implementado y empaquetado; **no probado en visor físico** (no había Quest por adb en el entorno de build) | `crates/vr-probe`, `packaging/vr/` |
| Núcleo puro VR (matemáticas, input, confort, config) | Implementado con tests unitarios | `crates/horizon-xr` |
| F2 — Minecraft de Starling en estéreo dentro de OpenXR | En implementación: `crates/horizon-xr-gpu` (puente OpenXR↔wgpu) compila host/Android sin probar en visor; `crates/horizon-xr-gpu` (compila, sin probar en visor); `ViewSet::stereo` y la costura `VrGpuInit` + `Renderer::render_eye` implementadas y compilando con `cargo ndk check -p horizon-android`; falta el driver VR (bucle XR, ojos, swapchains) y el arranque/UI del juego | ver “Integración F2” |
| F3 — UI en quad layer, confort, documentación | Parcial: lógica pura y documentos; UI VR pendiente | `crates/horizon-xr`, `docs/vr/` |

## Piezas

- **`crates/vr-probe`**: cdylib Android que entra por `android_main(AndroidApp)` y abre una sesión
  OpenXR sobre Vulkan con `XR_KHR_vulkan_enable2`. Crea una swapchain estéreo (`arraySize = 2`),
  renderiza cielo + rejilla + cubos en una sola pasada multiview (`VK_KHR_multiview`, máscara
  `0b11`) con proyección asimétrica y pose por ojo desde `xrLocateViews`, y presenta con
  `XrCompositionLayerProjection`. El loader Khronos va empaquetado en
  `packaging/vr/vendor/openxr`.
- **`crates/horizon-xr`**: capa pura sin FFI: `math` (poses, proyección asimétrica, yaw/pitch,
  snap/smooth turn, altura de suelo), `config` (archivo editable), `input` (mapeo Touch Plus,
  deadzones, flancos) y `comfort` (viñeta, teletransporte, calibración). Es la base testeable de
  F2/F3.
- **`packaging/vr`**: manifiesto VR (`com.oculus.intent.category.VR` +
  `org.khronos.openxr.intent.category.IMMERSIVE_HMD`, `minSdk 32`, `targetSdk 34`,
  `android.hardware.vr.headtracking`), `android.app.NativeActivity` directa (`hasCode=false`, sin
  Java/dex), script `build_vr_apk.py` (cargo-ndk, aapt2, zipalign, apksigner) y `verify_apk.py`
  (comprobación estática).

## Acoplamiento al renderer de Starling y abstracciones

Starling usa wgpu 30.0.1 (Vulkan en Android; wgpu-hal parcheado en `third_party/wgpu-hal`). Su
`Renderer` (`crates/horizon-client-render/src/gfx.rs`) está atado a una `wgpu::Surface` de una
`Window` y a una sola cámara simétrica (`ViewSet::single`, `views.primary()`). La integración F2
requiere:

1. **`GpuContext` inyectable**: crear `VkInstance`/`VkDevice` con OpenXR y envolverlos en wgpu con
   `wgpu-hal` (`Instance::from_hal`, `expose_adapter`, `device_from_raw`, `create_adapter_from_hal`,
   `create_device_from_hal`), como describe `docs/vr/INTEGRATION.md`.
2. **`FrameSink`**: separar adquisición/presentación de `draw_frame`. Fuente plana:
   `wgpu::Surface`. Fuente VR: `XrSwapchain` + `XrCompositionLayerProjection`.
3. **`EyeTargets`**: texturas/views por ojo (multiview `D2Array` de 2 capas o dos swapchains de
   una capa en doble pasada) y profundidad por ojo.
4. **`ViewSet` estéreo**: dos `View` OpenXR con proyección asimétrica y `Globals` por vista
   (`@builtin(view_index)` en multiview o cambio de `Globals` entre pasadas).
5. **Bucle XR**: `xrWaitFrame`/`xrBeginFrame`/`xrEndFrame` marcan el ritmo; los ticks del juego
   (20 TPS) se desacoplan del render (72/90 Hz).
6. **UI**: render de `HudRenderer` a textura + `XrCompositionLayerQuad`, con rayo láser desde la
   pose `aim` del mando.

En VR se desactivan TAA, FXAA, upscaling, HDR, frame generation, resolución dinámica, shader packs
(`shaders/`), packs nativos, espejo de agua y world views de mods; el culling usa la unión de
frusta. Los content mods `.hmod` (datos) no cambian de formato; los mods de código con hooks de
render (`world_drawn`, `hand_drawn`, `world_views`) y los shader packs de pantalla completa son
incompatibles con el MVP estéreo.

## Integración F2 (pendiente)

Ver `docs/vr/INTEGRATION.md` para el plan exacto por archivo y los puntos de riesgo. El APK de
`packaging/vr` es el probe F1; no debe confundirse con una build de Minecraft en VR.

## Verificación

- `cargo test -p horizon-xr` (host): matemáticas, configuración, input y confort.
- `python3 packaging/vr/build_vr_apk.py` y `python3 packaging/vr/verify_apk.py <apk>`: compilación
  Android arm64 + APK firmado y comprobaciones estáticas.
- Revisión triple documentada en `docs/vr/REVIEW.md`.
