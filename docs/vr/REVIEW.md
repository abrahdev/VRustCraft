# Revisión triple — VRustCraft F1 + núcleo VR

Fecha: 2026-12-18. Base: Starling `1541394` + rama `vr/mvp`.

## Revisión 1 — automática y compilación

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check -p horizon-xr -p vr-probe` | OK |
| `cargo test -p horizon-xr` | 24 tests OK |
| `cargo test -p vr-probe` (host) | 7 tests OK (incluye sandbox de bloques) |
| `cargo clippy -p horizon-xr --all-targets -- -D warnings` | OK |
| `cargo clippy -p vr-probe --target aarch64-linux-android -- -D warnings` | OK |
| `cargo check -p horizon-xr --target aarch64-linux-android` | OK |
| `cargo check -p vr-probe --target aarch64-linux-android` | OK |
| `spirv-val --target-env vulkan1.1` para los 8 `.spv` | OK |
| Recompilar los 8 shaders GLSL (`.vert`/`.frag`) con `glslc --target-env=vulkan1.1` y comparar SHA-256 con los `.spv` versionados | 8/8 idénticos |
| `python3 packaging/vr/build_vr_apk.py --profile quick` | OK, APK firmado |
| `python3 packaging/vr/verify_apk.py <apk>` | todas las comprobaciones OK |
| `python3 packaging/android/build_apk.py --profile quick` (upstream plano, antes de los cambios VR) | OK, `starling-0.9.0-arm64-v8a.apk` |
| `cargo test --profile quick -p horizon-client-render --lib gfx::view::tests` | 3 tests OK (incluye `ViewSet::stereo`) |

## Revisión 2 — lógica OpenXR/Vulkan (manual)

Se leyó `crates/vr-probe/src/{lib,app,logging}.rs` completo y los shaders. Problemas encontrados y
corregidos antes de cerrar:

1. **Carrera en el depth buffer**: había un único `depth_image`/`depth_view` compartido por todos
   los framebuffers; con `PIPELINE_DEPTH=2` dos submissions en vuelo podían escribir profundidad a
   la vez. Ahora hay una imagen de profundidad por imagen de swapchain y cada framebuffer usa la
   suya.
2. **Orden de destrucción**: se destruía el `VkDevice`/`VkInstance` antes de soltar
   `xr::Instance`. Ahora se destruyen primero swapchain, recursos de render, `XrInput`, espacios,
   frame stream/waiter, sesión e instancia OpenXR; después se espera idle y se destruyen device e
   instancia Vulkan.
3. **`STOPPING`**: se destruía la swapchain antes de `xrEndSession`. Ahora se llama primero a
   `session.end()` y después se liberan los objetos Vulkan propios de la swapchain.
4. **Botón B**: la pausa se alternaba en cada frame mientras B seguía pulsado. Ahora hay flanco por
   latch (`pause_latched`).
5. **Stick izquierdo inactivo**: se leía `current_state` sin comprobar `is_active`; ahora devuelve
   cero si el action no está activo. El stick derecho ya lo comprobaba.
6. **Touch Plus**: además del perfil Oculus Touch se sugiere
   `/interaction_profiles/meta/touch_controller_plus` cuando
   `XR_META_touch_controller_plus` está disponible; si el runtime rechaza esa sugerencia se avisa
   y se sigue con Oculus Touch (no aborta).
7. **Frecuencia**: se habilita `XR_FB_display_refresh_rate` si existe y se pide 72 Hz cuando el
   runtime lo ofrece; un rechazo es no fatal.
8. **Poses inválidas**: se comprueban `ORIENTATION_VALID` y `POSITION_VALID`; si fallan se envía un
   frame vacío con `begin/end` correctos en vez de dibujar con una pose basura.
9. **Proyección**: se eliminó la fórmula duplicada en el probe y se reutiliza
   `horizon_xr::math::asymmetric_projection_zero_to_one`, con reflexión Y para Vulkan. Tests
   verifican near→0, far→1, desplazamiento del centro óptico y el signo de Y.
10. **Ciclo de frame**: `xrSyncActions` se llama tras `xrBeginFrame` en todos los frames (también
    sin foco); cuando `should_render=false` o el estado no es `FOCUSED` se llama igualmente a
    `xrEndFrame` con lista de capas vacía. Los errores de `begin_frame`/`wait_frame` salen del
    bucle; los de `locate_views`/`acquire_image`/`wait_image` cierran el frame antes de continuar.
11. **Snap turn**: el giro de 30° se aplica alrededor de la posición actual de la cabeza
    (`RigState::snap_turn_about_head`), no del origen del stage; test de que la cabeza no se mueve.
12. **Fallback LOCAL**: `floor_lift` (1.6 m) se aplica en `scene_from_stage`, con test de que el
    suelo queda en y=0 y la cabeza a 1.6; STAGE usa lift 0.
13. **ABI Android**: `android_main` se exporta con ABI Rust como en `horizon-android`; el símbolo
    `ANativeActivity_onCreate` y `android_main` están presentes en `libvr_probe.so`.
14. **Shaders**: `sky` usa triángulo fullscreen y reconstruye la dirección con
    `inv_view_proj`; `cube`/`floor` usan `gl_ViewIndex`; `SceneUniforms` (304 bytes, std140) y
    `CubeVertex` (60 bytes) coinciden con offsets y layouts de los shaders. `marker.vert/frag`
    dibuja cubos de mano con `MarkerVertex` (28 bytes: posición 12 + color 16, offsets 0 y 12) y un
    buffer mapeado por slot; `build_marker_vertices` tiene test de 36 vértices por mano, colores
    por lado y centro geométrico correcto. Los 8 SPIR-V validan y coinciden byte a byte con sus
    GLSL.
15. **Manos**: se añadieron acciones Pose (`grip` izquierdo/derecho), espacios de acción,
    localización por frame sólo si la acción está activa y render de un cubo por mano tras la
    geometría de escena; si el mando no está trackeado simplemente no se dibuja. Los buffers de
    marcadores son por frame-in-flight para no pisar datos de otro slot.

## Revisión 3 — empaquetado, instalación y licencias

- Manifiesto comprobado con `aapt2 dump badging/xmltree`: `dev.vrustcraft.probe`, minSdk 32,
  targetSdk 34, `com.oculus.intent.category.VR`, `org.khronos.openxr.intent.category.IMMERSIVE_HMD`,
  permisos `OPENXR`/`OPENXR_SYSTEM`, `uses-feature` de headtracking (v1) y Vulkan, `lib_name =
  vr_probe`, `android.app.NativeActivity` lanzable, `hasCode=false`.
- `AndroidManifest` incluye los `<queries>` del broker del loader Khronos (provider authorities e
  intents de runtime/layer) copiados del manifiesto del AAR 1.1.65.
- APK 100 % nativo: `lib/arm64-v8a/libvr_probe.so` y `lib/arm64-v8a/libopenxr_loader.so`; sin
  `classes.dex`, sin Java/Kotlin, sin jars, `.hmod` ni assets de Mojang. `check_public_tree.py
  --history` pasa tras eliminar el shim Java (el validador rechaza cualquier `.java` nuevo). Loader con SHA-256
  `49a3cb45…b96d0f`, Apache-2.0, LOAD alineados a 0x4000; `libvr_probe.so` también a 16 KiB.
- `zipalign -c -P 16 4` OK; `apksigner verify` OK con esquema v3 (el script acepta v2 o v3;
  corrección: antes solo aceptaba v2 y daba falso fallo).
- `verify_apk.py` comprueba además actividad lanzable, librerías `NEEDED` (solo sistema:
  `liblog`, `libandroid`, `libdl`, `libm`, `libc`) y alineación de todos los LOAD.
- Licencias: loader Khronos en `THIRD_PARTY_NOTICES.md` y
  `packaging/vr/vendor/openxr/LICENSE`; README raíz declara el fork no oficial basado en Starling;
  no se reutilizan firma, login ni update de Starling.
- Build plana upstream verificada tras el checkout (no se rompió el flujo existente).

## Problemas residuales / limitaciones honestas

- **No ejecutado en un Quest físico**: no había dispositivo en `adb devices`; la validación es
  estática + compilación + revisión de código. Queda pendiente la lista de `DEVICE_TEST.md`.
- Sin capas de validación Vulkan/OpenXR en el dispositivo; los caminos de error de inicialización
  (antes del bucle principal) no liberan todos los handles parciales (el proceso termina al salir
  `android_main`).
- El fallback `arraySize=1` es monoscópico; en Quest se espera `arraySize=2`.
- No hay FFR (`VK_EXT_fragment_density_map` no está en `wgpu-hal`), ni MSAA, ni passthrough, ni HUD/
  quad layer en el probe. Los mandos se dibujan como cubos en la pose `grip`.
- **F2 no está completado**: el probe no renderiza Minecraft/Starling. Existen ya piezas F2:
  `crates/horizon-xr-gpu` (puente OpenXR↔wgpu con `XrFrameDriver`, `create_vr`/UNORM y
  `starling_eye_matrices`; compilado host/Android, sin probar en visor), `ViewSet::stereo` y la
  costura `VrGpuInit` + `Renderer::render_eye` en el renderer. `docs/vr/INTEGRATION.md` describe el
  estado y el pegamento que falta en `horizon-client` (arranque VR-first, UI, cámara e input).
- El APK está firmado con clave de debug generada en `target/vr/debug.keystore`; para publicar
  hay que usar una clave propia y conservarla entre actualizaciones.

## Veredicto

F1 (probe OpenXR multiview con seguimiento de cabeza y controles básicos), el núcleo VR puro y el
empaquetado APK instalable pasan la revisión triple estática. La integración del juego Starling
en VR (F2) y la UI VR (F3) quedan documentadas y planificadas, no completadas.

## Revisión adicional — feature de bloques y puente `horizon-xr-gpu` (2026-12-18)

Tres revisores en paralelo auditaron la feature de colocación/borrado de bloques del probe, el
ciclo OpenXR/Vulkan completo y el empaquetado/upstream. Fallos encontrados y corregidos:

1. **Flancos de mando perdidos en frames sin tracking**: `XrInput::read` se llamaba antes de
   `xrLocateViews`; si el frame se descartaba por tracking inválido, el flanco de gatillo/stick ya
   se había consumido sin aplicar. Ahora el input se lee después de validar foco, swapchain,
   `locate_views` y flags de pose. Además `XrInput::blur()` rearma los latches en frames sin foco
   para que una pulsación bajo el menú del sistema no dispare al volver.
2. **Plano de raycast**: el comentario decía “top face” pero se usaba `BLOCK_HALF`; ahora el rayo
   intersecta el plano del suelo `y = 0` y el bloque queda apoyado con centro en `y = BLOCK_HALF`.
3. **NaN/Inf**: `pose_to_glam` exige posición y cuaternión finitos; sticks/triggers se sanean
   (`unit_analog`, `stick_axis`) y `place_from_ray` rechaza origen/dirección/impacto no finitos.
4. **Histéresis**: `ComfortConfig::sanitize` y `SnapTurnState::snap_turn_direction` mantienen
   `release < threshold` (0.95·threshold como máximo en la función pura, `threshold-0.05` en
   config) para que un stick justo en el umbral no alterne disparo/rearme. Tests actualizados.
5. **Comprobación muerta**: eliminado `rig.position.y != 0.0` de `place_from_ray`; el límite se
   documenta como cuadrado ±6 m.
6. **Empaquetado**: `verify_apk.py` ahora valida paquete/versión exactos, `supportedDevices`,
   `<queries>` del loader, `hasCode=false`, `excludeFromRecents`, SHA-256 pineado del loader,
   que no haya otras ABIs, `TemporaryDirectory`, alineación 16 KiB de **todos** los LOAD (no solo
   del probe) y falla si falta `llvm-readelf`; `build_vr_apk.py` guarda las `.so` sin comprimir
   (`ZIP_STORED`) para que `zipalign -P 16` las alinee y exige el SHA del loader.
   Manifiesto: añadido `android:excludeFromRecents="true"`.
7. **Docs**: corregido que `Cargo.lock` ya incluye `openxr`, la ruta real del entrypoint Android
   (`crates/horizon-client/src/android_lib.rs`), el estado de `horizon-xr-gpu`, la existencia de
   cubos de mando y el README raíz renombrado a “VRustCraft (basado en Starling)”. Notices de
   `openxr`/`ash` añadidos.

Código F2 (sin probar en visor): `crates/horizon-xr-gpu` tiene **2.469 líneas** reales en `src/`
(~2.470; eran ~1.800 antes de `cbb43de`), 19 tests unitarios, `cargo check` OK en host y
`aarch64-linux-android`, `cargo fmt --check`/clippy OK: creación de `VkInstance`/`VkDevice` por
OpenXR envueltos en wgpu con `wgpu-hal`, `XrRuntime`/`XrSession`, `XrStereoSwapchain` con texturas
`wgpu` sobre `VkImage` de OpenXR (`TextureMemory::External`) y `create_vr`/`negotiate_vr_format`
UNORM no-sRGB, `XrFrameDriver::run_frame` con `EyeFrame`/`EyeTarget` por capa y
`starling_eye_matrices`. Últimos commits: `bdfae9c` (driver), `f3f4152` (lentes), `0a1711d`
(UNORM), `c1048aa` (costura VR del renderer) y `cbb43de` (endurecimiento del puente/driver:
orden de drop, vistas por capa, versión Vulkan, límite multiview real, swapchain rota y cierre de
frames en errores). La costura del renderer añade `VrGpuInit` +
`Renderer::new(..., vr: Option<VrGpuInit>)` + `Renderer::render_eye`.

### Cierre del tercer revisor (OpenXR/Vulkan)

- **`xrWaitSwapchainImage` fallido**: se llamaba `release_image()` tras el error; el wrapper de
  `openxr` hace `assert!(self.waited)` y abortaba. Ahora se cierra el frame con capas vacías y se
  sale del bucle sin liberar la imagen.
- **Poses de mando**: se exige `SpaceLocationFlags::POSITION_VALID | ORIENTATION_VALID`
  (`located_pose`) antes de usar grip/aim; una pose parcialmente inválida oculta la mano o el rayo.
- **Dependencia de render pass**: se añadió `LATE_FRAGMENT_TESTS` a las máscaras de la dependencia
  externa→subpaso junto a `EARLY_FRAGMENT_TESTS`, para ordenar también el depth test/store tardío.
- APK regenerado y verificado tras estos cambios.

## Revisión adicional — auditoría del probe (7 fixes) (2026-12-18)

Correcciones aplicadas en `crates/vr-probe/src/{app,lib}.rs`:

1. **Reset A por flanco**: `XrInput` tiene `reset_latched`; A solo recentra en el flanco de
   pulsación y `blur()` lo rearma, igual que pausa/B.
2. **Muestreo tardío**: `acquire_image` + `wait_image` y la espera del fence del slot
   (`wait_frame_slot`) ocurren antes de `xrLocateViews`, `XrInput::read`, transformaciones y
   cálculo de uniforms/marcadores; `render_frame` solo resetea el fence y sube datos/renderiza.
   Los frames descartados tras esperar la imagen la liberan con `release_image()`.
3. **Estado VISIBLE**: el único salto por estado es `!frame_state.should_render`; en `VISIBLE`
   se renderiza y se lee input (los latches siguen al día), pero solo se aplican acciones si
   `session_state == FOCUSED`. En `VISIBLE` la cámara/rig y `anim_time` quedan congelados en su
   último estado con foco mientras el frame sigue la pose de cabeza trackeada; documentado en el
   bucle.
4. **Stick izquierdo**: se reutiliza `horizon_xr::input::apply_radial_deadzone`, que reescala el
   radio y clampea la magnitud resultante a 1 (un diagonal ya no es más rápido que un cardinal).
5. **Fallback `arraySize=1`**: en monoscópico ambas `CompositionLayerProjectionView` usan la
   pose/FOV de `views[0]` y ambas subimágenes apuntan a `image_array_index(0)`, y los uniforms de
   ambos ojos se calculan con `views[0]` (mono real, sin mezclar dos proyecciones sobre la misma
   imagen).
6. **Rearmar latches**: `input.blur()` se llama al salir y al entrar en `FOCUSED`, en las
   transiciones `READY`/`STOPPING` (también antes de `session.begin`) y en frames
   `!should_render`, aunque no haya frame sin foco intermedio; evita flancos obsoletos.
7. **Ciclo de vida Android**: `android_main` sondea `app.poll_events(Some(Duration::ZERO), …)`
   (API de `android-activity` reexportada por `winit::platform::android::activity`) y detecta
   `MainEvent::Destroy`; `app::run` recibe el callback de parada, sale del bucle y destruye
   OpenXR/Vulkan ordenadamente antes de volver y soltar `app`/`platform_info`, sin dejar punteros
   de la actividad colgando. El sondeo también permite completar los callbacks de ciclo de vida
   del hilo Java.

Verificación tras los cambios: `cargo fmt -p vr-probe`, `cargo test -p vr-probe` (7 tests + doc
tests OK), `cargo clippy -p vr-probe --target aarch64-linux-android -- -D warnings` OK, `cargo
check -p vr-probe --target aarch64-linux-android` OK. APK reconstruido con
`python3 packaging/vr/build_vr_apk.py --profile quick`, `verify_apk.py` con todas las
comprobaciones OK, copiado a `releases/0.1.0-probe/` con `SHA256SUMS.txt` y README actualizados:
`2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44`, 3 494 387 bytes.
