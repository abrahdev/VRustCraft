# Fase 0 — Informe de arquitectura (Starling → VRustCraft)

Base revisada: `starling-client/starling`, rama `starling`, commit
`1541394ca139a7309c1532af067bee869622fb90` (17-dic-2026).

## 1. Arquitectura actual

- **Lenguaje/gráficos:** Rust 2024 (rustc ≥ 1.95). El renderer es **wgpu 30.0.1** sobre Vulkan en
  Android (con fallback GLES) y `wgpu-hal` parcheado en `third_party/`; `ash 0.38` es transitivo.
  No hay OpenXR en el repo.
- **Entrada Android:** `horizon-android` es cdylib; `android_main` → `horizon_client::android::main`
  → `entry::start` → juego sobre `winit` + `android-activity` (NativeActivity).
- **Bucle:** `winit` (`resumed`, `window_event`, `about_to_wait` → `Game::idle`). `RedrawRequested`
  llama `Game::render` → `Renderer::render(&Frame)`. Ticks a 20 TPS. `suspended()` guarda y llama
  `Renderer::suspend()`.
- **Renderer:** `crates/horizon-client-render/src/gfx.rs` (~15,9k líneas). `Renderer::new` crea
  instancia, adapter, device y surface; `render()` adquiere la imagen de la surface, dibuja mundo,
  post y HUD y hace `queue.present`. `BootRenderer` dibuja la carga y cede surface y device.
- **Cámara:** un `Frame` con yaw/pitch, FOV vertical simétrico y `depth_far`; proyección
  `perspective_rh`. Existe `ViewSet`/`View` (`gfx/view.rs`, `MAX_VIEWS = 2`) pero solo se usa
  `ViewSet::single()` y `views.primary()`; no hay estéreo.
- **Input:** eventos winit → `Game::handle_window_event`; táctil propio; lógica pura de mandos en
  `crates/horizon-client-input/src/gamepad.rs` (`PadState`, `Button`, `Edges`).
- **Mods:** `.hmod` = zip con `horizon-mod.toml` + `assets/` + `data/`. Content mods = datos.
  Code mods = nativos (compilados para el build exacto) o wasm (Starling ya no los ejecuta). El
  renderer expone hooks nativos en `horizon-mod-render` (`world_drawn`, `hand_drawn`,
  `world_views`) con un único `view_proj`. Los shader packs (`shaders/`, Iris/OptiFine) son otra
  capa.
- **Build:** `packaging/android/build_apk.py` (aapt2, cargo-ndk, d8, apksigner), `minSdk 26`,
  `targetSdk 35`; el APK no lleva jars ni assets de Minecraft.
- **Licencia:** PolyForm Shield 1.0.0 + Starling Additional Terms 1.0. Código previo al commit
  `97dd365…` en MIT (`LICENSES/MIT-Horizon.txt`). Forks permitidos si son abiertos bajo los mismos
  términos, gratuitos y con identidad propia (mencionar que se basa en Starling con enlace, sin
  logo ni servicios de Starling). El login Microsoft de un fork exige Azure App ID propio y
  aprobación de Mojang (`docs/forking.md`).

## 2. Acoplamiento mono-surface y abstracciones

| Punto actual | Acoplamiento | Abstracción |
|---|---|---|
| `Renderer::new` / `BootRenderer` | Crean su propia instancia/device/surface de ventana | `GpuContext` inyectable; en VR el `VkInstance`/`VkDevice` los crea OpenXR y wgpu los envuelve vía `wgpu-hal` |
| `get_current_texture`, `queue.present`, `SurfaceConfiguration`, spare surface | Una swapchain, un tamaño, una ventana | `FrameSink`: `FlatSurfaceSink` o `XrStereoSink` (XrSwapchain, `xrEndFrame` con capa proyección) |
| `depth`, HDR, `world_post`, TAA, readback, `frame_gen` | Targets de una vista y post de pantalla completa | Targets por ojo / array de 2 capas; desactivar en VR TAA, FXAA, upscaling, HDR, frame generation y blur de menú |
| `Frame`, `Globals`, `views.primary()` | Un `view_proj`, FOV simétrico, un frustum | `ViewSet::stereo` desde `xrLocateViews`; FOV asimétrico; `Globals` por vista; unión de frusta |
| 87 pases con `multiview_mask: None`; shaders con un `globals.view_proj` | Asumen una vista | `@builtin(view_index)` + `multiview_mask = 0b11` (wgpu 30 soporta `Features::MULTIVIEW`) o doble pasada |
| Culling, oclusión, espejo de agua, shadow, world views de mods | Cámara primaria única | En MVP: frustum unión, oclusión conservadora/desactivada, sin espejo ni world views |
| Bucle winit/Choreographer | Marca el ritmo de frames | Driver XR (`xrWaitFrame`/`xrBeginFrame`/`xrEndFrame`) con ticks desacoplados; patrón `EventLoopCtl`/headless |
| `HudRenderer` | Dibuja al target de ventana | Textura propia + `XrCompositionLayerQuad`; láser con eventos de UI sintéticos |
| `resumed`/`suspended` | Recrean surface Android | Máquina de estados OpenXR, foco/visibilidad, swapchains, 72↔90 Hz |

## 3. Riesgos

1. Refactor del renderer (`gfx.rs`, pases/estado temporal). Mitigación: feature VR, desactivar
   post/temporal/shader packs y probar antes con el probe aislado.
2. Puente OpenXR–wgpu vía `wgpu-hal` (`unsafe`, atado a versión, límites/features, propiedad de
   imágenes). Aislarlo en `horizon-xr`.
3. Foveated rendering: `XR_FB_foveation` exige `VK_EXT_fragment_density_map` en el render pass;
   `wgpu-hal` no lo soporta. Spike propio; no bloquea el MVP.
4. Cámara/jugabilidad: pose de cabeza ≠ yaw/pitch del jugador; rig `world_from_stage`, raycast
   desde la cabeza, room-scale, altura de suelo, snap turn. Tests puros primero.
5. Rendimiento Quest 3: dos ojos a alta resolución a 72 Hz; Starling ya evita multi-draw indirecto
   en Android por mediciones en Adreno. Escala de resolución por ojo, FFR opcional y métricas.
6. Mods/shader packs: content mods `.hmod` compatibles; code mods con hooks de render y shader
   packs de pantalla completa fuera del MVP estéreo; documentarlo.
7. Licencia/datos: condiciones de fork; nada de assets/binarios Mojang; sin telemetría.

## 4. Decisión: fork con feature `vr`

Fork open-source **VRustCraft**, con feature Rust `vr` apagada por defecto y crates aislados. El
cambio VR es demasiado grande y específico para un PR upstream; solo se contribuirían piezas
genéricas (ViewSet estéreo, inyección de GpuContext, abstracción de target).

Correcciones al encargo inicial:

- Categoría OpenXR Android: `org.khronos.openxr.intent.category.IMMERSIVE_HMD` (no `IMMERSIVE_HD`),
  junto a `com.oculus.intent.category.VR` y `android.hardware.vr.headtracking` (version=1).
- Para `VK_KHR_multiview` se usa **una** `XrSwapchain` con `arraySize = 2` (capas 0 y 1); dos
  swapchains independientes son el fallback de doble pasada.
- `minSdk 32` / `targetSdk 34` para la variante VR.

## 5. Plan por módulo

- **F1:** `crates/vr-probe` (OpenXR loader, instancia/sistema/sesión Vulkan, swapchain estéreo,
  bucle XR, render multiview de cielo/rejilla/cubos), `packaging/vr` (manifiesto, loader Khronos
  1.1.65, APK firmado, verificación estática). Aceptación: APK instalable y escena estéreo con
  seguimiento de cabeza en Quest 3.
- **F2:** `crates/horizon-xr` (math/config/input/comfort + FFI OpenXR/wgpu), inyección de
  `GpuContext` y `FrameSink` en `horizon-client-render`, `ViewSet` estéreo, driver XR en
  `horizon-client`/`horizon-android`, activity VR en el manifiesto de Starling, mapeo Touch Plus,
  snap turn, viñeta, calibración de suelo.
- **F3:** UI a textura + `XrCompositionLayerQuad`, láser, teletransporte, foveación opcional,
  `BUILD.md`, matriz de mods incompatibles, tabla de métricas con Perfetto/RenderDoc Meta.

Este documento se complementa con `docs/vr/INTEGRATION.md` (puntos exactos de F2) y
`docs/vr/REVIEW.md` (revisión triple).
