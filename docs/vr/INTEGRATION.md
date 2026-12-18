# Integración F2 — Minecraft de Starling en VR (VR-first)

Estado: **en implementación**. El APK VR actual es el probe F1 jugable (`crates/vr-probe`: escena
inmersiva, mandos y colocación de bloques). El puente `crates/horizon-xr-gpu` (contexto wgpu sobre
el `VkInstance`/`VkDevice` de OpenXR y swapchains envueltas) ya existe y compila para host y
Android, pero **no se ha probado en visor**. El renderer ya expone la costura `VrGpuInit` + `Renderer::render_eye` (ver abajo); falta el driver de juego/entrada/UI que la use.

## Requisito de arranque (aclaración de producto)

Al abrir VRustCraft en Quest todo debe verse en el visor desde el primer frame, como Vivecraft:
boot, carga, título, menús, mundo, HUD, inventario y pausa. No debe haber un lanzador 2D ni una
ventana Android oculta que el usuario tenga que mirar en un panel. El único catálogo de entrada es
la actividad VR (`com.oculus.intent.category.VR` + `IMMERSIVE_HMD`); una actividad 2D auxiliar de
importación de archivos, si existe, no se anuncia como `LAUNCHER` y solo se abre desde el menú VR.

## Cadena de arranque propuesta

```
VrGameActivity (NativeActivity, sin surface propio)
  └─ android_main(AndroidApp)  [bandera VR en starling_vr_on_create o actividad propia]
      └─ horizon_client::vr::main
          ├─ OpenXR: Entry → Instance → System → Vulkan VkInstance/VkDevice → Session
          ├─ wgpu: Instance/Adapter/Device/Queue envueltos sobre ese VkDevice (wgpu-hal)
          ├─ UILayer (XrCompositionLayerQuad): boot/loading/título/menús/inventario
          ├─ Game (ticks 20 TPS) + Renderer (mundo estéreo)
          └─ bucle OpenXR: poll → wait_frame → begin_frame → sync actions → locate_views
                          → render ojos + UI → end_frame
```

- El driver XR sustituye a `winit` como reloj de frames. El juego ya tiene `EventLoopCtl`
  (`game/runtime/event_loop.rs`) y `run_headless` (`game/runtime/headless.rs`) como precedente
  para un bucle propio; `EventLoopCtl` debe ser público dentro del crate o exponerse un driver
  equivalente en `game/vr/`.
- `App`/`LoadingScreen`/`Game` se ejecutan sin depender de `RedrawRequested`: el driver XR llama a
  los mismos pasos de tick/idle/render que `Game::idle`, pero el resultado de render va a capas
  OpenXR. Cualquier ventana `winit` que el código existente siga necesitando durante F2 se crea
  oculta y nunca es la salida visible.
- Las pantallas de boot/carga se dibujan desde el primer momento en una capa quad (o en el mundo)
  mediante `HudRenderer` sobre una textura wgpu; nunca se muestra la surface Android.

## 1. Puente OpenXR ↔ wgpu (`crates/horizon-xr`, nuevo módulo FFI)

El renderer de Starling es wgpu 30.0.1; no se reescribe en `ash`. El `VkInstance`/`VkDevice` los
crea OpenXR (`XR_KHR_vulkan_enable2`) y wgpu los envuelve con `wgpu-hal` (patrón documentado por
Helio/indite y verificado en la API local de wgpu 30.0.1):

1. `openxr::Entry::load(&AndroidPlatformInfo)`; extensiones `khr_vulkan_enable2`,
   `khr_android_create_instance`, `fb_display_refresh_rate` (72 Hz por defecto, 90 opcional),
   `khr_vulkan_swapchain_format_list` y, si existe, familia `fb_foveation*` (spike aparte).
2. `graphics_requirements::<Vulkan>` antes de crear nada; `VkInstance` con las extensiones que
   `wgpu-hal` pide (`Instance::desired_extensions`), `VkPhysicalDevice` y `VkDevice` con
   `multiview` + features/límites que wgpu necesita (`max_buffer_size <= u32::MAX`, etc.).
3. Envolver con `wgpu::Instance::from_hal::<Vulkan>`, `expose_adapter`,
   `adapter.device_from_raw`, `create_adapter_from_hal`, `create_device_from_hal`.
4. Swapchains: `texture_from_raw(VkImage, …, TextureMemory::External)` +
   `Device::create_texture_from_hal::<Vulkan>(…, TextureUses::UNINITIALIZED)`; nunca liberar el
   `VkImage` (lo posee OpenXR).
5. `unsafe` concentrado en `crates/horizon-xr-gpu/src/{context,session,swapchain}.rs`
   (`create_wgpu_instance`, `create_wgpu_device`, `XrRuntime`, `XrStereoSwapchain`), con
   comentarios `SAFETY`. El crate puro `crates/horizon-xr` (`math`, `config`, `input`, `comfort`)
   sigue sin depender de OpenXR/wgpu.

Verificado en el árbol: `third_party/wgpu-hal` ya trae `texture_from_raw`, `device_from_raw`,
`expose_adapter`, `MULTIVIEW` y `multiview_mask`; `Cargo.lock` ya incluye `openxr 0.23.0`, `ash` y
`wgpu` para `horizon-xr-gpu`.

## 2. Rutas de render estéreo

### A. Objetivo: multiview en una pasada (`VK_KHR_multiview`)

- Una `XrSwapchain` con `arraySize = 2`; textura wgpu `D2Array`; `multiview_mask = 0b11` en cada
  pase de mundo. En F1 el camino Vulkan crudo está compilado y verificado estáticamente (no
  probado aún en visor físico).
- En Starling exige: `Features::MULTIVIEW` en el device; `multiview_mask: NonZeroU32(3)` en los
  ~87 lugares con `multiview_mask: None`; `Globals` por vista (matrices, `inverse_view`, `aspect`,
  `tan_half_fov`, `view_origin`, `world_view`); shaders de mundo leyendo
  `@builtin(view_index)` (`terrain.wgsl`, `entity.wgsl`, `cull.wgsl`, `gpu_culling.wgsl`,
  `world_primitives.wgsl`, `border.wgsl`, `visbuffer.wgsl` y los de packs nativos);
  `ViewSet::stereo(left, right, cull)` y objetivos de profundidad/post de 2 capas.
- El culling usa la unión de frusta; la oclusión, TAA, blur de menú, espejo de agua y world views
  de mods quedan fuera del MVP.

### B. Contingencia: doble pasada por ojo

- Dos `XrSwapchain` de una capa (una por ojo). El renderer dibuja el frame dos veces con la misma
  geometría preparada, cambiando `views.primary()` y `Globals` por ojo; sin tocar shaders.
- Requiere separar `Renderer::render`/`draw_frame` de la adquisición/presentación (`FrameSink`) y
  aceptar `EyeTargets` externos; hoy `draw_frame` usa `self.surface`/`self.offscreen`, un
  `self.depth` único, `self.config` y `self.views(frame)` con una sola vista.
- Es el plan B si la conversión a multiview bloquea F2; el probe F1 mantiene el camino multiview.

## 3. Cambios por archivo (F2)

- `crates/horizon-xr/`: añadir módulos FFI `xr.rs` (instancia/sesión/espacios/eventos/refresh
  rate), `gpu.rs` (contexto wgpu sobre VkDevice de OpenXR), `targets.rs` (swapchains y vistas),
  `actions.rs` (action sets Oculus Touch → `input::VrInputFrame`), `ui_layer.rs` (quad layer).
  `math/config/input/comfort` ya existen y tienen tests.
- `crates/horizon-client-render/src/gfx/view.rs`: **`ViewSet::stereo(left, right, cull)` implementado**.
- `crates/horizon-client-render/src/gfx.rs`: **costura VR implementada** — `VrGpuInit { instance,
  adapter, device, queue, device_lost, format, width, height }`, `Renderer::new(..., vr:
  Option<VrGpuInit>)` (todos los call sites pasan `None` salvo el futuro driver VR) y
  `Renderer::render_eye(&mut self, frame, target: &wgpu::Texture, view: View)`. En VR el renderer
  no abre device/surface, usa SDR, desactiva TAA/FXAA/upscale/frame-gen/GPU culling/shader packs y
  espera a la GPU (`device.poll(Wait)`) antes de devolver, para poder liberar la imagen OpenXR.
  Requisito: el formato de la textura OpenXR debe coincidir con `output.frame.format` (negociar
  UNORM no-sRGB en `horizon-xr-gpu`). Test puro `gfx::vr_eye_tests` OK; `cargo ndk check
  -p horizon-android` OK. **Falta** el driver VR (bucle XR + `render_eye` por ojo + swapchains) y
  construir las `View` por ojo desde `xrLocateViews`/`horizon_xr::math`.
- `crates/horizon-client-render/src/gfx.rs`: `GpuContext` inyectable; `Renderer::views` usa el
  `ViewSet` externo cuando hay XR; dividir adquisición/presentación de `draw_frame`; desactivar TAA/FXAA/
  upscaling/HDR/frame-gen/dynamic-resolution en VR; objetivos por ojo; post-proceso por ojo.
  Defaults seguros en VR: sin shader packs, sin packs nativos, sin occlusion graph, sin espejo de
  agua, sin world views de mods, sin frame generation.
- `crates/horizon-client/src/vr/` (nuevo): driver de bucle XR, rig de cámara (`StageWorld`),
  inyección de cámara en `Frame` (yaw/pitch desde orientación XR), acciones de juego (mover,
  snap/smooth turn, ataque/uso, agarre, salto, sneak, inventario, pausa, drop), teletransporte,
  viñeta, calibración de suelo, carga de recursos del usuario y selección de mundo.
- `crates/horizon-client/src/android_lib.rs` (el crate `horizon-android` apunta su `[lib] path`
  ahí): segundo entrypoint VR (`starling_vr_on_create`) que marca modo VR antes de
  `android-activity` y llama a `horizon_client::vr::main`; el `android_main` normal sigue intacto
  para la build plana.
- `packaging/android/`: variante de manifiesto VR-first (solo `VrGameActivity` con categorías VR +
  `LAUNCHER`, `minSdk 32`, `targetSdk 34`, `supportedDevices`, loader Khronos empaquetado); sin
  reutilizar firma, login ni update de Starling. La build plana no cambia.
- `crates/horizon-client/src/game/...`: pantallas existentes (`Screen`, `HudRenderer`) se dibujan
  a la textura del quad layer; el puntero láser sintetiza `CursorMoved`/`MouseInput` con el mismo
  camino que `horizon-ctl`/replays; no se duplica lógica de UI.
- `crates/horizon-mod-render`: los hooks `world_drawn`/`hand_drawn`/`world_views` reciben una
  vista única; en VR se desactivan o se llaman por ojo con matrices de ese ojo. Content mods
  `.hmod` (datos) no cambian de formato.

## 4. Input y confort

- `horizon-xr::input` ya define el mapeo Touch Plus y `Edges`/`snap_requested`; el adaptador de
  acciones crea un action set con perfil `/interaction_profiles/oculus/touch_controller`
  (thumbsticks, triggers, squeeze, A/B/X/Y, menu, poses aim/grip). El probe F1 ya usa un subconjunto
  (mover, snap turn, trigger, A re-centrar, B pausa).
- Defaults: stick izq. mover (analógico), stick der. giro; RT atacar/minar; LT usar/colocar; grip
  der. usar/colocar; grip izq. sprint; A saltar; B agacharse; Y inventario; Menú pausa; X soltar;
  click stick der. sneak. Todo en `vr.json` (`VrConfig`/`InputConfig`).
- Confort: snap turn 30° por defecto con histéresis, smooth opcional, viñeta durante giro
  artificial (`comfort::vignette_intensity`), teletransporte en arco (`comfort::teleport_arc`),
  altura de suelo calibrada (`comfort::calibrate_floor`), 72 Hz por defecto y 90 Hz opcional.
- `Frame` de Starling usa yaw/pitch con pitch positivo hacia abajo: al pasar la orientación XR a la
  cámara del juego se niega el pitch (`horizon_xr::math::look_yaw_pitch` y test).

## 5. Foveación y ciclo de vida

- FFR (`XR_FB_foveation` + `XR_FB_foveation_configuration` + `XR_FB_foveation_vulkan` +
  `XR_FB_swapchain_update_state` + `XR_META_vulkan_swapchain_create_info` y
  `VK_EXT_fragment_density_map[2]`) necesita adjuntar el fragment density map al render pass;
  `wgpu-hal` no lo soporta. Es un spike que exige parchear `third_party/wgpu-hal` o un pase Vulkan
  propio; no bloquea F1/F2. El quad de UI (capa de composición) queda fuera de la foveación.
- Ciclo de vida: estados OpenXR (`READY`→begin, `STOPPING`→end, `LOSS_PENDING`/`EXITING`→salir),
  foco/visibilidad (`VISIBLE`/no `FOCUSED` = frame vacío), `onPause`/`onResume` de Android,
  recreación de swapchains, cambio 72↔90 Hz con `XR_FB_display_refresh_rate`, y liberación de
  todos los handles OpenXR antes de destruir el `VkDevice`/`VkInstance`.

## 3.b Hallazgos verificados en el renderer (para no romper nada)

- **`#![forbid(unsafe_code)]`** en `crates/horizon-client-render/src/lib.rs` y en
  `horizon-official`: el puente `wgpu-hal`/OpenXR (`Instance::from_hal`,
  `expose_adapter`, `device_from_raw`, `create_device_from_hal`, `texture_from_raw`,
  `create_texture_from_hal`, `as_hal`) debe vivir en un crate wrapper con `unsafe` aislado (p.
  ej. `horizon-xr` o un `horizon-xr-gpu`), que entregue a `gfx.rs` objetos wgpu ya construidos.
  Precedente: `crates/horizon-hdr`.
- **`Renderer::new`** (`gfx.rs:2954-5680`) mezcla apertura de device y construcción de recursos;
  tiene 16 llamadas. No cambiar su firma: extraer un constructor interno a partir de un
  `GpuContext` y añadir `Renderer::new_vr(gpu_context, size, format, …, target)` que fabrique
  `Opened { surface: None, configured: None, … }`, un `SurfaceConfiguration` manual, SDR forzado
  (`hdr=None`, `FrameRequest::default()`, `DisplayReading::default()`, `output_caps.hdr=None`),
  `offscreen=Some(target)` y `window` opcional/oculta. `draw_scaled_frame` (`gfx.rs:8394-8452`)
  ya es la plantilla para guardar/restaurar `config`, `depth`, `offscreen`, `surface`, `hdr`,
  `world_post.scale` y `hud.zoom` alrededor de un `draw_frame` alternativo.
- **`window: Arc<Window>` no es opcional** (`gfx.rs:1282`); solo se usa en `Renderer::new`
  (`:3045`), `recreate_surface` (`:5924`), frame generation (`:8551`) y
  `pre_present_notify` (`:12670`/`:12770`). Con `surface=None`, frame-gen off y HDR off no se
  toca en runtime; para F2 conviene hacerlo `Option` o mantener una ventana oculta.
- **Estado que rompe la doble llamada a `draw_frame`**: `views.primary()` único
  (`gfx.rs:8683,8879,8929`); `entity_skin.register` acumula `frame.new_model` en cada llamada
  (`gfx/entity_skin.rs:279-323`) → desactivar skinning GPU o hacerlo idempotente; `world_views`
  y hooks de mods (`gfx.rs:9183,12398,12403`, `world_views.rs`) se dispararían dos veces;
  `menu_blur_cache` puede saltarse el mundo (`draw_kept_menu`); `first_frame`/markers/capturas
  son de un solo uso; los `Uploads` y `section_copies` se consumen en la primera llamada.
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
  (`game/runtime/event_loop.rs`) son el precedente; `Game::idle` ya dispara
  `RedrawRequested` síncrono con `--offscreen` (`window_handler.rs:318-340`). El cálculo de
  `steps` usa `Instant::now()` (`game.rs:10434-10485`), no el tiempo XR; para F2 se puede usar
  `predicted_display_time` para el pacing. `Game::render_with` (`game.rs:8207-9120`) construye
  el `Frame` y llama `consume(renderer, &frame)`; `Frame.camera/yaw/pitch` se arma en
  `:8931-8944` y la cámara del jugador en `game/interface/perspective.rs:315-399`.
- **Input sintético**: `handle_window_event` acepta `&dyn EventLoopCtl`; `CursorMoved`+
  `MouseInput` con `InputOrigin::Agent` ya se usan en `game/agent/mod.rs:1060-1095`. Para
  teclado, `WindowEvent::KeyboardInput` no se puede construir desde fuera de winit: usar las
  rutas internas que usa el control socket (`control.rs:752-943`, `control_key_down`,
  `mapped_key_event`, `socket_key_input`). El pitch de Starling es positivo hacia abajo;
  `horizon_xr::math::look_yaw_pitch` devuelve pitch positivo hacia arriba (negarlo).
- **`Renderer::render` es `replaceable`** (`gfx.rs:8303`) para mixins de mods nativos; añadir
  `render_stereo`/`render_to` sin cambiar la firma de `render`, y desactivar hooks de mods que
  asumen una vista. `render_slots::SLOTS` es un `OnceLock`: gatear llamadas, no desinstalar.

## 6. Criterios de aceptación F2

- Al abrir la app en Quest 3, el primer frame visible es VR (boot/carga en capa quad o mundo), sin
  panel 2D.
- Mundo de Starling en estéreo con seguimiento de cabeza, movimiento y giro con mandos, acciones
  de juego, pausa/inventario en capa VR, sin caídas de frame a 72 Hz con render distance 6 y escala
  de ojo configurable (objetivo de presupuesto GPU documentado).
- Pausa/reanudación, pérdida de foco y cambio de frecuencia sin fugas de swapchain ni errores de
  validación; pruebas unitarias de matemática/mapeo/config y prueba en visor documentada.

## Estado actual del driver (nuevo)

`crates/horizon-xr-gpu/src/driver.rs` implementa `XrFrameDriver::run_frame(draw_eye)`: gestiona
eventos/estado de sesión, `wait_frame`/`begin_frame`, `locate_views` con validación de flags,
adquisición/espera/liberación de la swapchain y `end_frame` con `CompositionLayerProjection`; por
cada ojo entrega `EyeFrame { index, pose, fov, pose_xr, fov_xr }` y la textura `wgpu` de la
swapchain al callback `draw_eye`, que es donde el juego debe construir la `View` y llamar a
`Renderer::render_eye`. Compila host y Android; sigue sin probarse en visor. Con esto quedan
implementadas las tres piezas del puente (contexto wgpu, swapchain y bucle de frame); falta el
pegamento en `horizon-client` (arranque VR-first, llamada a `render_eye`, cámara/input/UI) para
tener Minecraft jugable en VR.
