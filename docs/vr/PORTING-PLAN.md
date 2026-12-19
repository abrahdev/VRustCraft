# Plan de portado VR: Vivecraft y QuestCraft → VRustCraft

Fecha: 18-dic-2026 (actualizado 19-dic-2026). Rama `vr/mvp`. Base de commits: T1b `e6d8220`,
primitivas quad OpenXR `5968efe`/`ec56744`, `horizon-vr-world` `56de8e3`, empaquetado
`7b66cf6`/`4a63cb3` y repackaging provisional `4d8d24f`; al redactar hay commits/cambios en curso de
otros agentes (`c53a426`, `6c3f05c`, `e4c50f5` y árbol de trabajo) no auditados aquí. Este documento
planifica el portado; no incluye código copiado. **No hay prueba en visor físico.**
Fuentes inspeccionadas en `/tmp/opencode`: `Vivecraft_117` (`jrbudda/Vivecraft_117`, commit `b562f40`, 2022-01-08),
`Pojlib` (`QuestCraft-6.0.0`, commit `55b47b7`) y `QCXR-XR-Wrapper` (`master`, commit `5aeb178`); se verificó además
`LICENSE.md` de `VivecraftMod` (`Multiloader-26.3`, commit `64ab33e`) y el árbol/README de `QuestCraft` (`main`, commit `70a21e9`).

## (a) Licencias exactas y qué permite reutilizar

| Proyecto | Licencia comprobada | Qué permite reutilizar |
|---|---|---|
| Vivecraft (`jrbudda/Vivecraft_117` y `VivecraftMod`) | Cabeceras Java de 1.17 (`VRSettings.java`): «Licensed under the LGPL 3.0 or later (See LICENSE.md for details)»; el `LICENSE.md` de 1.17 atribuye el código Minecrift a Pete Tabram y Mark Browning 2013, declara LGPL 3.0 o posterior e incluye el texto LGPLv3; el `LICENSE.md` actual de `VivecraftMod` dice «Vivecraft itself is licenced under LGPLv3» (LGPLv3 = versión 3, coherente con «o posterior»). Componentes de terceros (JNA LGPL2.1/Apache2, NightConfig LGPLv3, LWJGL BSD-3, OpenVR, etc.) tienen su propia licencia. El código/asset de Minecraft no se incluye ni queda licenciado por Vivecraft (EULA de Mojang). | Uso, estudio, modificación y redistribución bajo LGPLv3 (versión 3 o posterior). Una traducción/copia de clases o shaders a Rust es obra derivada: el archivo derivado debe quedar **LGPL-3.0-or-later**, conservar avisos y copyright (Pete Tabram, Mark Browning, StellaArtois y colaboradores), incluir los textos LGPLv3 y GPLv3 (LGPLv3 incorpora GPLv3) y el fuente, y cumplir las condiciones de obra combinada (permitir modificación y reenlazado). La reimplementación independiente sin copiar código desde `docs/vr/VIVECRAFT-REFERENCE.md` no impone LGPL. |
| QuestCraft (`QuestCraftPlusPlus/QuestCraft`) | **Sin archivo `LICENSE`** en el repositorio; el README dice que no contiene código fuente. Solo hay README e imágenes. | Nada: sin licencia no hay permiso de copia; únicamente se puede leer la documentación y tomar comportamiento. |
| Pojlib (`QuestCraftPlusPlus/Pojlib`) | `LICENSE` = texto completo **LGPL-3.0**; README lo declara LGPLv3. Incluye componentes con otras licencias: LightThinWrapper (**PolyForm Shield**, source-available, con cláusula de retirada), OpenJDK GPLv2, LWJGL3 BSD-3, LWJGLX sin licencia conocida, pro-grade Apache-2.0, etc. | Solo las partes LGPLv3 podrían reutilizarse cumpliendo LGPLv3 (aviso, fuente, reenlazado). LightThinWrapper no es reutilizable (PolyForm Shield) y LWJGLX no tiene licencia clara. Su arquitectura Java/Android/JVM no encaja con nuestro cliente Rust. |
| QCXR-XR-Wrapper (`QuestCraftPlusPlus/QCXR-XR-Wrapper`) | `LICENSE` = texto completo **LGPL-3.0**, pero el README muestra badge/texto **GPLv3**: contradicción. | No reutilizar sin aclaración legal; en la práctica solo comportamiento. Es Unity/Android y su licencia declarada en README entra en conflicto con el archivo LICENSE. |

**Regla para VRustCraft.** Nuestro `LICENSE` es PolyForm Shield 1.0.0 + Starling Additional Terms. Combinar o derivar código LGPLv3
exige revisión legal y, como mínimo, aislar esos archivos en un módulo/crate **LGPL-3.0-or-later** con aviso en
`THIRD_PARTY_NOTICES.md`/`LICENSES/` (y registro en `LICENSES/IMPORTS`), copyright, textos completos LGPLv3/GPLv3
(`LICENSE`/`COPYING`), fuente disponible y condiciones de relinkado; no es compatible sin más con los términos actuales.
Por eso la vía preferente es portar **comportamiento** (reimplementación independiente sin copiar código, sin aviso LGPLv3)
y usar LGPL solo si finalmente se traduce código fuente, siguiendo el precedente ya existente.
En la tabla siguiente «Sí*» significa: aviso LGPL-3.0-or-later obligatorio si se copia/traduce el archivo; reimplementación
independiente = sin aviso.

**Ya portado (derivado existente):** `crates/vr-vivecraft-options` (`da4fdeb`/`2130693`, con
correcciones de paridad posteriores en `6c3f05c`; **92 tests** en la última verificación registrada)
es un derivado/portado en Rust de los ajustes de Vivecraft 1.17 (no es reimplementación independiente;
Copyright 2013 Pete Tabram, Mark Browning, StellaArtois y colaboradores). Es un crate aislado
**LGPL-3.0-or-later** con cabeceras SPDX, aviso en `THIRD_PARTY_NOTICES.md`, registro en
`LICENSES/IMPORTS`, textos completos en `crates/vr-vivecraft-options/LICENSE` (LGPLv3) y `COPYING`
(GPLv3), y fuente en `https://github.com/jrbudda/Vivecraft_117` (commit `b562f40`), asumiendo aviso,
fuente, licencia y relinkado. Los avisos de Helio/indite (puente `horizon-xr-gpu`) tienen sus textos
en `LICENSES/MIT-Helio.txt`, `LICENSES/MIT-indite.txt` y `LICENSES/Apache-2.0-indite.txt`, y su
entrada con commit en `LICENSES/IMPORTS` (`cf11946…`, `a9d4e01…`).

## (b) Piezas de Vivecraft que merece la pena portar a Rust

| Bloque | Clases/archivos Vivecraft y comportamiento a portar | Destino en VRustCraft | ¿Aviso LGPLv3? |
|---|---|---|---|
| Locomoción | `VivecraftMovementInput.java`, `VRInputAction.java` (eje analógico con deadzone, umbral digital 0.5, sprint automático con umbral 0.9, free-move Controller/HMD/Run-in-place), `VRPlayer.java` (`doPlayerMoveInRoom`, `walkUpBlocks` en pasos de 0.1, agacharse/saltar físicos), `SneakTracker.java`, `JumpTracker.java`, `CrawlTracker.java`, `ClimbTracker.java`, `SwimTracker.java`, `RowTracker.java`. Seated usa WASD en dirección de la mirada; `simulateFalling` controla la caída. | **T2 commiteado** (`e333e32`): políticas puras en `crates/horizon-xr/src/locomotion.rs` (`LocomotionConfig`, `LocomotionState`/`LocomotionStep`, `planar_move_direction`, `wants_sprint`, `plan_teleport`/`plan_flat_teleport`, `TeleportEnergy`) y `config.rs`; 61 tests en el crate. T1b (`crates/horizon-client/src/game/runtime/vr.rs`) cablea movimiento básico por las teclas del juego; queda el cableado completo de locomoción/roomscale/sprint/agacharse en `Game`. | Sí* |
| Snap/smooth turn | `MCVR.java` (`processBindings`: `worldRotationIncrement == 0` ⇒ giro suave continuo proporcional al eje; si no, snap al cruzar umbral y sumar/restar el incremento; `% 360`; acciones izquierda/derecha; `walkabout`/free rotate), `VRPlayer.java` (`rotateOriginAround`, `preTick`/`postTick`), `VRSettings.java` (`WORLD_ROTATION_INCREMENT`: 10/36/45/90/180° y 0 = smooth). El giro debe pivotar sobre la cabeza, no sobre el origen del stage. | Implementado en `crates/horizon-xr/src/comfort.rs` (`SnapTurnState::snap_turn_direction`, `vignette_intensity`), `math.rs` (`StageWorld`, `smooth_turn`, `snap_turn`), `config.rs` y tests; T1b lo aplica en el rig (`vr/camera.rs`, `VrRig::apply_input`/`turn`) alrededor de la cabeza. | Sí* |
| Viñeta / reducción FOV | `VRSettings.java` (`useFOVReduction`, `fovReductionMin=0.25`, `fovReductionOffset`), `VRShaders.java` y `fovreduction.fsh` (máscara circular con `smoothstep` y radio/offset por ojo; combinada con overlays de daño/frío/agua/portal/calabaza). Enfoque de confort: oscurecer periferia durante locomoción/giro artificial, no máscara fija. | Funciones puras y config en `crates/horizon-xr/src/comfort.rs`/`config.rs` (`vignette_intensity`, `fov_reduction*`, `ComfortConfig`); el pase WGSL por ojo en `crates/horizon-client-render/src/gfx/` y su cableado en `game/runtime/vr.rs` están pendientes. El renderer ya desactiva post-procesos globales en VR. | Sí* (shader/clase); WGSL propio = no |
| Teletransporte | `TeleportTracker.java` y `VRMovementStyle.java`: arco balístico de hasta 50 pasos con gravedad, colisión contra bloques/líquidos, validación del destino (suelo, agua, escaleras/enredaderas, AABB libre con holgura 0.125 + soul sand/honey), energía 0..100 que cuesta `distancia*4`, agotamiento `distancia/16*1.2`, `teleportOnRelease`/estilos (Arc/Minimal/Beam/Tunnel/Grapple), bloqueo de movimiento horizontal mientras se apunta, `simulateFalling` y límites de supervivencia; en multijugador sin soporte usa `/tp`. | **T2 commiteado**: `crates/horizon-xr/src/locomotion.rs` implementa `plan_teleport` (arco con gravedad y callback de colisión), `plan_flat_teleport`, `validate_teleport_destination`, `TeleportHit`/`TeleportDestination`/`TeleportError`, `TeleportEnergy`, `teleport_energy_cost`/`teleport_exhaustion` y estilos base; `ComfortConfig::teleport_plan` elige arco o plano según `simulate_falling`. `comfort::teleport_arc` sigue siendo la parábola pura. Queda cablear colisión/destino/energía/movimiento en `game/runtime/vr.rs` y las rutas de `game/`. | Sí* |
| Pose de cámara y roomscale | `VRPlayer.java` (`preTick`/`postTick`/`preRender`: `roomOrigin`, `worldScale` 0.1..20, `worldRotation`, interpolación pre/post, `snapRoomOriginToPlayerEntity`, `rotDiff_Degrees`, estimación de torso), `VRData.java` (`room_to_world_pos`, `world_to_room_pos`, `getHeadPivot` con offset local `(0,-0.1,0.1)`, `getBodyYaw`, poses HMD/ojos/manos/mandos), `VRCamera.java` (cámara desde la pose del ojo, up/left), `QuaternionHelper.java`, `VRRenderer.java` (render estéreo y proyección por ojo). Roomscale mueve al jugador con colisión AABB; agacharse/arrastrarse/saltar modifican altura y pose. | `crates/horizon-xr/src/math.rs` (`Pose`, `StageWorld`, `head_pose_in_world`, `look_yaw_pitch`, `asymmetric_projection`); `horizon-xr-gpu/src/driver.rs` (`EyeFrame`/`focused`, `run_frame_multi`); renderer con `Renderer::new_vr`/`render_eye_to_view` y `window: Option`. T1b en `crates/horizon-client/src/vr/camera.rs` y `game/runtime/vr.rs`: cámara f64 (`place_head_at`/`eye_view`) relativa a `Frame.camera`, FOV de culling conservador y `frame.depth_far`; queda roomscale/torso/agacharse físico completo. | Sí* |
| Mapeo de mandos | `MCVR.java`/`MCOpenVR.java`/`VRInputAction.java` (acciones global/in-game/GUI, booleanas y `Vector1`/`Vector2`, `consumeClick`, ejes usados con tracking y fallback, prioridad por mano, `HandedKeyBinding.java`, reverse hands, acciones por contexto), `VRInputActionSet.java`, `HapticScheduler.java`. En OpenXR hay que sustituir OpenVR/SteamVR por perfiles Touch/Touch Plus y action sets propios; conservar semántica de flancos y deadzone. | `crates/horizon-xr/src/input.rs`/`config.rs` (T2: acciones, flancos, `ActionBindings`, `resolve_input`, poses/ejes aim/grip); adaptador `crates/horizon-client/src/vr/actions.rs` con action set OpenXR Touch/Touch Plus; `vr/input.rs` (`VrControlState`, sneak con dueño único) y emisión de teclas/ratón sintéticos en `game/runtime/vr.rs` con `InputOrigin::Agent`. Hotbar/radial/teclado virtual quedan pendientes. | Sí* |
| Raycast / interacción | `InteractTracker.java` (mano a ≤0.1 m de bloque/entidad clicable ⇒ activa `VR Interact`, contorno y háptico 250; cubo con líquido; ignora pantallas/armas), `SwingTracker.java` (`miningPoint`, alcance 1.2 herramientas / 1.9 espada y tridente, velocidad umbral 3.0, historial 0.33 s), `BowTracker.java` (arco a dos manos), `MCVR.java` (`getAimVector`/aim source/rotation), `VRPlayer.java` (override de look para clic derecho). Nuestro MVP debe priorizar rayo aim para bloque/entidad y luego swing roomscale. | **T4 lógica commiteada** (`7c04891`): `crates/horizon-vr-world` (`raycast` DDA voxel, selección aim/mano/cabeza con cooldown, `interaction` máquina `Idle/Placing/Breaking/Using` con histéresis/AABB f64/validación de colocación, `hands` IK de dos huesos y agarre), **29 tests**. **Pendiente T4b**: consumirla en `horizon-client`/`game/runtime/vr.rs` llamando a `use_hand`, `attack` y `break_block` sin duplicar reglas vanilla; contorno/manos en `horizon-client-render/src/gfx/`. T1b ya emite attack/use básicos por input, sin raycast de mundo. | Sí* |
| UI / HUD | `GuiHandler.java` (`getTexCoordsForCursor`: intersección rayo-plano de pantalla, suavizado de cursor 0.7/0.3, clics izq./der./med./Shift/Ctrl/Alt/scroll simulados con `InputSimulator`; `guiPos_room`/`guiRotation_room`, `hudPos_room`/`hudRotation_room`), `RadialHandler.java` (menú radial), `KeyboardHandler.java`+`GuiKeyboard.java`+`PhysicalKeyboard.java` (teclado virtual físico/puntero), `VRHotkeys.java`, `VRWidgetHelper.java`, `VRSettings.java` (`hudScale`, `hudDistance=1.25`, `hudPitch/YawOffset`, `hudOpacity`, `hudOcclusion`, `vrTouchHotbar`). Pantallas fijadas delante del usuario o ancladas a bloque; HUD en mano/muñeca/cabeza según modo; puntero láser sobre quad. | **T3 lógica pura commiteada** (`7c04891`): `crates/horizon-vr-ui` (`panel`, `laser`, `quad_layer`), **36 tests** de base; ampliaciones de teclado radial/pointer en `c53a426` y cambios sin commit. **Primitivas quad OpenXR commiteadas** en `crates/horizon-xr-gpu/src/ui_layer.rs` (`5968efe`/`ec56744`). **Pendiente T3b**: integrar esas primitivas en el driver, renderizar las pantallas existentes (`HudRenderer`/`Screen`) a textura y sintetizar `CursorMoved`/`MouseInput`/teclas por las rutas internas (`InputOrigin::Agent`), sin duplicar lógica de UI. T1b (commiteado en `e6d8220`) ya dibuja boot/título/HUD/pausa en el frame por ojo. | Sí* (UI/teclado); pantallas propias existentes = no |
| Calibración de altura / origen | `AutoCalibration.java` (altura de referencia 1.52 m; `calibrateManual` = media de `hmdPivotHistory` 0.5 s; `getPlayerHeight`; en seated devuelve 1.52), `VRSettings.java` (`manualCalibration`, `RESET_ORIGIN`, `allowStandingOriginOffset`), `MCVR.java` (`hmdPivotHistory`), `SneakTracker`/`JumpTracker`/`CrawlTracker` (umbrales respecto a altura calibrada), `GuiMainVRSettings.java` (botón Reset Origin). | `crates/horizon-xr/src/comfort.rs`/`config.rs` (`calibrate_floor`, `calibrated_eye_height`, `ComfortConfig::reset_origin`, `floor_height_offset`/`seated_floor_height_offset` separados, modo Standing/Seated, tests). En `horizon-xr-gpu/driver.rs`: `STAGE` con fallback `LOCAL`; queda cablear Reset Origin/altura de ojos y umbrales de sneak/jump/crawl en `game/runtime/vr.rs` y exponer el botón en UI. | Sí* |
| Otros (fases posteriores) | `VehicleTracker.java` (rotación con vehículo), `EatingTracker.java`, `CameraTracker.java`, `BackpackTracker.java` (hotbar a la espalda), `TelescopeTracker.java`, `PlayerModelController.java`/`VRPlayerRenderer.java`/`VRPlayerModel*.java` (cuerpo/manos remotos), `ServerVivePlayer.java`/`NetworkHelper.java`/`VRData.java` (world scale del servidor, límites de teletransporte, posiciones VR). | `crates/horizon-client/src/vr/trackers/` o módulos de `game`; red/protocolo VR más adelante en `crates/horizon-client/src/game/network` y `crates/horizon-protocol`; no bloquea el MVP. | Sí* |

## (c) QuestCraft: qué se puede reutilizar y qué solo es comportamiento

- **No reutilizable:** el repo principal (sin LICENSE); LightThinWrapper (PolyForm Shield) y cualquier artefacto suyo; el wrapper Unity y
  Pojlib como código (pila Java/Unity/Android-JVM, licencia LGPL/GPL contradictoria y componentes sin licencia como LWJGLX); APKs, jars,
  assets de Minecraft, claves, cuentas o flujos de distribución. Tampoco se copian textos/tablas del README sin atribución.
- **Reutilizable solo cumpliendo LGPLv3:** piezas Java de Pojlib que no dependan de LTW ni de LWJGLX, si algún día se necesitara su
  lógica; en la práctica no aportan nada a un cliente Rust nativo y no se usarán. Cualquier copia desde Pojlib exigiría el mismo aviso
  LGPLv3 y fuente que Vivecraft.
- **Solo como comportamiento (recomendado):** mapeo por defecto de mandos del README (stick izq. mover/click esprintar, stick der.
  girar/click agacharse, gatillo izq. usar/colocar, gatillo der. romper/agarrar, grips hotbar, X inventario, Y teletransporte, A radial,
  B saltar, Menú pausa); arranque VR-first sin lanzador 2D ni actividad oculta; sesión OpenXR única en el juego; UI espacial con puntero
  y teclado virtual; ajustes de rendimiento por defecto (resolución de ojo 80 %, distancia 4–6); modo seated con reparación de config; y
  la lección de que el fork de Vivecraft con OpenXR es la referencia útil para Quest, no el wrapper. Todos esos comportamientos se
  implementan con nuestras APIs puras (`horizon-xr`, `horizon-vr-ui`, `horizon-vr-world`), `horizon-xr-gpu` y las pantallas ya
  existentes, sin copiar código de QuestCraft.

## (d) Orden de implementación y criterios de aceptación

1. **T1 — Conectar el driver XR con `Game` (F2).** **Implementado**: T1a commiteado (`8d039ac`, `2bfd90b`, entre otros) y T1b
   commiteado en `e6d8220` (dos rondas de revisión corregidas): `crates/horizon-client/src/vr/` y
   `crates/horizon-client/src/game/runtime/vr.rs` usan `XrFrameDriver::run_frame_multi`, construyen `View` por ojo con
   `horizon_xr::math`/`vr/camera.rs` y dibujan un `Frame` por frame XR a ambos ojos con `Renderer::new_vr`/`render_eye_to_view` (doble
   pasada D2 por capa); carga de recursos sin winit con boot/progreso/error en estéreo, handoff a `Game` real (`window=None`,
   `windowless_vr`), input por `InputOrigin::Agent`, pausa/back, ciclo de vida Android (Pause/Resume/Stop/Destroy) y `display_mode`
   flat/fallback. Tests `vr::` = 11 en la última verificación; host/Android check OK; hay cambios posteriores en curso sin commit
   (no auditados aquí). El APK Starling `0.2.0-vr-dev` verificado
   (`target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`, 148 816 681 bytes, SHA-256
   `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`, `hasCode=false`) incluye
   `libhorizon_android.so`, `libopenxr_loader.so`, `assets/prepare-kit.zip` (fuentes/clases propias de exportadores
   Horizon/Starling), `libstarling_java.so`, `libstarling_javac.so`, `libc++_shared.so` y `META-INF` del firmante; sin
   `classes.dex`, sin Java/Kotlin de Android, sin JVM embebida y sin jars/assets de Mojang; **se reconstruirá otra vez tras los
   cambios en curso**. **Pendiente**: prueba en Quest, multiview real/una espera GPU y 72↔90 Hz.
   *Aceptación:* compila host y `aarch64-linux-android`; tests puros de pose/proyección/signo de pitch; en Quest (documentado en
   `DEVICE_TEST.md`) primer frame VR, seguimiento de cabeza estéreo a 72 Hz, sin fugas de swapchain ni errores de validación al pausar/salir.
2. **T2 — Locomoción, giro, teletransporte, confort y calibración.** **Lógica commiteada** (`e333e32`, 61 tests): `crates/horizon-xr/src/locomotion.rs`, `comfort.rs`, `config.rs`, `input.rs` y `math.rs` cubren locomoción/sprint, teletransporte con gravedad o plano/energía/destino, viñeta/reducción FOV, walk-in-place, modos Standing/Seated con offsets separados y calibración. T1b cablea rig de cámara, giro snap/smooth y movimiento básico por teclas; queda el cableado completo en `game/runtime/vr.rs`/`game` (roomscale, `simulateFalling`, teleport, viñeta, Reset Origin).
   *Aceptación:* tests unitarios de histéresis snap, smooth, viñeta, arco (impacto, suelo, líquido, escalera, energía) y calibración;
   en visor: mover/strafe, snap 30° sin desplazar la cabeza, smooth configurable, teletransporte válido y rechazado, viñeta solo cuando
   corresponde, Reset Origin deja la altura guardada en `vr.json` y reiniciar la conserva.
3. **T3 — Mapeo completo de entrada, UI/HUD y puntero láser.** **Lógica pura commiteada** (`7c04891`): `crates/horizon-vr-ui`
   (`panel`, `laser`, `quad_layer`, 36 tests de base) y ampliaciones de `horizon-xr/src/{input,config}.rs`; después hay
   ampliaciones de teclado radial/pointer en `c53a426` y cambios sin commit. **Primitivas quad OpenXR commiteadas** en
   `crates/horizon-xr-gpu/src/ui_layer.rs` (`5968efe`/`ec56744`). **Pendiente T3b**: integrar esas primitivas en el driver y
   renderizar las pantallas/HUD existentes en el quad; el rayo del mando intersecta el plano del quad y sintetiza eventos por
   las rutas internas ya usadas por `horizon-ctl`/`Agent`. Incluir inventario, pausa, hotbar y menú radial/teclado virtual como
   mínimo; defaults en `vr.json` sin hardcodear. Hasta entonces T1b (commiteado en `e6d8220`) dibuja boot/título/HUD/pausa dentro
   del frame por ojo. Hay cambios en curso sin commit, no verificados ni probados en visor.
   *Aceptación:* tests de mapeo/flancos/rayo-plano y cursor; en visor se navegan menús y se hace clic en inventario, el puntero coincide
   con el láser, pausa/inventario bloquean acciones de mundo, no se duplica lógica de `Screen`/`HudRenderer` y los eventos se ven en pruebas.
4. **T4 — Interacción de mundo y trackers básicos.** **Lógica pura commiteada** (`7c04891`): `crates/horizon-vr-world` (`raycast`,
   `interaction`, `hands`, 29 tests de base; alcances/reglas alineados en `56de8e3`). **Pendiente T4b**: consumirla en `vr/`/`game`
   reutilizando `use_hand`, `attack` y `break_block`; después añadir interacción contextual con contorno y háptico, y
   agacharse/saltar/minado por movimiento roomscale. Dejar vehículos,
   arco a dos manos, cuerpo remoto y protocolo de servidor para una fase posterior.
   *Aceptación:* tests de selección/alcance y de umbrales de altura; en mundo single-player y LAN/servidor se coloca/usa/rompe bloque y se
   interactúa con entidad respetando el alcance vanilla, sin caminos duplicados; `cargo test -p horizon-xr` y la prueba en visor quedan
   documentadas en el PR.
5. **T6 — Setup/login/recursos en VR.** Pendiente: importación de la copia legal de Minecraft, inicio de sesión y descarga de recursos
   dentro del visor sobre NativeActivity sin dex (sin ventana 2D ni actividad oculta). El APK Starling ya empaqueta
   `assets/prepare-kit.zip` (fuentes/clases propias de exportadores) y los lanzadores nativos `libstarling_java.so`/
   `libstarling_javac.so` + `libc++_shared.so` para arrancar el JDK 25 descargado al preparar (sin JVM embebida). No bloquea
   T3b/T4b, pero es necesario para una experiencia VR-first completa en Quest.
