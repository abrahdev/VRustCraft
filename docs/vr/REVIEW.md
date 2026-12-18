# Revisión triple — VRustCraft F1 + núcleo VR

Fecha: 2026-12-18. Base: Starling `1541394` + rama `vr/mvp`.

## Revisión 1 — automática y compilación

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check -p horizon-xr -p vr-probe` | OK |
| `cargo test -p horizon-xr` | 24 tests OK |
| `cargo test -p vr-probe` (host) | 5 tests OK |
| `cargo clippy -p horizon-xr --all-targets -- -D warnings` | OK |
| `cargo clippy -p vr-probe --target aarch64-linux-android -- -D warnings` | OK |
| `cargo check -p horizon-xr --target aarch64-linux-android` | OK |
| `cargo check -p vr-probe --target aarch64-linux-android` | OK |
| `spirv-val --target-env vulkan1.1` para los 8 `.spv` | OK |
| Recompilar los 8 `.glsl` con `glslc --target-env=vulkan1.1` y comparar SHA-256 con los `.spv` versionados | 8/8 idénticos |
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
- No hay FFR (`VK_EXT_fragment_density_map` no está en `wgpu-hal`), ni MSAA, ni manos, ni
  passthrough. No hay HUD/quad layer en el probe.
- **F2 no está implementado**: el probe no renderiza Minecraft/Starling. `docs/vr/INTEGRATION.md`
  contiene el plan verificado para inyectar wgpu en OpenXR, el arranque VR-first y los cambios
  exactos del renderer.
- El APK está firmado con clave de debug generada en `target/vr/debug.keystore`; para publicar
  hay que usar una clave propia y conservarla entre actualizaciones.

## Veredicto

F1 (probe OpenXR multiview con seguimiento de cabeza y controles básicos), el núcleo VR puro y el
empaquetado APK instalable pasan la revisión triple estática. La integración del juego Starling
en VR (F2) y la UI VR (F3) quedan documentadas y planificadas, no completadas.
