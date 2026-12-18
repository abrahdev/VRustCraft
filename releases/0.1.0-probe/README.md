# VRustCraft 0.1.0-probe — APK OpenXR para Meta Quest 3

APK de prueba **F1**: arranca directamente en modo inmersivo OpenXR (sin lanzador 2D) y muestra
una escena estéreo multiview (cielo, rejilla y cubos) con seguimiento de cabeza y controles
Oculus Touch básicos. **No es todavía una build de Minecraft/Starling en VR**; ver
`docs/vr/ARCHITECTURE.md`, `docs/vr/INTEGRATION.md` y `packaging/vr/README.md`.

- Archivo: `VRustCraft-0.1.0-probe-arm64-v8a.apk` (3.4 MB)
- Paquete: `dev.vrustcraft.probe`, `minSdk 32`, `targetSdk 34`, `arm64-v8a`
- Firma: debug (clave generada localmente; no usar para distribución)
- Controles: stick izq. mover, stick der. giro snap 30°, gatillo der. acelerar animación, A
  recentrar, B pausa; se dibuja un cubo en la pose `grip` de cada mando trackeado. Gatillo
  izquierdo borra el último bloque. El gatillo derecho coloca un bloque en el suelo apuntado por
  el rayo `aim` del mando derecho (rejilla 0.2 m, máx. 32).
- Instalación: `adb install -r VRustCraft-0.1.0-probe-arm64-v8a.apk` o Meta Quest Developer Hub.
- No contiene assets, jars ni código de Mojang; solo el loader Khronos OpenXR 1.1.65 (Apache-2.0).
- No probado en visor físico en el entorno de build (sin Quest conectado por adb).
