# VRustCraft — brief para agentes (VR)

Rama `vr/mvp`, fork no oficial de Starling (`1541394`). Fecha: 2026-12-19. Base de esta revisión:
HEAD de referencia `ec56744` (T1b commiteado en `e6d8220`; primitivas quad OpenXR en
`5968efe`/`ec56744`; `horizon-vr-world` en `56de8e3`; empaquetado en `7b66cf6`/`4a63cb3`,
repackaging provisional `4d8d24f`). Al redactar, `git log` muestra además commits posteriores de
otros agentes (`c53a426`, `6c3f05c`, `4d8d24f`, `e4c50f5`, entre otros) y
cambios sin commit en el árbol de trabajo (integración T3b/confort/input, en curso y no auditados
aquí). Fuentes: `ARCHITECTURE.md`, `INTEGRATION.md`, `REVIEW.md`, `PORTING-PLAN.md`,
`VIVECRAFT-REFERENCE.md`, `QUESTCRAFT-REFERENCE.md`, `DEVICE_TEST.md`, `BUILD.md`, `references/`
(índice de URLs descargadas). **No hay prueba en visor físico.**

## Estado actual (commits y crates)

- **F1 probe** (`c01e080`, `8f49111`, `142ddf4`, `89dd07f`, `57927f3`): `crates/vr-probe` + `packaging/vr`
  producen un APK del probe 100 % nativo (arm64-v8a, minSdk 32/targetSdk 34, `hasCode=false`, sin kit
  ni lanzadores, loader Khronos
  empaquetado con SHA-256 pinneado, LOAD alineados 16 KiB, firmado con la clave debug pública). Escena
  estéreo multiview (cielo, rejilla, cubos), raycast de colocar/borrar bloques, mandos como marcadores,
  72 Hz y pausa. **9 tests en host**; APK release `0.1.0-probe` sin cambios (`2c89d572…f44`, 3 494 387
  bytes), verificado con `verify_apk.py`; **no probado en visor físico**.
- **Núcleo puro** (`c01e080`, `55f0c85`, `e333e32`): `crates/horizon-xr` (`math`, `config`, `input`,
  `comfort`, `locomotion`), sin FFI/wgpu/Android; **61 tests unitarios**. T2 añade locomoción/sprint,
  teletransporte validado (arco o plano, energía, destino), reducción de FOV, walk-in-place,
  seated/standing con offsets separados y bindings/resolve_input (reimplementación independiente).
- **Puente GPU** (`8f49111`, `bdfae9c`, `f3f4152`, `0a1711d`, `cbb43de`, `2bfd90b`; fixes de T1b en
  `e6d8220`; primitivas quad OpenXR en `5968efe`/`ec56744`): `crates/horizon-xr-gpu` (`context`,
  `session`, `swapchain`, `driver`, `ui_layer`), **22 tests** en la última verificación registrada
  (las primitivas `ui_layer` tienen además tests propios posteriores, no auditados aquí).
  `create_wgpu_device_for_views(..., stereo_multiview)` solo exige/habilita `Features::MULTIVIEW` y
  `max_multiview_view_count >= 2` real con `stereo_multiview = true`; T1b usa `false` para la ruta D2 por
  ojo (el wrapper `create_wgpu_device` mantiene `true`). `create_vr` es `unsafe` y recibe `&adapter`;
  `wait_image` devuelve `WaitImageOutcome`; `XrFrameDriver` ofrece `run_frame`, `run_frame_with_hook` y
  `run_frame_multi`, con `EyeFrame.focused` y `replace_swapchain`; `session` habilita Touch Plus si el
  runtime la ofrece. **Sin probar en visor**.
- **Renderer VR** (`c1048aa`, `8d039ac`; apoyo de T1b en `e6d8220`): `ViewSet::stereo`,
  `VrGpuInit`, `Renderer::new(..., vr: Option<VrGpuInit>)`, `Renderer::new_vr(...)` sin ventana,
  `window: Option<Arc<Window>>`, `Renderer::render_eye` (solo textura 2D de una capa) y
  `Renderer::render_eye_to_view(frame, target, target_view, view)` para la vista `D2` por capa de la
  swapchain `D2Array` (`EyeTarget::view`). Valida formatos `Bgra8Unorm`/`Rgba8Unorm`, hace readback y
  capturas por vista de capa, deja un único poll tras esperar a la GPU, y en VR desactiva
  TAA/FXAA/upscale/frame-gen/GPU culling/packs/skins GPU (`skins_entities()` es `false`).
  `gfx::vr_eye_tests`: 2 tests normales + 1 GPU `#[ignore = "daily"]` con fila en
  `tools/ci/ignored-tests/daily-horizon-client-render.txt`. `horizon-client-render` y `horizon-official`
  tienen `#![forbid(unsafe_code)]`.
- **T1b VR-first (commiteado en `e6d8220`; dos rondas de revisión corregidas)**:
  `crates/horizon-client/src/vr/{mod,camera,input,frame,actions,runtime,android}.rs` y
  `crates/horizon-client/src/game/runtime/vr.rs`, más apoyo en `game.rs`, `loading_window.rs`,
  `window_handler.rs`, `options.rs`, `input_mode.rs`, `saving.rs`, `android.rs`, `android_lib.rs` y
  `entry.rs`. `vr/android.rs` detecta la actividad VR (categorías o `HORIZON_VR` de `horizon-args.txt` y
  entorno), comparte el preámbulo Android (`android::process_preamble`/`game_preamble`) y expone
  `android::finish_process`/`finish_activity`/`activity_destroyed` con eventos Pause/Resume/Stop/Destroy.
  `VrPlatformState` (`vr/runtime.rs`) ordena el drop (acciones/swapchain/sesión antes de wgpu/runtime),
  recrea la swapchain (`recreate_swapchain`/`replace_swapchain`) y llama a `Renderer::new_vr`/boot
  renderer. `game/runtime/vr.rs` carga recursos sin winit con boot/progreso/error en estéreo, hace handoff
  a `Game` real con `Renderer::new_vr`/`build_vr_renderer` (`window=None`, `windowless_vr`), ejecuta
  `Game::idle` dentro de `XrFrameDriver::run_frame_multi`, dibuja un `Frame` por frame XR a ambos ojos con
  `render_eye_to_view`, usa cámara f64 (`place_head_at`/`eye_view`) relativa a `Frame.camera`, FOV de
  culling conservador sin contaminar `Frame.fov_degrees`, `frame.depth_far`, input VR por el pipeline
  interno de `Game` (`InputOrigin::Agent`), sneak con dueño único, pausa/back, frame de `pending_save` en
  estéreo, hooks de cierre (`narrator::stop`/`write_report`/`native_client_stopped`/
  `native_game_shutting_down`), `display_mode` flat/fallback y `HORIZON_VR`. **Tests `vr::` = 11**; fmt
  OK, host check y `cargo ndk ... -p horizon-android` OK; **sin probar en visor físico**.
- **T3 UI VR** (`7c04891`, commiteado; con ampliaciones posteriores en curso): `crates/horizon-vr-ui`
  (`panel`, `laser`, `quad_layer`, y luego `keyboard`/`radial` en `c53a426` + cambios sin commit):
  panel mundo/head-locked perezoso, hit-test rayo→quad (cara frontal, clipping, bordes),
  `StarlingScreen` GUI↔píxeles, láser con histéresis/arrastre/cancel, `QuadLayerDesc`/layout de
  textura swapchain 256 B; **36 tests** en la base commiteada (`7c04891`); lógica pura, aún sin
  consumidor en `horizon-client`. Las **primitivas quad OpenXR** (`XrCompositionLayerQuad` con
  sub-imagen, validación de view-space, etc.) ya están commiteadas en `crates/horizon-xr-gpu/src/ui_layer.rs`
  (`5968efe` y `ec56744`); **la integración de driver/UI/láser en `horizon-client` sigue pendiente**
  (T3b; hay cambios en curso sin commit que no se dan por terminados).
- **T4 interacción** (`7c04891`, con alineado de alcances/reglas en `56de8e3`): `crates/horizon-vr-world`
  (`raycast`, `interaction`, `hands`): DDA voxel, selección aim/mano/cabeza con cooldown, máquina
  `Idle/Placing/Breaking/Using` con histéresis/AABB f64/validación de colocación, IK de dos huesos y
  agarre a dos manos; **29 tests** en la base commiteada (`7c04891`; `56de8e3` ajusta alcances y
  reglas); lógica pura, aún sin consumidor en `horizon-client` (T4b).
- **Ajustes Vivecraft** (`da4fdeb`, `2130693`, con correcciones de paridad posteriores en `6c3f05c`):
  `crates/vr-vivecraft-options`, crate aislado **LGPL-3.0-or-later**, derivado/portado en Rust de
  Vivecraft 1.17 (no es reimplementación independiente; Copyright 2013 Pete Tabram, Mark Browning,
  StellaArtois y colaboradores) con 116 campos de `VRSettings`, 86 `VrOptions`, perfiles, códec,
  enums, overrides de servidor, cámara externa y estilos de teletransporte; **92 tests** en la última
  verificación registrada (`da4fdeb`/`2130693`); aviso en `THIRD_PARTY_NOTICES.md`,
  `LICENSES/IMPORTS` y textos completos en el crate (`LICENSE` LGPLv3 y `COPYING` GPLv3). Avisos de
  Helio/indite con textos MIT/Apache en `LICENSES/` y commits en `LICENSES/IMPORTS`
  (`cf11946…`, `a9d4e01…`).
- **Empaquetado** (`15be3a3`, `7b66cf6`, `4a63cb3`, repackaging provisional `4d8d24f`): keystore público
  versionado `packaging/vr/vrustcraft-debug.keystore`; `verify_apk.py --signer-sha256` estricto y
  `build_vr_apk.py --variant starling` con `AndroidManifest.starling.xml`. APK Starling VR-first
  verificado estáticamente `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (148 816 681 bytes,
  SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357` en el repackaging
  provisional tras `4d8d24f`; el build previo era `7f65c4a8b3ced7a756d9e0fdb59453497d5142b0df78ec181b496bc7377c4b2b`,
  mismo tamaño; paquete `dev.vrustcraft`,
  `minSdk 32`/`targetSdk 34`, `hasCode=false`): `libhorizon_android.so`, `libopenxr_loader.so`,
  `libstarling_java.so`, `libstarling_javac.so`, `libc++_shared.so`, `assets/prepare-kit.zip`
  (fuentes/clases propias de exportadores Horizon/Starling) y `META-INF` del firmante; sin
  `classes.dex`, sin runtime Java embebido y sin jars/assets de Mojang. Verificado estáticamente con
  `verify_apk.py --variant starling`; **se reconstruirá otra vez tras los cambios en curso** y **sin
  probar en visor físico**. El probe release `0.1.0-probe` no cambia y sigue verificado.
- **Docs**: `docs/vr/` + `docs/vr/references/` (86 archivos de texto, ≈ 1,3 MB, solo documentación,
  licencias y enlaces; incluye `LICENSE-1.17`, textos canónicos LGPL/GPL, comentarios de issues/PR,
  release 4.0.0 y licencias de Pojlib/QCXR; sin código fuente de Vivecraft/QuestCraft).
- **Concurrencia**: T1b ya está commiteado (`e6d8220`), pero hay cambios de otros agentes en el árbol
  de trabajo (integración T3b/confort/input, sin commit) y HEAD observado al redactar `c53a426`
  (tras `6c3f05c`/`ec56744`); el APK se reconstruirá tras ellos. Comprobar `git status`/`git log`
  antes de asumir qué hay presente; no pisar los cambios de otros agentes en `crates/horizon-client`,
  `horizon-xr-gpu`, `horizon-vr-ui` o `horizon-client-render`.

## Reglas de oro

- **VR-first**: al abrir la app en Quest, el primer frame visible es VR (boot, carga, título, menús,
  mundo, HUD, inventario y pausa en el visor). Sin lanzador 2D ni ventana oculta visible; la actividad de
  arranque declara `com.oculus.intent.category.VR` + `org.khronos.openxr.intent.category.IMMERSIVE_HMD`
  (una actividad 2D auxiliar de importación, si existe, no se anuncia como `LAUNCHER`).
- **App/juego en Rust, sin dex**: el APK no lleva `classes.dex` ni Java/Kotlin de Android
  (`hasCode=false`) ni runtime Java embebido; Python/Java solo para herramientas de
  `packaging/`/`tools/`. El APK Starling sí empaqueta código propio de preparación:
  `assets/prepare-kit.zip` (fuentes y clases Java propias de exportadores Horizon/Starling) y los
  lanzadores nativos `libstarling_java.so`/`libstarling_javac.so` + `libc++_shared.so`, que arrancan
  el JDK 25 descargado al preparar (no embebido). El FFI (`ash`/`openxr`/`wgpu-hal`) vive aislado en
  `horizon-xr-gpu`; `horizon-client-render` no puede usar `unsafe`.
- **Cero assets/código de Mojang**: nunca commitear jars, assets, fuentes descompiladas ni `.local/`; el
  jugador aporta su Minecraft legal. `tools/check_public_tree.py` rechaza archivos prohibidos (también
  `.java` nuevos).
- **Licencias / originalidad**: la especificación es `VIVECRAFT-REFERENCE.md` + `PORTING-PLAN.md` +
  `references/`. **No copiar código fuente de Vivecraft ni de QuestCraft.** Si algún día se traduce más
  código Vivecraft (cabeceras 1.17: «Licensed under the LGPL 3.0 or later»), aislarlo como módulo/crate
  **LGPL-3.0-or-later** con aviso, copyright (Pete Tabram, Mark Browning, StellaArtois y colaboradores),
  fuente y textos de licencia, y revisión legal (el repo es PolyForm Shield 1.0.0 + Starling Additional
  Terms); lo recomendado es reimplementar comportamiento. `crates/vr-vivecraft-options` ya es un crate
  aislado **LGPL-3.0-or-later**, derivado/portado en Rust de Vivecraft 1.17 (no es reimplementación
  independiente), con aviso en `THIRD_PARTY_NOTICES.md` y textos completos en su `LICENSE` (LGPLv3) y
  `COPYING` (GPLv3), asumiendo aviso, fuente, licencia y relinkado; su importación y la de Helio/indite
  están registradas en `LICENSES/IMPORTS` con commit de cada import (`b562f40…`, `cf11946…`,
  `a9d4e01…`) y textos en `LICENSES/`. De **QuestCraft no se reutiliza código**: el repo principal no
  tiene `LICENSE`, el wrapper tiene licencia contradictoria (LICENSE LGPL vs README GPLv3) y Pojlib
  mezcla LGPL con LightThinWrapper (PolyForm Shield) y LWJGLX sin licencia; solo comportamiento
  documentado; nada de QuestCraft/Pojlib/Unity sin resolver antes la licencia (ver `CONTRIBUTING.md`).
- **No duplicar juego/UI**: reutilizar `Screen`, `HudRenderer`, `use_hand`, `attack`, `break_block` y la
  entrada sintética existente (`InputOrigin::Agent`, rutas de `horizon-ctl`/control socket); nada de
  bifurcar lógica vanilla. Sin strings de UI hardcodeados (claves de traducción; opciones en `vr.json`).
- **Honestidad y alcance**: no afirmar «probado en visor» sin ejecutarlo en Quest; documentar en
  `DEVICE_TEST.md`. No reutilizar firma/login/update de Starling. FFR, passthrough, MSAA y mods de render
  quedan fuera del MVP.

## Bugs ya corregidos — NO reintroducir (`REVIEW.md`, `INTEGRATION.md`, `PORTING-PLAN.md`)

### Probe F1 / Android

- **Profundidad y marcadores**: una imagen de profundidad por imagen de swapchain (no compartir un depth
  entre frames in flight); buffers de marcadores de mano por frame-in-flight.
- **Orden de destrucción**: swapchain, recursos de render, input, espacios, frame stream/waiter, sesión e
  instancia XR **antes** de `VkDevice`/`VkInstance`, con idle entre medias. En `STOPPING`, `session.end()`
  antes de liberar la swapchain Vulkan. En Android, `android_main` sondea `MainEvent::Destroy` y el bucle
  sale destruyendo todo antes de soltar `AndroidApp`/`platform_info`.
- **Ciclo de frame**: `xrSyncActions` tras `xrBeginFrame` en todos los frames; con `!should_render`,
  estado no `FOCUSED` o pose inválida se cierra frame con capas vacías; errores de
  `locate_views`/`acquire`/`wait` cierran el frame; si `xrWaitSwapchainImage` falla **no** llamar
  `release_image` (el wrapper `openxr` hace `assert!(self.waited)`), cerrar con capas vacías y salir;
  swapchain marcada `Broken` hasta recrearla.
- **Latches/input**: pausa (B), reset (A) y flancos se consumen una sola vez; `XrInput::blur()` rearma
  latches al perder/ganar foco, en transiciones READY/STOPPING y frames `!should_render`; el input se lee
  **después** de validar foco, swapchain, `locate_views` y flags (no se pierden flancos en frames
  descartados).
- **Estado `VISIBLE`**: se renderiza y se lee input (latches al día), pero solo se aplican acciones en
  `FOCUSED`; cámara/rig/`anim_time` congelados en `VISIBLE`; sin `should_render` no se toca swapchain.
- **Muestreo tardío**: `acquire_image`+`wait_image` y espera del fence del slot antes de `locate_views`,
  input, transforms y uniforms/marcadores; `render_frame` solo resetea fence, sube datos y dibuja; los
  frames descartados tras esperar la imagen la liberan.
- **Input/math**: stick izq. comprueba `is_active`; ambos sticks usan deadzone radial que reescala y
  clampea magnitud a 1; sanear NaN/Inf (`pose_to_glam`, `unit_analog`, `stick_axis`, `place_from_ray`);
  manos/rayo exigen `POSITION_VALID | ORIENTATION_VALID` (ocultar mano/rayo si falta). Snap turn de 30°
  alrededor de la cabeza; histéresis `release < threshold` (puro ≤0,95·threshold; config
  `threshold-0,05`). Fallback `LOCAL` con `floor_lift` 1,6 m solo en LOCAL (STAGE lift 0). Proyección
  única `asymmetric_projection_zero_to_one` con reflexión Y Vulkan; pitch XR (positivo arriba) se niega
  para Starling (positivo abajo). Raycast sobre plano `y=0` y bloque centrado en `y=BLOCK_HALF`. Mono
  (`arraySize=1`): ambas vistas usan `views[0]` y capa 0. Touch Plus se sugiere con fallback a Oculus
  Touch; 72/90 Hz no fatal. `horizon_xr::math::look_yaw_pitch` es la fuente de signo.
- **Shaders/Vulkan**: `SceneUniforms` 304 B std140, `CubeVertex` 60 B, `MarkerVertex` 28 B; 8 `.spv`
  validados y reproducibles desde GLSL; dependencia del render pass incluye `EARLY_FRAGMENT_TESTS` y
  `LATE_FRAGMENT_TESTS`.
- **Empaquetado**: manifiesto con VR+IMMERSIVE_HMD, permisos `OPENXR`/`OPENXR_SYSTEM`, `uses-feature`
  headtracking v1 y Vulkan, `supportedDevices`, `excludeFromRecents`, `hasCode=false`; `<queries>` del
  broker Khronos; loader pinneado `49a3cb45…b96d0f`; `.so` sin comprimir (`ZIP_STORED`), `zipalign -P
  16` y **todos** los LOAD a 16 KiB; sin `classes.dex` ni Java/Kotlin de Android (el probe no lleva
  kit ni lanzadores; el APK Starling sí lleva `prepare-kit.zip` y lanzadores nativos, ver
  §Empaquetado); `verify_apk.py` valida todo, acepta firma v2
  o v3 y fija el SHA-256 del certificado debug público (`--signer-sha256` para otra clave).

### Puente XR↔wgpu y renderer

- **Versión Vulkan** (`context.rs`): elegir en la intersección `min(loader, runtime_max)` y `>= 1.3` y
  `>= runtime_min`; rechazar rangos invertidos o insuficientes. Contexto wgpu #10564: wgpu-hal 30.0.1 no
  limita la versión del device a la de la instancia; no crear la instancia por encima del runtime sin
  revisar. `Features::MULTIVIEW` y `max_multiview_view_count >= 2` real **solo** se exigen con
  `create_wgpu_device_for_views(..., stereo_multiview = true)`; con `false` (capas D2 por ojo o mono) no se
  piden ni habilitan y se acepta cualquier `max_multiview_view_count` (T1b usa `false`). `max_buffer_size
  <= u32::MAX`.
- **Swapchain**: `create_vr` (`unsafe`, recibe `&session`, `&device`, `&adapter`, tamaño, formato
  preferido y `array_size`) exige UNORM no-sRGB vía `negotiate_vr_format` (preferido sin sRGB →
  `Bgra8Unorm` → `Rgba8Unorm`; si no, `NoVrUnormFormat`), valida geometría/formato/límites; imágenes con
  `TextureMemory::External`, drop callback no-op y uso inicial `UNINITIALIZED`; wgpu nunca libera el
  `VkImage`; la swapchain guarda un clon del `wgpu::Device` declarado después de ella para que el
  `VkDevice` sobreviva a su destrucción; orden de campos/drop. `acquire_image` tolera la imagen ya
  adquirida; `wait_image` llama a `xrWaitSwapchainImage` crudo y devuelve `WaitImageOutcome::Ready` o
  `TimeoutExpired`; un fallo marca `Broken`; `release_image` también es crudo; `wait_gpu_idle` espera a la
  GPU antes de dibujar.
- **Driver**: `run_frame`/`run_frame_with_hook`/`run_frame_multi` comparten `run_frame_inner`; eventos y
  estados `READY`→begin, `STOPPING`→end, `EXITING`/`LOSS_PENDING`→`Exit`; swapchain rota se rechaza antes
  de `wait_frame`; el hook `before_locate` solo se llama en frames renderizables, después de
  adquirir/esperar la imagen, esperar a la GPU y localizar vistas válidas, y antes de `draw_eye`/`draw_views`;
  `VISIBLE` renderiza con `EyeFrame.focused=false` (el hook sí corre para
  mantener latches; el llamador congela acciones) y los frames saltados no llaman al hook; siempre se
  cierra el frame en error; `run_frame_multi` entrega todas las vistas y objetivos de una vez;
  `replace_swapchain` valida `array_size`/vistas y conserva la vieja si falla. `PRIMARY_STEREO` exige
  `array_size >= 2` y entrega a cada ojo su vista `D2` de capa (`EyeTarget.view`), nunca la `D2Array`;
  `PRIMARY_MONO` usa capa 0. El callback debe dejar la GPU terminada antes de volver.
- **Renderer**: `VrGpuInit` valida formato UNORM no-sRGB (`Bgra8Unorm`/`Rgba8Unorm`) y tamaño >0 ≤
  `max_texture_dimension_2d`; `Renderer::new(..., vr: Option<VrGpuInit>)`; `Renderer::new_vr(...)` sin
  ventana; `window: Option<Arc<Window>>`; `render_eye` exige renderer VR, sin surface, objetivo 2D de una
  sola capa, formato/tamaño válidos y **rechaza** una textura con varias capas (hay que usar
  `render_eye_to_view(frame, target, target_view, view)` con la vista `D2` de la capa); en VR fuerza SDR,
  desactiva TAA/FXAA/upscale/frame-gen/HDR/GPU culling/packs/shader packs/world views de mods y
  `skins_entities()` es `false` (el registro de skinning GPU se acumula por frame y el segundo ojo lo
  duplicaría); restaura `config`, caché de profundidad, `offscreen`, `vr_eye`, `vr_eye_view`,
  `paced_elsewhere`, `hud.zoom` y `world_post.scale` incluso al error; al volver `Ok` la submission está
  drenada y la GPU terminada (`queue.wait` + `device.poll(Wait)`, un único poll); capturas/readback usan
  `target_view_for`/`Readback::present_to_view` por capa. `vr_eye_tests`: 2 + 1 GPU ignorado.
- **T1b (evitar regresiones)**: no reintroducir los fallos corregidos en dos revisiones: input
  Shift/Ctrl cancelado; pipeline de pantallas/título omitido; doble toggle de sneak (dueño único en
  `VrControlState`); `VR_FRAME` sin limpiar en error (guard RAII + frame no consumido se aborta con capas
  vacías); frames de `pending_save` sin dibujar; skinning GPU roto en ojo derecho; hooks de cierre
  (`narrator::stop`/`write_report`/`native_client_stopped`/`native_game_shutting_down`) ausentes; handoff
  de carga incompleto; duplicar `run_frame_multi`; cierre/diagnóstico en Destroy sin `finish_process`;
  Touch Plus sin habilitar; Pause/Resume/Stop sin drenar toda la cola de actividad; `display_mode` sin
  fallback; FOV de culling que contamina `Frame.fov_degrees` o `frame.depth_far` incoherente; `HORIZON_VR`
  ignorado en `horizon-args.txt`; binding de Back/Oculus ausente.
- **Riesgos de integración a respetar**: `apply_ui_settings` (`game/interface/options.rs`), `frame_autotune`
  y `shader_pack_inputs` no deben reactivar TAA/HDR/resolución/GPU culling/packs en VR (gatear). En doble
  pasada/doble llamada a `draw_frame` vigilar `views.primary()`, `entity_skin.register` acumulativo (en VR
  `skins_entities()` ya es `false`), `Uploads`/`section_copies` consumidos, hooks `world_views`/mods
  duplicados, `menu_blur_cache`, `first_frame`/capturas. `wait_submissions` solo espera al hilo, no a la
  GPU; `paced_elsewhere` evita esperas del renderer offscreen; el driver ya hace `wait_gpu_idle` por
  frame.
- **Limitaciones**: FFR (`XR_FB_foveation*` + `VK_EXT_fragment_density_map[2]`) no está en wgpu-hal
  30.0.1 (spike, no bloquea); `VrConfig::foveation_level` aún no se aplica; T1b dibuja dos pasadas D2 por
  ojo (multiview real y una sola espera GPU pendientes); cambio 72↔90 Hz pendiente de petición. Las
  primitivas quad layer OpenXR ya están commiteadas (`horizon-xr-gpu/src/ui_layer.rs`,
  `5968efe`/`ec56744`), pero la integración de driver/UI/láser en `horizon-client` (T3b), la
  interacción con `horizon-vr-world` (T4b) y setup/login/recursos en VR (T6) siguen pendientes; hay
  cambios en curso sin commit. Nada de esto está probado en visor físico.

## APIs clave

- **`horizon-xr`** (puro, sin FFI):
  - `math`: `Pose`, `Fov`, `StageWorld`, `eye_view`, `asymmetric_projection[_zero_to_one]`,
    `view_projection`, `head_pose_in_world`, `world_from_stage`, `look_yaw_pitch` (pitch positivo arriba;
    negar para Starling), `look_direction`, `snap_turn`, `smooth_turn`, `SnapTurnAccumulator`,
    `floor_offset`, `EYE_HEIGHT` (1,62 m).
  - `config`: `VrConfig { eye_resolution_scale: 0.8, refresh_hz: 72 (72|90), render_distance_chunks: 6
    (2..=32), foveation_level: 0 (0..=3), display_mode: "vr"|"flat"|"2d", comfort, input, locomotion }`;
    `ComfortConfig` (snap 30°, histéresis, smooth, viñeta/FOV, teleport, `simulate_falling`,
    `floor_height_offset`/`seated_floor_height_offset`, `mode` Standing/Seated, calibración,
    `teleport_plan(...)`/`walk_in_place_detector()`); `InputConfig`; `LocomotionConfig`; `load_or_default`/
    `save`/`sanitize` (`vr.json`).
  - `input`: `VrInputFrame`, `Edges`, `GameAction` (14: `Move, Turn, Attack, Use, Sprint, Jump, Sneak,
    Inventory, Menu, Pause, Drop, Back, Teleport, Radial`), `ActionBindings`, `ResolvedInput`,
    `apply_radial_deadzone`, `move_vector`, `look_delta`, `snap_requested`, `action_bits`, `resolve_input`.
  - `comfort`: `ComfortMode`, `SnapTurnState::snap_turn_direction`, `snap_turn_direction`,
    `vignette_intensity`, `fov_reduction*`, `WalkInPlaceDetector`, `teleport_arc`, `calibrate_floor`,
    `calibrated_eye_height`.
  - `locomotion`: `LocomotionConfig`, `LocomotionState`/`LocomotionStep`, `planar_move_direction`,
    `horizontal_gaze_direction`, `wants_sprint`, `plan_teleport` (arco con gravedad y callback de
    colisión), `plan_flat_teleport`, `validate_teleport_destination`, `TeleportHit`,
    `TeleportDestination`, `TeleportError`, `TeleportEnergy`, `snap_to_block_surface/center`.
- **`horizon-xr-gpu`** (`unsafe`, wgpu 30.0.1; **22 tests**):
  - `unsafe XrRuntime::load(platform_info, &ApplicationInfo) -> Result<XrRuntime, XrGpuError>` (carga
    loader; exige `khr_vulkan_enable2` y `khr_android_create_instance` en Android; elige
    `PRIMARY_STEREO`/`PRIMARY_MONO`; expone `recommended_width/height`, `view_config`,
    `available_extensions`; habilita `XR_FB_display_refresh_rate` y `XR_META_touch_controller_plus` si
    existen); `create_session(&SessionCreateInfo)` / `create_session_with_handles(&DeviceHandles)`.
  - `unsafe create_wgpu_instance(&xr_instance, system) -> wgpu::Instance`;
    `unsafe create_wgpu_device_for_views(&xr_instance, system, &instance, wanted_features,
    &[&CStr], stereo_multiview: bool) -> (Adapter, Device, Queue, DeviceHandles)` (con `true` exige
    `Features::MULTIVIEW` y `max_multiview_view_count >= 2` real; con `false` no lo pide ni habilita y
    acepta cualquier límite); `create_wgpu_device(...)` es el wrapper con `stereo_multiview = true`;
    `DeviceHandles::session_create_info()`.
  - `negotiate_vr_format(runtime_formats: &[u32], preferred: TextureFormat) -> Result<(u32,
    TextureFormat), XrGpuError>`; `unsafe XrStereoSwapchain::create_vr(&session, &device, &adapter,
    width, height, preferred_format, array_size)` (UNORM no-sRGB; `format`); `acquire_image()`;
    `wait_image(timeout) -> Result<WaitImageOutcome, XrGpuError>` (`Ready` | `TimeoutExpired`);
    `release_image()`; `textures()`, `array_views()`, `layer_views()`, `layer_view(image, layer)`;
    `wait_gpu_idle()`.
  - `XrFrameDriver::new(&XrRuntime, XrSession, XrStereoSwapchain)`;
    `run_frame<F: FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>>(&mut self, draw_eye)`;
    `run_frame_with_hook(before_locate: FnMut(&Session<Vulkan>, Time) -> Result<(), XrGpuError>,
    draw_eye)` (hook de input en frames renderizables, tras localizar vistas y antes de dibujar);
    `run_frame_multi(before_locate, draw_views: FnMut(&[EyeFrame], &[EyeTarget<'_>]) -> Result<(), String>)`
    (todas las vistas/objetivos de una vez; T1b lo usa para un `Frame` por frame XR);
    `replace_swapchain(new) -> Result<XrStereoSwapchain, XrGpuError>`. `FrameOutcome::{Rendered, Skipped,
    Exit}`; `EyeFrame { index, pose, fov, pose_xr, fov_xr, focused }` (`focused=false` en `VISIBLE`);
    `EyeTarget { image_index, layer, texture: &wgpu::Texture, view: &wgpu::TextureView }` (vista `D2` por
    capa).
  - `starling_eye_matrices(pose, fov, near, far) -> (glam::Mat4 /*vista*/, glam::Mat4 /*proyección*/)`:
    vista = inversa de la pose de ojo en espacio etapa; el llamador compone con `world_from_stage`;
    proyección asimétrica reverse-Z para `View { view, projection, aspect, tan_half_fov }`.
- **`horizon-client-render`**: `VrGpuInit { instance, adapter, device, queue, device_lost: Arc<AtomicBool>,
  format, width, height }`; `Renderer::new(..., vr: Option<VrGpuInit>)` (los call sites planos pasan
  `None`); `Renderer::new_vr(...)` (sin ventana); `Renderer::render_eye(&mut self, frame: &Frame,
  target: &wgpu::Texture, view: View) -> Result<bool>` (solo textura 2D de una capa);
  `Renderer::render_eye_to_view(&mut self, frame: &Frame, target: &wgpu::Texture,
  target_view: &wgpu::TextureView, view: View) -> Result<bool>` (vista `D2` de la capa de una swapchain
  `D2Array`); `ViewSet::stereo(left, right, cull)`; `window: Option<Arc<Window>>`.
- **`horizon-vr-ui`** (puro, 36 tests en la base `7c04891`; con ampliaciones de teclado radial/pointer
  en `c53a426` y cambios sin commit): `UiPanel`/`PanelSpace`/`StarlingScreen`, `LaserPointer`/
  `LaserConfig`/`PointerEvent`, `QuadLayerDesc`/`QuadTextureLayout`/`QuadSwapchainLayout` (sin consumidor
  en `horizon-client` todavía; T3b). Las primitivas OpenXR de la capa quad viven ya en
  `horizon-xr-gpu::ui_layer` (`5968efe`/`ec56744`), pero su integración de driver/UI/láser sigue
  pendiente.
- **`horizon-vr-world`** (puro, 29 tests en la base `7c04891`; alineado en `56de8e3`): `VoxelRay`/
  `raycast_voxels`/`RayHit`, `TargetSelector`/`TargetConfig`/`AimSource`, `InteractMachine`/
  `InteractConfig`/`WorldAction`/`Aabb`/`validate_placement`/`placement_position`, `HandTracker`/
  `solve_two_bone`/`two_hand_grip` (sin consumidor en `horizon-client` todavía; T4b).
- **Empaquetado**: `python3 packaging/vr/build_vr_apk.py [--profile quick] [--variant probe|starling]
  [--install]`; `python3 packaging/vr/verify_apk.py [--variant starling] [--signer-sha256 HEX] <apk>`;
  keystore público `packaging/vr/vrustcraft-debug.keystore`; build plana:
  `packaging/android/build_apk.py --profile quick`.

## Tareas T1–T4 (detalle y matices en `PORTING-PLAN.md`)

- **T1 — Conectar el driver XR con `Game` (F2).** T1a commiteado (`8d039ac`, `2bfd90b`); T1b commiteado
  en `e6d8220`: entrada VR en `android_lib.rs`/`vr/android.rs`, preámbulo Android común,
  `VrPlatformState`, carga de recursos sin winit en estéreo, handoff a `Game` real con `Renderer::new_vr`/
  `build_vr_renderer`, `run_frame_multi` + `Game::idle`, un `Frame` por frame XR a ambos ojos con
  `render_eye_to_view`, input básico, pausa/back, lifecycle Pause/Resume/Stop/Destroy, `display_mode`
  flat/fallback y hooks de cierre. **Pendiente**: prueba en Quest (aceptación), multiview real/una espera
  GPU, 72↔90 Hz.
  - *Aceptación*: compila host y `aarch64-linux-android`; tests puros de pose/proyección/signo de pitch;
    en Quest (documentado en `DEVICE_TEST.md`) primer frame VR, seguimiento de cabeza estéreo a 72 Hz, sin
    fugas de swapchain ni errores de validación al pausar/salir.
- **T2 — Locomoción, giro, teletransporte, confort y calibración.** Políticas puras commiteadas en
  `crates/horizon-xr` (`e333e32`, 61 tests): locomoción/sprint, teletransporte con gravedad o plano,
  energía, reducción FOV, walk-in-place, seated/standing, calibración y bindings. T1b cablea rig de
  cámara, giro snap/smooth y claves de movimiento; **pendiente** cableado completo en el juego de
  locomoción/roomscale/teletransporte/viñeta/calibración.
  - *Aceptación*: tests unitarios de histéresis snap, smooth, viñeta, arco (impacto, suelo, líquido,
    escalera, energía) y calibración; en visor: mover/strafe, snap 30° sin desplazar la cabeza, smooth
    configurable, teletransporte válido y rechazado, viñeta solo cuando corresponde, Reset Origin deja la
    altura guardada en `vr.json` y reiniciar la conserva.
- **T3 — Mapeo completo de entrada, UI/HUD y puntero láser.** Lógica pura commiteada en `horizon-xr`
  (input/actions) y `crates/horizon-vr-ui` (`7c04891`, 36 tests de base; ampliaciones en `c53a426` y
  trabajo en curso sin commit). T1b mapea mandos al pipeline de `Game` y dibuja HUD/pantallas dentro del
  frame por ojo. **Primitivas quad OpenXR commiteadas** (`XrCompositionLayerQuad`/sub-imagen/validación
  de view-space en `crates/horizon-xr-gpu/src/ui_layer.rs`, `5968efe`/`ec56744`). **Pendiente T3b**:
  integrar las primitivas en el driver, renderizar `Screen`/`HudRenderer` a textura y sintetizar
  `CursorMoved`/`MouseInput`/teclas por las rutas internas (`InputOrigin::Agent`); hay cambios en curso
  sin commit que no están verificados ni probados en visor.
  - *Aceptación*: tests de mapeo/flancos/rayo-plano/cursor; en visor se navegan menús y se hace clic en
    inventario, el puntero coincide con el láser, pausa/inventario bloquean acciones de mundo, no se
    duplica lógica de `Screen`/`HudRenderer` y los eventos se ven en pruebas.
- **T4 — Interacción de mundo y trackers básicos.** Lógica pura commiteada en `crates/horizon-vr-world`
  (`7c04891`, 29 tests: DDA voxel, selección aim/mano/cabeza, máquina de interacción, colocación
  validada, IK/agarre; alcances/reglas alineados en `56de8e3`). **Pendiente T4b**: consumirla en
  `horizon-client`/`game/runtime/vr.rs` reutilizando `use_hand`, `attack`, `break_block`;
  contorno/háptico y roomscale después.
  - *Aceptación*: tests de selección/alcance y umbrales de altura; en single-player y LAN/servidor se
    coloca/usa/rompe bloque y se interactúa con entidad respetando el alcance vanilla, sin caminos
    duplicados; `cargo test -p horizon-xr` y la prueba en visor quedan documentadas en el PR.
- **T6 — Setup/login/recursos en VR.** Pendiente: importación de la copia legal de Minecraft, inicio de
  sesión y descarga de recursos dentro del visor sobre NativeActivity sin dex (el APK Starling lleva
  `prepare-kit.zip` y lanzadores nativos que arrancan el JDK 25 descargado al preparar; no embebe JVM).

## Referencias y verificación

- `docs/vr/references/README.md` indexa los 86 archivos descargados (URLs, commits/tags pinneados,
  fechas); `references/wgpu/OPENXR-NOTES.md` resume el puente wgpu/OpenXR.
- Tests/checks útiles: `cargo test -p horizon-xr -p horizon-vr-ui -p horizon-vr-world
  -p vr-vivecraft-options -p horizon-xr-gpu` (host), `cargo test -p vr-probe` (host),
  `cargo test -p horizon-client --lib vr::` (11 tests), `cargo test -p horizon-client-render --lib
  gfx::vr_eye_tests` (2 + 1 GPU ignorado), `cargo check -p horizon-client --profile quick`,
  `cargo ndk -t arm64-v8a --platform 32 check --profile quick -p horizon-android`,
  `python3 packaging/vr/verify_apk.py <apk>` y `python3 packaging/vr/verify_apk.py --variant starling
  target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`. Las cifras citadas son las de la última verificación
  registrada; hay ampliaciones/cambios en curso sin commit. **Ninguna build se ha probado en visor
  físico** y el hash/tamaño del APK es volátil hasta el rebuild final.
- Antes de tocar código: `git status` (puede haber otros agentes; no pisar crates ajenos) y leer
  `INTEGRATION.md` §3.b y §5.
