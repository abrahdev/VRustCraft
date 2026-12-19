# Revisión triple — VRustCraft F1 + núcleo VR

Fecha: 2026-12-18. Base: Starling `1541394` + rama `vr/mvp`.
Nota: las cifras y estados de las rondas anteriores a la del 2026-12-19 son históricos de su fecha
(por ejemplo, 24 tests de `horizon-xr`, 19 de `horizon-xr-gpu`, 33/26 de UI/mundo o el keystore debug
generado en `target/vr/`). El estado y las cifras vigentes están en la última ronda y en la sección
«Auditoría ampliada».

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
- APK 100 % nativo (probe): `lib/arm64-v8a/libvr_probe.so` y `lib/arm64-v8a/libopenxr_loader.so`; sin
  `classes.dex`, sin Java/Kotlin de Android, sin jars, `.hmod` ni assets de Mojang. (El APK Starling
  VR-first posterior sí añade `prepare-kit.zip` propio y lanzadores nativos, sin dex ni JVM embebida;
  ver «Auditoría ampliada».) `check_public_tree.py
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
- **F2 no está completado** (estado al 2026-12-18; ver la ronda 2026-12-19 para T1b y el APK Starling):
  el probe no renderiza Minecraft/Starling. Existen ya piezas F2:
  `crates/horizon-xr-gpu` (puente OpenXR↔wgpu con `XrFrameDriver`, `create_vr`/UNORM y
  `starling_eye_matrices`; compilado host/Android, sin probar en visor), `ViewSet::stereo` y la
  costura `VrGpuInit` + `Renderer::render_eye`/`render_eye_to_view` en el renderer.
  `docs/vr/INTEGRATION.md` describe el estado y lo que falta en `horizon-client`.
- El APK estaba firmado con una clave de debug generada en `target/vr/debug.keystore` (histórico de
  esta ronda); desde `15be3a3` se usa el keystore público versionado
  `packaging/vr/vrustcraft-debug.keystore` y `verify_apk.py` fija su certificado debug
  (`--signer-sha256` permite otra clave). Para publicar hay que usar una clave propia y conservarla
  entre actualizaciones.

## Veredicto

F1 (probe OpenXR multiview con seguimiento de cabeza y controles básicos), el núcleo VR puro y el
empaquetado APK instalable pasan la revisión triple estática. La integración del juego Starling
en VR (F2) y la UI VR (F3) quedan documentadas y planificadas, no completadas. (Veredicto al
2026-12-18; ver la ronda 2026-12-19 para el estado de T1b, Starling y licencias.)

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

Código F2 (sin probar en visor; cifra histórica de esta ronda, tras `2bfd90b` y T1b son 22 tests):
`crates/horizon-xr-gpu` tiene **2.469 líneas** reales en `src/`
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

## Ronda de revisión 2026-12-19 — T1–T4, empaquetado, licencias y T1b

### Estado verificado y commits

- `da4fdeb` / `2130693`: `crates/vr-vivecraft-options` (92 tests, LGPL-3.0-or-later con textos
  canónicos LGPLv3/GPLv3, atribución Pete Tabram/Mark Browning/StellaArtois, paridad de overrides,
  perfiles, codec y serialización NaN/Infinity; derivado/portado, no clean-room) + avisos Helio/indite
  con textos MIT/Apache en `LICENSES/` y `LICENSES/IMPORTS` + bundle de licencias del probe.
- `ebffc0a`: 86 documentos de referencia en `docs/vr/references/` (≈ 1,3 MB; incluye `LICENSE-1.17`,
  LGPL/GPL canónicos, comentarios de issue/PR, release 4.0.0 y licencias Pojlib/QCXR) + `AGENT-BRIEF.md`.
- `15be3a3`: keystore debug público versionado `packaging/vr/vrustcraft-debug.keystore`,
  `verify_apk.py` con `--signer-sha256` estricto, duplicados ZIP/CRC/allowlist exacta.
- `e333e32`: `horizon-xr` T2 (61 tests; locomoción, teletransporte, FOV, walk-in-place,
  Standing/Seated, bindings).
- `7c04891`: `horizon-vr-ui` (36 tests) y `horizon-vr-world` (29 tests), con 7 fallos corregidos
  por revisión y re-revisados.
- `2bfd90b`: endurecimiento de `horizon-xr-gpu` (22 tests) — raw wait con `TIMEOUT_EXPIRED`,
  versión Vulkan ≥1.3, `MULTIVIEW` opcional, swapchain rota/reemplazo, `create_vr` unsafe con
  validación real de formato/límites, Drop con espera GPU, `run_frame_with_hook` (VISIBLE
  renderiza con `focused=false`, huecos sin hook).
- `57927f3`: probe F1 (9 tests) con sondeo Android durante esperas, raw wait/release,
  `session.end()`, latches por epoch de pausa/resume, cortocircuito tras Destroy.
- `8d039ac`: renderer VR — `new_vr`, `window: Option`, `render_eye_to_view` por capa, formatos
  `Bgra8Unorm`/`Rgba8Unorm`, readback/screenshot por vista de capa con abandono en error, poll
  único; tests `vr_eye_tests` (1 GPU `#[ignore="daily"]` con fila en `ignored-tests`).
- `7b66cf6` + `4a63cb3`: `--variant starling` en build/verify y empaquetado de `assets/prepare-kit.zip`
  (fuentes/clases propias de exportadores Horizon/Starling) y lanzadores nativos
  `libstarling_java.so`/`libstarling_javac.so` + `libc++_shared.so`. APK VR-first de Starling actual:
  `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (148 816 681 bytes, SHA-256
  `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`, `dev.vrustcraft`, `hasCode=false`,
  `libhorizon_android.so`, `libopenxr_loader.so`, `assets/prepare-kit.zip`, `libstarling_java.so`,
  `libstarling_javac.so`, `libc++_shared.so` y `META-INF` del firmante; sin `classes.dex`, sin Java/Kotlin
  de Android ni JVM embebida, sin jars/assets de Mojang); verificado estáticamente con `verify_apk.py
  --variant starling`; se reconstruirá otra vez tras los cambios en curso y no se ha probado en visor
  físico. El APK del probe sigue pasando sin cambios.

### Verificación independiente ejecutada (host)

- `cargo fmt --check` de `horizon-xr`, `horizon-vr-ui`, `horizon-vr-world`,
  `vr-vivecraft-options`: OK; T1b también queda formateado (`cargo fmt --check` OK).
- Tests puros/probe: 61 (`horizon-xr`) + 36 (`horizon-vr-ui`) + 29 (`horizon-vr-world`) +
  92 (`vr-vivecraft-options`) + 9 (`vr-probe`) = 227 tests OK, 0 fallos; `horizon-xr-gpu` **22
  tests** OK.
- Clippy `-D warnings --all-targets` de los cuatro crates puros: OK.
- T1b compila host (`cargo check -p horizon-client --profile quick`) y Android
  (`cargo ndk -t arm64-v8a --platform 32 check --profile quick -p horizon-android`); tests `vr::` =
  **11** OK. Tests del renderer `gfx::vr_eye_tests`: 2 normales OK + 1 GPU `#[ignore = "daily"]`
  con fila en `tools/ci/ignored-tests/daily-horizon-client-render.txt`. **No probado en visor físico**
  (sin Quest conectada).
- Las cifras intermedias de esta misma ronda (`vr::` 6 tests, «corrigiéndose») eran una foto previa a
  cerrar las dos revisiones de T1b; quedan como históricas. Las cifras vigentes son las de arriba.

### Empaquetado, keystore y licencias

- Keystore real: `packaging/vr/vrustcraft-debug.keystore` (clave **debug pública** versionada, alias
  `vrustcraft`, contraseña `android`; no usar para release). `build_vr_apk.py` lo exige (no ejecuta
  `keytool` ni genera `target/vr/debug.keystore`) y `verify_apk.py` fija el SHA-256 de su certificado
  (`--signer-sha256 HEX` permite comprobar otra clave). Verificación estricta: sin duplicados ZIP,
  CRC, allowlist exacta de `META-INF`, loader y LOAD alineados.
- APK probe F1: release `0.1.0-probe` sin cambios (`2c89d572…f44`, 3 494 387 bytes), verificado.
- APK Starling VR-first: `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`, 148 816 681 bytes,
  SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`, paquete
  `dev.vrustcraft`, `minSdk 32`/`targetSdk 34`, `hasCode=false` (sin `classes.dex`),
  `libhorizon_android.so`, `libopenxr_loader.so`, `assets/prepare-kit.zip` (fuentes/clases propias de
  exportadores Horizon/Starling), `libstarling_java.so`, `libstarling_javac.so`, `libc++_shared.so` y
  `META-INF` del firmante; sin Java/Kotlin de Android, sin JVM embebida y sin jars/assets de Mojang;
  verificado estáticamente con `verify_apk.py --variant starling`. Es el repackaging provisional de
  `4d8d24f` (build previo `7f65c4a8…c4b2b`), anterior al rebuild final con los cambios en curso;
  **se reconstruirá otra vez tras ellos** y **no se ha probado en visor físico**.
- Licencias: `vr-vivecraft-options` es derivado/portado LGPL-3.0-or-later aislado (no clean-room) con
  textos LGPLv3/GPLv3, aviso en `THIRD_PARTY_NOTICES.md` y registro en `LICENSES/IMPORTS`; los avisos
  Helio/indite tienen textos en `LICENSES/` (`MIT-Helio.txt`, `MIT-indite.txt`,
  `Apache-2.0-indite.txt`) y commits en `LICENSES/IMPORTS` (`cf11946…`, `a9d4e01…`).

### T1b final y pendientes

- T1b (commiteado en `e6d8220`; base de esta ronda `ec56744`; hay cambios posteriores en curso sin
  commit en el árbol de trabajo) implementa: preámbulo Android común
  (`android::process_preamble`/`game_preamble`/`finish_process`/`finish_activity`/`activity_destroyed`),
  entrada VR en `vr/android.rs` + `android_lib.rs`/`entry.rs`, `VrPlatformState` en `vr/runtime.rs`
  (orden de drop, `recreate_swapchain`, Touch Plus habilitada), `Renderer::new_vr` real con el pack
  cargado (`build_vr_renderer`), carga de recursos sin winit mostrando boot/progreso/error en estéreo,
  `start_game` real con `window=None`/`windowless_vr`, `Game::idle` dentro de
  `XrFrameDriver::run_frame_multi`, un `Frame` por frame XR dibujado a ambos ojos con
  `render_eye_to_view`, cámara f64 (`place_head_at`/`eye_view`) relativa a `Frame.camera`, FOV de
  culling conservador sin contaminar `Frame.fov_degrees`, `frame.depth_far`, input VR por el pipeline
  interno de `Game`/`InputOrigin::Agent`, sneak con dueño único, pausa/back, `pending_save` en
  estéreo, hooks de cierre (`narrator::stop`/`write_report`/`native_client_stopped`/
  `native_game_shutting_down`), `display_mode` flat/fallback y `HORIZON_VR` leído de
  `horizon-args.txt`.
- Las dos revisiones de T1b detectaron y dejaron corregidos: input Shift/Ctrl cancelado, pipeline de
  pantallas/título omitido, doble toggle de sneak, `VR_FRAME` sin limpiar en error, frames en
  `pending_save` sin dibujar, skinning GPU roto en ojo derecho, hooks de cierre ausentes, handoff de
  carga incompleto, duplicación de `run_frame_multi`, cierre/diagnóstico en Destroy, Touch Plus sin
  habilitar, drenaje de Pause/Resume/Stop, `display_mode`/fallback, FOV/profundidad coherentes con XR,
  `HORIZON_VR` en `horizon-args.txt` y binding de Back/Oculus.
- Pendiente de fases posteriores: integración de UI espacial quad layer + láser (T3b; las primitivas
  quad OpenXR ya están commiteadas en `horizon-xr-gpu/src/ui_layer.rs`, `5968efe`/`ec56744`, pero la
  integración de driver/UI/láser sigue pendiente), interacción de mundo con `horizon-vr-world` (T4b;
  lógica alineada en `56de8e3`), setup/login/descarga de recursos en VR sobre NativeActivity sin dex
  (T6; el APK ya incluye `prepare-kit.zip` y lanzadores nativos, sin JVM embebida), rendimiento estéreo
  (multiview real/una espera GPU, FFR), 72↔90 Hz, cableado completo de locomoción/confort, pruebas en
  Quest 3 (**no hay prueba en visor físico**), `FOVEATION`/passthrough y limpieza de crates no usados.

## Auditoría ampliada (17 revisores + seguridad/legal/empaquetado) — 2026-12-19

- **Revisiones entregadas:** auditoría ampliada con 17 revisores sobre paridad de comportamiento
  Vivecraft/QuestCraft, seguridad, legal/licencias y empaquetado, más una revisión específica de
  seguridad/legal/empaquetado. Al redactar, HEAD ya avanzó tras `ec56744` con commits de otros
  agentes (`c53a426`, `6c3f05c`, `4d8d24f`, `e4c50f5`, entre otros) y cambios sin commit. Detectó
  errores y desactualizaciones: `CONTRIBUTING.md` decía «Starling
  is MIT» y prohibía genéricamente LGPL cuando el fork es PolyForm Shield 1.0.0 + Starling Additional
  Terms y ya existe `crates/vr-vivecraft-options` como derivado LGPL-3.0-or-later aislado; hashes,
  tamaño y contenido obsoletos del APK Starling; enlaces rotos a `roadmap/starling.md` en `README.md`;
  ausencia de commits de importación de Helio/indite en `LICENSES/IMPORTS`; y notas de estado que
  situaban T1b sin commit o la capa quad sin primitivas. Esta pasada de documentación/legal corrige
  esos puntos (licencias reconciliadas, APK actual descrito con `prepare-kit.zip` y lanzadores nativos,
  enlaces y commits actualizados, sin tocar `LICENSE` ni código).
- **Correcciones en marcha (no dadas por cerradas):** hay cambios de otros agentes en el árbol de
  trabajo y commits recientes (`c53a426`, `6c3f05c` y otros en curso) sobre integración T3b/confort/
  input y paridad Vivecraft. No se afirma que esos cambios estén completos, revisados ni probados en
  visor; comprobar `git status`/`git log`, tests y revisión antes de darlos por buenos.
- **APK Starling verificado estáticamente:** `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`,
  148 816 681 bytes, SHA-256 `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`,
  `dev.vrustcraft`, `minSdk 32`/`targetSdk 34`, `hasCode=false`. Contiene
  `lib/arm64-v8a/{libhorizon_android.so,libopenxr_loader.so,libstarling_java.so,libstarling_javac.so,libc++_shared.so}`,
  `assets/prepare-kit.zip` (fuentes/clases propias de exportadores Horizon/Starling), `META-INF`
  del firmante (`MANIFEST.MF`, `VRUSTCRA.SF`, `VRUSTCRA.RSA`), `AndroidManifest.xml` y
  `resources.arsc`; sin `classes.dex`, sin Java/Kotlin de Android ni runtime Java embebido, y sin
  jars/assets de Mojang. Es el repackaging provisional de `4d8d24f` (el build previo
  `7f65c4a8b3ced7a756d9e0fdb59453497d5142b0df78ec181b496bc7377c4b2b` tenía el mismo tamaño);
  **se reconstruirá otra vez tras los cambios en curso**: hash y tamaño son volátiles hasta el
  rebuild final.
- **Pendientes clave:** integración de driver/UI/láser quad (T3b; primitivas commiteadas en
  `5968efe`/`ec56744`), consumo de `horizon-vr-world` (T4b; alineado en `56de8e3`), setup/login/
  recursos en VR (T6; kit y lanzadores ya empaquetados), rendimiento (multiview real/una espera
  GPU/FFR/72↔90 Hz), cableado completo de locomoción/confort, revisión final de los cambios en curso
  y **prueba en visor físico: no hay ninguna todavía** (ver `DEVICE_TEST.md`).
