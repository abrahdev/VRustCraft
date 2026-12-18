# VRustCraft 0.1.0-probe — APK OpenXR para Meta Quest 3

APK de prueba **F1**: arranca directamente en modo inmersivo OpenXR (sin lanzador 2D) y muestra
una escena estéreo multiview (cielo, rejilla y cubos) con seguimiento de cabeza y controles
Oculus Touch básicos. **No es todavía una build de Minecraft/Starling en VR**; ver
`docs/vr/ARCHITECTURE.md`, `docs/vr/INTEGRATION.md` y `packaging/vr/README.md`.

- Archivo: `VRustCraft-0.1.0-probe-arm64-v8a.apk` (3 494 387 bytes ≈ 3.5 MB; SHA-256
  `2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44`)
- Paquete: `dev.vrustcraft.probe`, `minSdk 32`, `targetSdk 34`, `arm64-v8a`
- Firma: clave debug pública y estable (`packaging/vr/vrustcraft-debug.keystore`, certificado
  `CN=VRustCraft Debug`, huella SHA-256 `683163fb…649d`; no es secreta y no debe usarse para
  distribución)
- Controles: stick izq. mover, stick der. giro snap 30°, gatillo der. acelerar animación, A
  recentrar, B pausa/reanuda la animación; se dibuja un cubo en la pose `grip` de cada mando
  trackeado. Gatillo izquierdo borra el último bloque. El gatillo derecho coloca un bloque en el
  suelo apuntado por el rayo `aim` del mando derecho (rejilla 0.2 m, máx. 32).
- Instalación: `adb install -r VRustCraft-0.1.0-probe-arm64-v8a.apk` o Meta Quest Developer Hub.
- No contiene assets, jars ni código de Mojang; solo el loader Khronos OpenXR 1.1.65 (Apache-2.0).
- No probado en visor físico en el entorno de build (sin Quest conectado por adb).

## Licencias y atribución

- `LICENSE`: licencia de VRustCraft (PolyForm Shield 1.0.0 + Starling Additional Terms 1.0), con
  el aviso de copyright de los contribuidores de Starling. VRustCraft es un fork libre y no
  oficial de [Starling](https://github.com/starling-client/starling), sin afiliación, patrocinio
  ni endoso de Starling, Horizon, Mojang ni Microsoft.
- `THIRD_PARTY_NOTICES.md`: avisos de terceros del árbol, con textos/referencias de licencia de
  `openxr` 0.23.0 / `openxr-sys` 0.15.0 (MIT OR Apache-2.0) y `ash` 0.38.0 (Apache-2.0 OR MIT),
  la atribución a Helio (MIT) e indite (Apache-2.0 OR MIT) por el puente OpenXR↔wgpu-hal adaptado
  en `horizon-xr-gpu` y el aviso LGPL-3.0-or-later del crate derivado `vr-vivecraft-options`
  (portado de los ajustes de Vivecraft; no forma parte de este APK de prueba).
- Textos de licencia incluidos en este directorio: `LICENSE` (PolyForm Shield + Starling
  Additional Terms), `LICENSE-OpenXR-Loader-Apache-2.0.txt` (Apache-2.0 del loader Khronos OpenXR
  1.1.65 incluido sin modificar en el APK, `lib/arm64-v8a/libopenxr_loader.so`, Copyright (c)
  2017-2026 The Khronos Group Inc. and contributors), `LICENSE-LGPL-3.0.txt`,
  `LICENSE-GPL-3.0.txt`, `LICENSE-MIT-Helio.txt`, `LICENSE-MIT-indite.txt` y
  `LICENSE-Apache-2.0-indite.txt`. En el repositorio los textos de terceros están también en
  `LICENSES/` y los de `vr-vivecraft-options` en su crate.
- Estos avisos se distribuyen junto al APK, no como `assets/` dentro del ZIP: la verificación
  estática del APK exige una allowlist estricta (manifiesto, `resources.arsc`, las dos librerías
  nativas y `META-INF/*`).
