# Integración F2 — Minecraft de Starling en VR (VR-first)

Estado (2026-12-19; base de commits `ec56744`: T1b commiteado en `e6d8220`; primitivas quad OpenXR
en `5968efe`/`ec56744`; `horizon-vr-world` en `56de8e3`; empaquetado en `7b66cf6`/`4a63cb3` y
repackaging provisional `4d8d24f`; al redactar hay además commits/cambios en curso de otros agentes,
`c53a426`/`6c3f05c`/`e4c50f5` y árbol de trabajo): **T1b está commiteado** (dos rondas de revisión
corregidas; fmt OK, host check y
`cargo ndk ... -p horizon-android` OK en la última verificación registrada; **sin probar en visor
físico**). El puente `crates/horizon-xr-gpu` tiene **22 tests** de base (`2bfd90b` + fixes de T1b) y
el renderer expone `Renderer::new_vr` / `render_eye_to_view` (`8d039ac`). Hay dos APK en
`packaging/vr`: el probe F1 (`0.1.0-probe`, release sin cambios, verificado) y el APK Starling
VR-first `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (`dev.vrustcraft`, 148 816 681 bytes,
SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`, repackaging provisional
de `4d8d24f`; el build previo era `7f65c4a8…c4b2b`): `libhorizon_android.so`,
`libopenxr_loader.so`, `libstarling_java.so`, `libstarling_javac.so`, `libc++_shared.so`,
`assets/prepare-kit.zip` (fuentes/clases propias de exportadores Horizon/Starling) y `META-INF` del
firmante; sin `classes.dex`, sin Java/Kotlin de Android, sin runtime Java embebido y sin jars/assets
de Mojang. Verificado estáticamente con `verify_apk.py --variant starling`; **se reconstruirá otra
vez tras los cambios en curso** (hash/tamaño volátiles). Ningún APK se ha probado en Quest. La
lógica pura de T2 (`horizon-xr`, 61 tests), T3 (`horizon-vr-ui`, 36 tests de base; ampliaciones en
`c53a426` y cambios sin commit) y T4 (`horizon-vr-world`, 29 tests de base; alineado en `56de8e3`)
está commiteada; las **primitivas quad OpenXR ya están commiteadas** (`horizon-xr-gpu/src/ui_layer.rs`,
`5968efe`/`ec56744`), pero la integración de driver/UI/láser (T3b), la interacción de mundo (T4b) y
setup/login/recursos en VR (T6) siguen pendientes.

## Requisito de arranque (aclaración de producto)

Al abrir VRustCraft en Quest todo debe verse en el visor desde el primer frame, como Vivecraft:
boot, carga, título, menús, mundo, HUD, inventario y pausa. No debe haber un lanzador 2D ni una
ventana Android oculta que el usuario tenga que mirar en un panel. El único catálogo de entrada es
la actividad VR (`com.oculus.intent.category.VR` + `IMMERSIVE_HMD`); una actividad 2D auxiliar de
importación de archivos, si existe, no se anuncia como `LAUNCHER` y solo se abre desde el menú VR.

## Cadena de arranque implementada (T1b)

```
NativeActivity android.app.NativeActivity (hasCode=false, sin surface propio; sin dex/Java de Android;
el APK Starling lleva prepare-kit.zip propio y lanzadores nativos)
  └─ android_main(AndroidApp) [crates/horizon-client/src/android_lib.rs]
      ├─ vr::requested(app): categorías VR o HORIZON_VR (horizon-args.txt / entorno); si no, camino plano
      └─ vr::android_main [crates/horizon-client/src/vr/android.rs]
          ├─ android::process_preamble(app, force_game=true)   [android.rs]
          ├─ OpenXR AndroidPlatformInfo + vr::set_active(true)
          ├─ android::game_preamble(ctx, platform)             [diagnostics/GPU/hooks]
          ├─ entry::start -> game::run_with -> vr::run_vr      [game/runtime/vr.rs]
          │   ├─ vr.json: display_mode == "vr" (si "flat"/"2d" o fallo OpenXR -> camino plano)
          │   ├─ VrPlatformState::open [vr/runtime.rs]
          │   │   XrRuntime -> create_wgpu_instance ->
          │   │   create_wgpu_device_for_views(..., stereo_multiview=false) ->
          │   │   XrSession -> XrStereoSwapchain::create_vr (UNORM, array_size 2) ->
          │   │   VrActions (Touch/Touch Plus) -> XrFrameDriver
          │   ├─ Renderer::new_vr / boot renderer (sin ventana ni winit)
          │   ├─ carga de recursos en hilo sin winit; boot/progreso/error en estéreo
          │   ├─ build_vr_renderer + start_game -> Game real (window=None, windowless_vr=true)
          │   └─ XrFrameDriver::run_frame_multi:
          │       before_locate: sync acciones OpenXR -> VrInputFrame
          │       draw_views: un Frame por frame XR -> Game::idle -> render_eye_to_view por ojo
          └─ android::activity_destroyed() ? finish_process() : finish_activity()
```

- El driver XR sustituye a `winit` como reloj de frames. T1b implementa un `VrLoop` propio de
  `EventLoopCtl` y llama a `Game::idle` dentro del callback de `run_frame_multi`; los ticks de 20 TPS van
  acoplados a los frames XR (el pacing de framerate 2D se omite con `windowless_vr`).
- `Game` se ejecuta sin `RedrawRequested` de winit: el renderer VR se construye con `Renderer::new_vr` /
  `build_vr_renderer` (`game/runtime/loading_window.rs`), con `window: Option<Arc<Window>>` en `None` y
  objetivos OpenXR como únicos destinos. No se crea ventana oculta. El preámbulo Android (carpetas,
  `horizon-args.txt`, hooks de plataforma, diagnósticos, driver GPU) es común con el camino plano
  (`android::process_preamble`/`game_preamble`).
- El frame de boot/carga (incluido el error de recursos) se dibuja en estéreo desde el primer momento con
  el boot renderer sin ventana; título, HUD y pantallas se dibujan dentro del frame por ojo con
  `render_eye_to_view`. La capa quad espacial (`XrCompositionLayerQuad`) para UI/puntero láser es T3b:
  sus primitivas OpenXR ya están commiteadas en `horizon-xr-gpu/src/ui_layer.rs` (`5968efe`/`ec56744`),
  pero la integración en el driver/UI/láser sigue pendiente y nunca se muestra la surface Android.

## 1. Puente OpenXR ↔ wgpu (`crates/horizon-xr-gpu`)

El renderer de Starling es wgpu 30.0.1; no se reescribe en `ash`. El `VkInstance`/`VkDevice` los
crea OpenXR (`XR_KHR_vulkan_enable2`) y wgpu los envuelve con `wgpu-hal` (patrón documentado por
Helio/indite y verificado en la API local de wgpu 30.0.1). El puente está implementado en
`crates/horizon-xr-gpu/src/{context,session,swapchain,driver}.rs` (**22 tests**):

1. `openxr::Entry::load(&AndroidPlatformInfo)` mediante `XrRuntime::load`; extensiones
   `khr_vulkan_enable2`, `khr_android_create_instance`, `khr_vulkan_swapchain_format_list`,
   `fb_display_refresh_rate` (72 Hz por defecto, 90 opcional; cambio en caliente pendiente),
   `meta_touch_controller_plus` si existe y, si está disponible, familia `fb_foveation*` (spike aparte).
2. `graphics_requirements::<Vulkan>` antes de crear nada; `create_wgpu_instance` crea el
   `VkInstance` con las extensiones que `wgpu-hal` pide (`Instance::desired_extensions`) y negociando
   la versión Vulkan en el rango del loader/runtime (rechaza por debajo de 1.3 mientras aplique
   gfx-rs/wgpu#10564); `create_wgpu_device_for_views(..., stereo_multiview: bool)` obtiene el
   `VkPhysicalDevice` y crea el `VkDevice` con features/límites que wgpu necesita (`max_buffer_size <=
   u32::MAX`). `stereo_multiview = true` exige `Features::MULTIVIEW` y `max_multiview_view_count >= 2`
   real; con `false` (capas `D2` por ojo o `PRIMARY_MONO`) no exige ni habilita `MULTIVIEW` y acepta
   cualquier límite. **T1b usa `false`**; `create_wgpu_device` es el wrapper con `true`.
3. Envolver con `wgpu::Instance::from_hal::<Vulkan>`, `expose_adapter`,
   `adapter.device_from_raw`, `create_adapter_from_hal`, `create_device_from_hal` y devolver
   `DeviceHandles`.
4. `XrStereoSwapchain` envuelve cada `VkImage` con `texture_from_raw(..., TextureMemory::External)`
   y `Device::create_texture_from_hal::<Vulkan>(...)`; nunca libera el `VkImage` (lo posee OpenXR).
   Para `Renderer::new_vr`/`render_eye`/`render_eye_to_view`, `XrStereoSwapchain::create_vr` (`unsafe`, recibe
   `&session`, `&device`, `&adapter`, tamaño, formato preferido y `array_size`) usa `negotiate_vr_format`
   para exigir un formato UNORM no-sRGB (`Bgra8Unorm` o `Rgba8Unorm`) acorde al frame/config del renderer
   (falla con `NoVrUnormFormat` si el runtime solo ofrece sRGB). `wait_image` usa la llamada raw y
   devuelve `WaitImageOutcome::{Ready, TimeoutExpired}`; un fallo de wait/release marca la swapchain como
   `Broken` hasta recrearla.
5. `XrFrameDriver` gestiona eventos/estado de sesión, `wait_frame`/`begin_frame`, `locate_views` con
   validación de flags, adquisición/espera de la swapchain, espera de GPU (`wait_gpu_idle`) antes de
   localizar/dibujar, y `end_frame` con `CompositionLayerProjection`; entrega por ojo `EyeFrame` (con
   `focused`) y `EyeTarget` (textura completa + vista `D2` de su capa) y `starling_eye_matrices` calcula
   vista/proyección asimétrica reverse-Z de Starling. Expone `run_frame`, `run_frame_with_hook` (hook de
   input en frames renderizables, tras localizar vistas y antes de dibujar) y `run_frame_multi` (todas
   las vistas/objetivos en una llamada, usado por T1b para un solo `Frame` por frame XR);
   `replace_swapchain` instala una swapchain recreada.
6. `unsafe` está concentrado en `crates/horizon-xr-gpu/src/{context,session,swapchain,driver}.rs`,
   con comentarios `SAFETY`. El crate puro `crates/horizon-xr` (`math`, `config`, `input`,
   `comfort`, `locomotion`) sigue sin depender de OpenXR/wgpu.

Verificado en el árbol: `third_party/wgpu-hal` ya trae `texture_from_raw`, `device_from_raw`,
`expose_adapter`, `MULTIVIEW` y `multiview_mask`; `Cargo.lock` ya incluye `openxr 0.23.0`, `ash` y
`wgpu` para `horizon-xr-gpu`.

## 2. Rutas de render estéreo

### A. Multiview en una pasada (`VK_KHR_multiview`, pendiente/optimización futura en Starling)

- Una `XrSwapchain` con `arraySize = 2`; textura wgpu `D2Array`; `multiview_mask = 0b11` en cada
  pase de mundo. En el probe F1 el camino Vulkan crudo está compilado y verificado estáticamente (no
  probado aún en visor físico); es la base también para una futura pasada multiview de Starling.
- Requisitos si se adopta en Starling (no implementados todavía): `Features::MULTIVIEW` en el device
  (creado con `stereo_multiview = true`), `multiview_mask: NonZeroU32(3)` en los pases de mundo,
  `Globals` por vista (matrices, `inverse_view`, `aspect`, `tan_half_fov`, `view_origin`, `world_view`),
  shaders de mundo leyendo `@builtin(view_index)` (`terrain.wgsl`, `entity.wgsl`, `cull.wgsl`,
  `gpu_culling.wgsl`, `world_primitives.wgsl`, `border.wgsl`, `visbuffer.wgsl` y packs nativos),
  `ViewSet::stereo(left, right, cull)` y objetivos de profundidad/post de 2 capas. El culling usaría la
  unión de frusta; oclusión, TAA, blur de menú, espejo de agua y world views de mods quedan fuera del MVP.

### B. Doble pasada D2 por ojo (implementada en T1b)

- Una única `XrSwapchain` estéreo (`arraySize = 2`); `EyeTarget` entrega a cada ojo la vista `D2` de su
  capa (`EyeTarget::view`) y la textura `D2Array` completa (`EyeTarget::texture`). `XrFrameDriver`
  localiza las vistas y llama al callback de T1b una vez con ambos ojos (`run_frame_multi`).
- T1b construye **un** `Frame` de Starling por frame XR (geometría, HUD y pantallas, cámara f64 relativa
  a `Frame.camera`) y lo dibuja a ambos ojos con `Renderer::render_eye_to_view(frame, target,
  eye_target.view, view)`, cada uno con la vista/proyección asimétrica de su `EyeFrame`. El renderer
  restaura su estado mutable por ojo, evita skinning GPU en VR (`skins_entities()` es `false`) y deja la
  GPU terminada antes de devolver; el driver libera la imagen swapchain tras el callback.
- El renderer cachea profundidad por tamaño y dibuja sobre la vista de capa; las capturas/readback usan
  `target_view_for`/`Readback::present_to_view` para no blitear sobre la `D2Array`. El culling del juego
  usa un FOV simétrico conservador que cubre ambos ojos sin contaminar `Frame.fov_degrees`, y
  `frame.depth_far` sale de la vista XR. Reducir a una única espera GPU o pasar a multiview real queda
  como optimización de rendimiento posterior.

## 3. Cambios por archivo (F2)

- `crates/horizon-xr/`: módulos puros `math/config/input/comfort/locomotion` con **61 tests**
  (`e333e32`); sin FFI. T2 añade locomoción/sprint, teletransporte con gravedad o plano, energía,
  reducción FOV, walk-in-place, modos Standing/Seated con offsets separados y bindings completos.
- `crates/horizon-vr-ui/` (**36 tests** de base; ampliaciones en `c53a426` y cambios sin commit) y
  `crates/horizon-vr-world/` (**29 tests** de base; alineado en `56de8e3`) (`7c04891`): lógica pura de
  paneles/láser/quad layer y de raycast DDA/interacción/IK; aún sin consumidor en `horizon-client` (se
  cablearán en T3b/T4b). Las primitivas OpenXR de la capa quad están en `horizon-xr-gpu/src/ui_layer.rs`
  (`5968efe`/`ec56744`), pendientes de integrar en driver/UI/láser.
- `crates/vr-vivecraft-options/` (`da4fdeb`, `2130693`, **92 tests**): derivado/portado LGPL-3.0-or-later
  de los ajustes de Vivecraft 1.17 (no clean-room; `VRSettings`/`VrOptions`/perfiles/codec/etc.), con
  textos LGPLv3/GPLv3 y aviso; avisos Helio/indite y textos MIT/Apache en `LICENSES/` y
  `LICENSES/IMPORTS`.
- `crates/horizon-client-render/src/gfx/view.rs`: `ViewSet::stereo(left, right, cull)` implementado.
- `crates/horizon-client-render/src/gfx.rs` (`8d039ac` + `skins_entities` en el árbol): `VrGpuInit`,
  `Renderer::new(..., vr: Option<VrGpuInit>)`, `Renderer::new_vr(...)` (sin ventana),
  `render_eye(&mut self, frame, target: &Texture, view)` (solo texturas 2D de una capa) y
  `render_eye_to_view(frame, target, target_view, view)` para la vista `D2` por capa de
  `EyeTarget`; `window: Option<Arc<Window>>`. En VR valida solo `Bgra8Unorm`/`Rgba8Unorm`, no abre
  device/surface, fuerza SDR, desactiva TAA/FXAA/upscale/frame-gen/GPU culling/shader packs y
  `skins_entities()` devuelve `false` (evita acumular el registro de skinning GPU en el segundo ojo),
  restaura el estado por ojo y espera a la GPU antes de devolver. Capturas/readback usan la vista de
  la capa (`target_view_for`/`Readback::present_to_view`) y una textura 2D propia; un único poll
  tras el wait. Tests `gfx::vr_eye_tests` (2 normales + 1 GPU `#[ignore = "daily"]` con fila en
  `tools/ci/ignored-tests/daily-horizon-client-render.txt`).
- `crates/horizon-client/src/vr/` (T1b commiteado en `e6d8220`; hay cambios posteriores sin commit en
  el árbol de trabajo): `camera` (`VrRig`, `place_head_at`/
  `eye_view` f64 relativa a `Frame.camera`, signo de pitch, FOV de culling conservador), `input`
  (`VrInputState`/`VrControlState`, sneak con dueño único), `frame` (boot/título), `actions` (action set
  OpenXR Touch/Touch Plus → `VrInputFrame`), `runtime` (`VrPlatformState`: orden de drop, `open` con
  `create_wgpu_device_for_views(..., false)`, `create_vr`, `Renderer::new_vr`/boot renderer,
  `recreate_swapchain`), `android` (`requested` con categorías/`HORIZON_VR`, `android_main`, platform
  info) y `mod` (`load_config` de `vr.json`). **Tests `vr::` = 11**.
- `crates/horizon-client/src/game/runtime/vr.rs` (T1b commiteado en `e6d8220`, con cambios en curso sin
  commit): `run_vr` (respeta `display_mode` y
  devuelve fallback plano si OpenXR falla), carga de recursos sin winit con boot/progreso/error en
  estéreo, handoff a `Game` real con `Renderer::new_vr`/`build_vr_renderer`, bucle sobre
  `XrFrameDriver::run_frame_multi` con `Game::idle`, un `Frame` por frame XR y `render_eye_to_view` por
  ojo, cámara relativa, FOV de culling conservador, `frame.depth_far`, input VR por el pipeline interno
  de `Game` y `InputOrigin::Agent`, pausa/back, frame de `pending_save` en estéreo, hooks de cierre
  (`narrator::stop`/`write_report`/`native_client_stopped`/`native_game_shutting_down`), y manejo de
  Pause/Resume/Stop/Destroy. Cuando `Game::idle` no consume el frame (transición/salida), el frame se
  aborta con capas vacías en vez de presentar una imagen sin dibujar.
- `crates/horizon-client/src/game.rs`, `game/runtime/loading_window.rs`, `game/runtime/window_handler.rs`,
  `game/interface/options.rs`, `game/starling/input_mode.rs`, `game/world/saving.rs`: apoyo de T1b para
  render sin ventana (`window: None`, `windowless_vr`, `WindowId::dummy`), `build_vr_renderer`, consumo
  del slot VR en `render_with`/loading/saving, FOV de culling, omisión del sleep de framerate con XR y
  frame de cierre en `pending_save`.
- `crates/horizon-client/src/android.rs`, `android_lib.rs`, `entry.rs`: `android_main` deriva a
  `vr::android_main` si `vr::requested`; preámbulo común (`process_preamble`/`game_preamble`);
  `take_activity_events`/`activity_destroyed` drenan Pause/Resume/Stop/Destroy de la cola Android;
  `finish_process` (sin JNI) y `finish_activity` (finish + proceso) sustituyen al `finish_and_exit` con
  sleep/`_exit` en la salida VR; el camino plano sigue intacto.
- `crates/horizon-xr-gpu/`: además del puente, fixes de T1b en `session.rs` (habilita Touch Plus) y
  `driver.rs` (`run_frame_multi` compartido, `replace_swapchain`, `focused`); `2bfd90b` endurece el resto.
- `packaging/vr/`: dos variantes (`probe` por defecto y `--variant starling` con
  `AndroidManifest.starling.xml`), `verify_apk.py --variant starling`/`--signer-sha256`, keystore debug
  público `vrustcraft-debug.keystore` (`15be3a3`, `7b66cf6`), y `4a63cb3` añade a la variante starling
  `assets/prepare-kit.zip` (fuentes/clases propias de exportadores Horizon/Starling) y los lanzadores
  nativos `libstarling_java.so`/`libstarling_javac.so` + `libc++_shared.so` (arrancan el JDK 25
  descargado al preparar; sin JVM embebida). El APK Starling `0.2.0-vr-dev` (`dev.vrustcraft`) es el
  build verificado de 148 816 681 bytes, SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`,
  `hasCode=false`, sin `classes.dex` ni jars/assets de Mojang; se reconstruirá tras los cambios en
  curso. Ambos APK están verificados estáticamente y **sin probar en visor físico**.
- `crates/horizon-mod-render`: los hooks `world_drawn`/`hand_drawn`/`world_views` reciben una vista única;
  en VR se desactivan o se llaman por ojo con matrices de ese ojo. Content mods `.hmod` (datos) no cambian
  de formato.

## 4. Input y confort

- `horizon-xr::input` define el mapeo Touch/Touch Plus, `Edges`, `ActionBindings`, `resolve_input` y
  `snap_requested`; `vr/actions.rs` crea el action set con perfil
  `/interaction_profiles/oculus/touch_controller` y sugiere `/interaction_profiles/meta/touch_controller_plus`
  cuando `XR_META_touch_controller_plus` está disponible (si falla, avisa y sigue con Oculus Touch).
  `vr/input.rs` traduce el frame a `VrControlState`/`VrControlOutput` y `game/runtime/vr.rs` emite solo
  transiciones por las rutas internas de entrada del juego (teclas sintéticas y eventos de ratón con
  `InputOrigin::Agent`), liberando todo al perder foco, en frames saltados y al cerrar.
- T1b: stick izq. mueve (teclas de movimiento), stick der. gira el rig (snap o smooth desde `vr.json`),
  RT ataca/mina, LT/grip derecho usa/coloca, A salta, B/click del stick hace sneak (dueño único en
  `VrControlState`), grip izquierdo corre, Y abre inventario, X suelta y Menu/Back alterna pausa.
  Hotbar/radial/teclado virtual y el puntero láser sobre quad layer quedan para T3b (las primitivas
  quad OpenXR ya están commiteadas en `horizon-xr-gpu/src/ui_layer.rs`, `5968efe`/`ec56744`; la
  integración falta). Defaults en `vr.json` (`VrConfig`/`InputConfig`).
- Confort: snap turn 30° por defecto con histéresis, smooth opcional, viñeta durante giro artificial
  (`comfort::vignette_intensity`), reducción de FOV (`comfort::fov_reduction*`), teletransporte en arco o
  plano validado (`locomotion::plan_teleport`/`plan_flat_teleport`/`ComfortConfig::teleport_plan`),
  energía y agotamiento (`TeleportEnergy`), locomoción/sprint (`LocomotionState`), walk-in-place
  (`WalkInPlaceDetector`) y calibración de suelo (`comfort::calibrate_floor`/`reset_origin`), 72 Hz por
  defecto y 90 Hz opcional. T1b cablea giro snap/smooth en el rig y movimiento básico; el cableado
  completo de teletransporte/viñeta/calibración/roomscale en el juego está pendiente.
- `Frame` de Starling usa yaw/pitch con pitch positivo hacia abajo: al pasar la orientación XR a la
  cámara del juego se niega el pitch (`horizon_xr::math::look_yaw_pitch` y test).

## 5. Foveación y ciclo de vida

- FFR (`XR_FB_foveation` + `XR_FB_foveation_configuration` + `XR_FB_foveation_vulkan` +
  `XR_FB_swapchain_update_state` + `XR_META_vulkan_swapchain_create_info` y
  `VK_EXT_fragment_density_map[2]`) necesita adjuntar el fragment density map al render pass;
  `wgpu-hal` no lo soporta. Es un spike que exige parchear `third_party/wgpu-hal` o un pase Vulkan
  propio; no bloquea F1/F2. `VrConfig::foveation_level` aún no se aplica; el quad de UI (capa de
  composición) quedaría fuera de la foveación.
- **Estados OpenXR y foco**: `READY`→`session.begin`, `STOPPING`→`session.end`,
  `LOSS_PENDING`/`EXITING`→`FrameOutcome::Exit`. En `FOCUSED` y `VISIBLE` con `should_render` se
  renderiza; `VISIBLE` entrega `EyeFrame.focused = false`: el hook de input sí se llama para mantener
  latches, pero T1b congela acciones de juego (no aplica input al `Game`, suelta teclas/ratón y rearma
  el giro), manteniendo solo tracking y presentación. Los frames `!should_render` o con estado no
  renderizable devuelven `FrameOutcome::Skipped` sin llamar al hook ni tocar la swapchain; el bucle
  rearma estado de input y duerme brevemente para no girar en vacío. Si el frame no fue consumido por el
  juego (transición de guardado/salida), se aborta con capas vacías, nunca se presenta una imagen sin
  dibujar.
- **Ciclo de vida Android** (`android.rs` + `game/runtime/vr.rs`): `take_activity_events()` drena la cola
  del looper hasta `Timeout` (hasta 256 sondeos) para no perder `Destroy` detrás de `Pause`/`Stop`, y
  entrega `ActivityEvents { destroyed, paused, stopped, resumed }`. `Pause`/`Stop` pausan el mundo y
  guardan para segundo plano (`vr_pause_for_background`: guarda pipeline cache, suspende audio, libera
  toques y `save_for_background`); `Resume` reanuda audio y limpia `saved_for_background`
  (`vr_resume_from_background`). `Destroy` (o `FrameOutcome::Exit`/error) sale del bucle, hace
  `game.shut_down`, ejecuta los hooks de cierre (`narrator::stop`, `write_report`,
  `native_client_stopped`, `native_game_shutting_down`), y libera `Game`/`Renderer` **antes** de soltar
  `VrPlatformState` (acciones y frame driver/swapchain/sesión antes de device/adapter/instancia wgpu y
  runtime OpenXR). `vr::android_main` limpia platform info/estado y, si la actividad fue destruida,
  llama a `android::finish_process()` (performance/diagnostics) y vuelve sin JNI `finish()`; en salida
  normal/error llama a `android::finish_activity()` (`finish_process` + `activity.finish`) y vuelve sin
  el sleep/`_exit` de `finish_and_exit`. `entry::start` no llama a `finish_and_exit` cuando VR está
  activo.
- **Swapchain y frecuencia**: un `XrGpuError::SwapchainState` en el bucle llama a
  `VrPlatformState::recreate_swapchain()` (crea una nueva swapchain con el mismo tamaño/formato y la
  instala con `XrFrameDriver::replace_swapchain`, soltando la vieja después); otros errores salen del
  bucle. El cambio en caliente 72↔90 Hz con `XR_FB_display_refresh_rate` sigue pendiente de petición en
  `horizon-xr-gpu`.

## 3.b Hallazgos verificados en el renderer (para no romper nada)

- **`#![forbid(unsafe_code)]`** en `crates/horizon-client-render/src/lib.rs` y en
  `horizon-official`: el puente `wgpu-hal`/OpenXR (`Instance::from_hal`,
  `expose_adapter`, `device_from_raw`, `create_device_from_hal`, `texture_from_raw`,
  `create_texture_from_hal`, `as_hal`) ya vive aislado en `crates/horizon-xr-gpu` (`context`,
  `session`, `swapchain`, `driver`), que entrega a `gfx.rs` objetos wgpu ya construidos.
  Precedente: `crates/horizon-hdr`.
- **`Renderer::new`** tiene como último parámetro `vr: Option<VrGpuInit>` y `Renderer::new_vr`
  construye sin ventana. `render_eye` solo acepta texturas de una capa (`D2`); para la swapchain
  OpenXR `D2Array` hay que usar `render_eye_to_view(frame, target, target_view, view)` pasando
  `EyeTarget::view` (vista `D2` de la capa). `validate_vr_gpu` admite solo `Bgra8Unorm`/`Rgba8Unorm`
  y tamaño >0 ≤ límite; no abre device ni surface, fuerza SDR/sin packs, restaura
  `config`, `depth` cacheado por tamaño, `offscreen`, `vr_eye`, `vr_eye_view`, `paced_elsewhere`,
  `hud.zoom` y `world_post.scale` incluso al error, y deja la GPU terminada (`queue.wait` +
  `device.poll(Wait)`) antes de devolver. Las capturas/readback usan `target_view_for` y
  `Readback::present_to_view` para no blitear sobre la vista `D2Array`. En VR `skins_entities()` es
  `false` para que el registro de skinning GPU no se acumule al dibujar el segundo ojo.
- **`window: Option<Arc<Window>>`** (`gfx.rs`): `None` en `new_vr`; las ramas que necesitan
  surface/window (`open_device`, `recreate_surface`, notificaciones) fallan o se omiten con error
  claro. El camino plano no cambia.
- **Estado que rompe la doble llamada a `draw_frame`**: `views.primary()` único
  (`gfx.rs:8683,8879,8929`); `entity_skin.register` acumula `frame.new_model` en cada llamada
  (`gfx/entity_skin.rs:279-323`) → en VR se desactiva con `skins_entities()` `false`; los hooks
  `world_views` de mods (`gfx.rs:9183,12398,12403`, `world_views.rs`) se dispararían dos veces;
  `menu_blur_cache` puede saltarse el mundo (`draw_kept_menu`); `first_frame`/markers/capturas
  son de un solo uso; los `Uploads` y `section_copies` se consumen en la primera llamada. T1b dibuja
  ambos ojos con el mismo `Frame` a través de `render_eye_to_view`, vigilar estos puntos al tocar el
  renderer.
- **Reactivaciones silenciosas a evitar**: `Game::apply_ui_settings` (`game/interface/options.rs:786-840`)
  reaplica TAA/HDR/resolución/GPU culling tras cada cambio de settings; `frame_autotune`
  (`gfx/frame_autotune.rs:21-81`) puede volver a encender GPU culling/TAA/escala; y
  `shader_pack_inputs` (`game/interface/shader_packs.rs:324-630`) recarga packs. Gatear en VR o
  forzar los setters después. `Graphics::resolution_scale`, `taa`, `fxaa`, `hdr`,
  `frame_generation`, `dynamic_resolution`, `cave_culling`, `gpu_culling` están en
  `horizon-client-render/src/graphics.rs:907-1035`.
- **Hilos de submit**: `self.queue.submit_later` puede enviar el frame en un hilo propio
  (`gfx/submit.rs`); `wait_submissions` solo espera al hilo, no a la GPU. Antes de
  `xrReleaseSwapchainImage`/`xrEndFrame` hay que esperar la submission (como
  `gfx/in_flight.rs:76-83`) o desactivar el submit diferido; `paced_elsewhere = true` evita las
  esperas de `wait_in_flight` en el renderer offscreen.
- **Driver sin winit**: `run_headless` (`game/runtime/headless.rs:51-69`) y `EventLoopCtl`
  (`game/runtime/event_loop.rs`) son el precedente; T1b implementa `VrLoop` y llama a `Game::idle`
  dentro del callback de `run_frame_multi` (el `RedrawRequested` se despacha sin winit con
  `windowless_vr`). El cálculo de `steps` usa `Instant::now()` (`game.rs:10434-10485`), no el tiempo XR;
  el pacing de framerate se omite en VR. `Game::render_with` (`game.rs:8207-9120`) construye
  el `Frame` y llama `consume(renderer, &frame)`; T1b lo intercepta con `consume_vr_frame` para dibujar
  a ambos ojos, con culling FOV conservador y `frame.depth_far` coherentes con XR.
- **Input sintético**: `handle_window_event` acepta `&dyn EventLoopCtl`; `CursorMoved`+
  `MouseInput` con `InputOrigin::Agent` ya se usan en `game/agent/mod.rs:1060-1095`. T1b emite teclas y
  ratón sintéticos por las rutas internas del juego (`vr_synthetic_key_input`, eventos de ratón con
  `InputOrigin::Agent`), con modificadores derivados de las teclas mantenidas en Android. Para T3b, el
  teclado/UI usará las mismas rutas internas (`control.rs:752-943`, `control_key_down`,
  `mapped_key_event`, `socket_key_input`). El pitch de Starling es positivo hacia abajo;
  `horizon_xr::math::look_yaw_pitch` devuelve pitch positivo hacia arriba (negarlo).
- **`Renderer::render` es `replaceable`** (`gfx.rs:8303`) para mixins de mods nativos;
  `render_eye`/`render_eye_to_view` son el camino VR sin cambiar la firma de `render`, y en VR se
  desactivan los hooks de mods que asumen una vista. `render_slots::SLOTS` es un `OnceLock`: gatear
  llamadas, no desinstalar.

## 6. Criterios de aceptación F2

- Al abrir la app en Quest 3, el primer frame visible es VR (boot/carga en estéreo, sin panel 2D).
- Mundo de Starling en estéreo con seguimiento de cabeza, movimiento y giro con mandos, acciones
  de juego, pausa/inventario en capa VR, sin caídas de frame a 72 Hz con render distance 6 y escala
  de ojo configurable (objetivo de presupuesto GPU documentado).
- Pausa/reanudación, pérdida de foco y cambio de frecuencia sin fugas de swapchain ni errores de
  validación; pruebas unitarias de matemática/mapeo/config y prueba en visor documentada.

**Estado de la aceptación**: T1b (commiteado en `e6d8220`) cubre compilación host/Android, tests puros
y el bucle estéreo con boot, título y mundo; **no se ha ejecutado en Quest**. Las primitivas quad
OpenXR están commiteadas (`5968efe`/`ec56744`), pero siguen pendientes la integración de UI/pausa/
inventario y láser en capa quad (T3b), la interacción de mundo con `horizon-vr-world` (T4b; lógica
alineada en `56de8e3`), el setup/login/recursos en VR (T6) y el rendimiento (72 Hz estables, multiview
real/una espera GPU, FFR, 72↔90 Hz). Hay cambios en curso sin commit, no verificados ni probados en
visor físico.

## Estado actual del driver y del puente

`crates/horizon-xr-gpu` implementa las piezas del puente (además de las primitivas quad OpenXR en
`ui_layer.rs`, `5968efe`/`ec56744`) y compila host/Android (**22 tests de base** en `2bfd90b` + fixes
de T1b; las primitivas `ui_layer` tienen tests propios posteriores no auditados aquí; **sin probar aún
en visor**):

- **Contexto** (`context.rs`): `create_wgpu_instance`/`create_wgpu_device_for_views` negocian la versión
  Vulkan entre loader y runtime (≥1.3), y solo con `stereo_multiview = true` exigen
  `Features::MULTIVIEW` y el límite real `max_multiview_view_count >= 2`; con `false` (T1b) dejan la ruta
  D2/mono sin multiview. Devuelven `DeviceHandles`.
- **Swapchain** (`swapchain.rs`): `XrStereoSwapchain::create_vr` (`unsafe`, con `&adapter`) +
  `negotiate_vr_format` eligen `Bgra8Unorm`/`Rgba8Unorm` no-sRGB o fallan con `NoVrUnormFormat`;
  mantienen vivo el `wgpu::Device` hasta después de destruir la swapchain OpenXR, validan
  geometría/formato/límites, ofrecen vistas `D2Array` y `D2` por capa, `wait_image` crudo con
  `WaitImageOutcome` y marcan la swapchain como no usable tras un fallo de `wait_image`/`release_image`.
- **Driver de frame** (`driver.rs`): `XrFrameDriver::run_frame`, `run_frame_with_hook` y
  `run_frame_multi` gestionan eventos/estado de sesión, `wait_frame`/`begin_frame`, `locate_views` con
  validación de flags, adquisición/espera de la swapchain, espera de GPU y `end_frame` con
  `CompositionLayerProjection`; por cada ojo entrega `EyeFrame { index, pose, fov, pose_xr, fov_xr,
  focused }` y `EyeTarget { image_index, layer, texture, view }`. `PRIMARY_STEREO` exige `array_size >= 2`
  (capas 0/1) y `PRIMARY_MONO` usa la capa 0; `replace_swapchain` reemplaza una swapchain rota;
  `starling_eye_matrices` produce vista/proyección reverse-Z de Starling.

La costura del renderer (`VrGpuInit`, `Renderer::new_vr`, `render_eye_to_view`, `ViewSet::stereo`) está
implementada y endurecida en `8d039ac` (validación UNORM/tamaño, SDR/sin packs, cola de uploads
compartida, profundidad cacheada, readback por capa, poll único) y T1b (`e6d8220`) añade
`skins_entities()` `false` en VR. T1b (`horizon-client/src/vr/` + `game/runtime/vr.rs`) ya está
commiteado y conecta el arranque VR-first, la carga de recursos sin winit, el `Game` real, el bucle
`run_frame_multi` y el render estéreo de un `Frame` por frame XR; hay cambios posteriores en curso sin
commit. Las primitivas quad OpenXR están commiteadas (`5968efe`/`ec56744`), pero su integración de
driver/UI/láser (T3b) sigue pendiente. El APK Starling `0.2.0-vr-dev` verificado
(148 816 681 bytes, SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`,
`hasCode=false`, con `prepare-kit.zip` propio y lanzadores nativos, sin dex ni jars/assets de Mojang)
se reconstruirá otra vez tras los cambios en curso y **no se ha probado en visor físico**. Quedan T3b
(integración UI quad + láser), T4b (interacción con `horizon-vr-world`), T6 (setup/login/recursos en VR;
el kit y los lanzadores nativos ya se empaquetan), rendimiento (multiview real/una espera GPU/FFR/72↔90
Hz) y la prueba física en Quest.
