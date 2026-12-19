# VRustCraft — prueba en Quest 3

El entorno donde se generó este árbol no tenía ningún visor conectado por `adb` (`adb devices`
vacío), así que **ninguna build se ha ejecutado en hardware**: ni el probe F1 ni el APK Starling
VR-first. La validación hecha es estática (manifest, firma, ELF, loader, `verify_apk.py`) más
compilación y tests host. Esta es la lista de comprobación para hacerlo en cuanto haya un Quest 3.

## Instalación

```sh
adb devices
# Probe F1 (paquete dev.vrustcraft.probe, 0.1.0-probe)
python3 packaging/vr/build_vr_apk.py --install
# o bien:
adb install -r target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
adb shell am start -n dev.vrustcraft.probe/android.app.NativeActivity
adb logcat -s VRustCraftProbe:V VRustCraftProbe:E AndroidRuntime:E OpenXR:V

# Starling VR-first (paquete dev.vrustcraft, 0.2.0-vr-dev, ~148,8 MB; build verificado 148 816 681 bytes)
python3 packaging/vr/build_vr_apk.py --variant starling --install
# o bien:
adb install -r target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
adb shell am start -n dev.vrustcraft/android.app.NativeActivity
adb logcat -s starling:V starling:E AndroidRuntime:E OpenXR:V
```

Nota: el APK Starling de `target/vr/` es un build debug verificado estáticamente (repackaging
provisional `4d8d24f` con T1b `e6d8220` ya commiteado y empaquetado `4a63cb3`: loader,
`prepare-kit.zip` y lanzadores nativos; build previo `7f65c4a8…c4b2b`) y **se reconstruirá otra vez
tras los cambios en curso** (T3b/confort/input); su hash y tamaño finales pueden cambiar. Si se
prueba la versión más reciente, reconstruirlo con `--variant starling`. **Ninguna build se ha
ejecutado aún en visor físico.**

## Probe F1 (`dev.vrustcraft.probe`)

- [ ] El APK instala sin errores y aparece en **Biblioteca → Orígenes desconocidos** como
      `VRustCraft VR`.
- [ ] Al abrirlo, Horizon OS entra en modo inmersivo (no en un panel 2D).
- [ ] Logcat muestra `XR runtime` y la sesión pasa a `READY`/`RUNNING` (`VISIBLE`/`FOCUSED`).
- [ ] Se ve cielo, rejilla y cubos en ambos ojos; al mover la cabeza la escena queda anclada al
      mundo (sin arrastre) y los cubos tienen paralaje distinto por ojo.
- [ ] El botón de sistema (menú de Horizon) pausa la escena sin colgarse; al volver, sigue
      renderizando.
- [ ] Salir desde el menú de sistema termina la actividad sin fallo nativo en logcat.
- [ ] Frecuencia: se solicitan 72 Hz cuando el runtime ofrece `XR_FB_display_refresh_rate`
      (si no lo ofrece o lo rechaza, se usa la frecuencia por defecto del runtime).
- [ ] Gatillo derecho: coloca un bloque en el suelo apuntado por el rayo del mando derecho
      (rejilla 0.2 m, se ve un cubo de color); mantener pulsado acelera los cubos animados.
- [ ] Gatillo izquierdo: elimina el último bloque colocado.
- [ ] A recentra el rig; B pausa/reanuda la animación de los cubos.

## Starling VR-first (`dev.vrustcraft`, T1b)

Comprobaciones a ejecutar cuando haya visor; **ninguna se ha ejecutado todavía**. La UI espacial quad
layer + láser (T3b; las primitivas quad OpenXR ya están commiteadas en `horizon-xr-gpu/src/ui_layer.rs`,
`5968efe`/`ec56744`, pero su integración en driver/UI/láser sigue pendiente), la interacción con
`horizon-vr-world` (T4b; lógica alineada en `56de8e3`) y setup/login/recursos en VR (T6) no están
terminados: HUD/título/pausa se dibujan dentro del frame por ojo y los recursos deben estar preparados
en la carpeta de juego (el jugador aporta su copia legal; no hay assets de Mojang en el APK; el APK
incluye `assets/prepare-kit.zip` y lanzadores nativos para la preparación en el teléfono, sin JVM
embebida).

- [ ] El APK instala sin errores (paquete `dev.vrustcraft`, etiqueta `VRustCraft`, `hasCode=false`, sin
      `classes.dex`; el APK lleva `prepare-kit.zip` propio y `libstarling_java.so`/`libstarling_javac.so`/`libc++_shared.so`,
      sin Java/Kotlin de Android y sin runtime Java embebido) y aparece en **Biblioteca → Orígenes desconocidos**.
- [ ] Al abrirlo, Horizon OS entra en modo inmersivo desde el primer frame; no hay panel 2D ni ventana
      oculta.
- [ ] **Boot/carga**: pantalla de boot de Starling en estéreo, con progreso del cargador de recursos;
      si faltan/fallan recursos se ve el error en estéreo y el proceso no cae.
- [ ] **Título y mundo**: tras el handoff, se ve el título/menú en ambos ojos y se puede entrar a un
      mundo; el mundo se renderiza en estéreo con la cámara relativa al jugador, sin errores de
      validación Vulkan/OpenXR en logcat (`VR: platform ready`, `VR: startup handoff ...`).
- [ ] **Seguimiento de cabeza y estéreo**: mover/girar la cabeza actualiza la vista de ambos ojos sin
      arrastre; el paralaje difiere entre ojos.
- [ ] **Input**: stick izq. mueve (WASD), stick der. gira el rig (snap 30° o smooth según `vr.json`),
      RT ataca/mina, LT/grip derecho usa/coloca, A salta, B/click del stick hace sneak (sin doble
      toggle), grip izquierdo corre, Y abre inventario, X suelta y Menu/Back alterna la pausa.
- [ ] **Pausa/back**: Back/Menu abre/cierra la pantalla de pausa; el botón de sistema de Horizon
      (Pause/Stop) pausa/suspende el mundo, guarda y suspende audio sin colgarse; al volver (Resume) se
      reanuda audio/mundo y las acciones mantenidas se sueltan.
- [ ] **Cierre/Destroy**: salir desde el menú de sistema o destruir la actividad termina sin fallo
      nativo; logcat muestra `Starling VR: activity destroyed; resources released, returning from
      android_main` (o la ruta normal `finish_activity` si se sale sin Destroy) y no quedan errores de
      swapchain/OpenXR ni cuelgues.
- [ ] **Fallback**: con `"display_mode": "flat"` o `"2d"` en `vr.json` (o si OpenXR falla al arrancar)
      se usa el camino plano de Starling; `HORIZON_VR=0`/`1` en `horizon-args.txt` (o en el entorno)
      fuerza plano/VR respectivamente.
- [ ] Registro de fps de `game/runtime/vr.rs` (`VR: N frames, X fps, ...`) y de swapchain/estado XR;
      anotar si hay caídas de frame o recreaciones de swapchain.

## Diagnóstico

- `adb shell dumpsys package dev.vrustcraft | grep -E 'category|minSdk|targetSdk|versionName'`
- `adb shell dumpsys package dev.vrustcraft.probe | grep -E 'category|minSdk|targetSdk|versionName'`
- `adb logcat -d | grep -Ei 'VRustCraftProbe|Starling VR|VR:|VrApi|OpenXR|Fatal signal|AndroidRuntime'`
- `python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk`
- `python3 packaging/vr/verify_apk.py --variant starling target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk`
- Hashes esperados de los APK de referencia: probe `2c89d572…f44` (3 494 387 bytes); Starling
  `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357` (148 816 681 bytes; build
  actual verificado estáticamente, **volátil hasta el rebuild final tras los cambios en curso**).
- Contenido esperado del APK Starling: `libhorizon_android.so`, `libopenxr_loader.so`,
  `libstarling_java.so`, `libstarling_javac.so`, `libc++_shared.so`, `assets/prepare-kit.zip`,
  `META-INF/{MANIFEST.MF,VRUSTCRA.SF,VRUSTCRA.RSA}`, `AndroidManifest.xml`, `resources.arsc`; sin
  `classes.dex` ni jars/assets de Mojang.

## Criterios de rendimiento (F2/F3, cuando el juego esté integrado)

- 72 Hz estables (sin frames perdidos) en escena estándar con render distance baja (6 chunks) y
  escala de ojo configurable; 90 Hz opcional (cambio 72↔90 Hz pendiente).
- Tabla de tiempos CPU/GPU por frame y por pase (Perfetto/RenderDoc Meta) en el repo.
- Pausa/reanudación y cambio de frecuencia sin fugas de swapchain ni errores de validación.
- Pendiente de optimización: multiview real/una espera GPU, FFR (`VK_EXT_fragment_density_map`) y
  passthrough fuera del MVP.
