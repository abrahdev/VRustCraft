# VRustCraft — prueba en Quest 3

El entorno donde se generó este árbol no tenía ningún visor conectado por `adb` (`adb devices`
vacío), así que la build no se ha podido ejecutar en hardware. Esta es la lista de comprobación para
hacerlo en cuanto haya un Quest 3:

## Instalación

```sh
adb devices
python3 packaging/vr/build_vr_apk.py --install
# o
adb install -r target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
adb shell am start -n dev.vrustcraft.probe/android.app.NativeActivity
adb logcat -s VRustCraftProbe:V VRustCraftProbe:E AndroidRuntime:E OpenXR:V
```

- [ ] El APK instala sin errores y aparece en **Biblioteca → Orígenes desconocidos**.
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

## Diagnóstico

- `adb shell dumpsys package dev.vrustcraft.probe | grep -E 'category|minSdk|targetSdk'`
- `adb logcat -d | grep -Ei 'VRustCraftProbe|VrApi|OpenXR|Fatal signal'`
- `python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk`

## Criterios de rendimiento (F2/F3, cuando el juego esté integrado)

- 72 Hz estables (sin frames perdidos) en escena estándar con render distance baja (6 chunks) y
  escala de ojo configurable; 90 Hz opcional.
- Tabla de tiempos CPU/GPU por frame y por pase (Perfetto/RenderDoc Meta) en el repo.
- Pausa/reanudación y cambio de frecuencia sin fugas de swapchain ni errores de validación.
