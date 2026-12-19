# Construir e instalar VRustCraft

VRustCraft es un fork de Starling. Las builds VR propias (`packaging/vr`) no incluyen datos de
Minecraft: ni el probe F1 ni el APK VR-first de Starling llevan assets ni binarios de Mojang.

## Requisitos (Linux)

- Rust estable ≥ 1.95 con `aarch64-linux-android` y `rust-src`:
  ```sh
  rustup target add aarch64-linux-android
  rustup component add rust-src
  cargo install cargo-ndk --locked
  ```
- Android SDK con `platforms;android-36`, `build-tools;35.0.0`, `ndk;28.2.13676358`.
- JDK 25 (runtime para `apksigner`, y `javac` si hay que reconstruir el bundle de exportadores en
  `exporters/`; **no hace falta `keytool`**: el keystore de debug está versionado), Python ≥ 3.10,
  `adb`. No hace falta `d8`: los APK no llevan `classes.dex` (`android:hasCode="false"`, sin
  Java/Kotlin de Android ni runtime Java embebido). El APK Starling sí empaqueta el kit de
  preparación propio (`assets/prepare-kit.zip`, fuentes/clases Java de exportadores Horizon/Starling)
  y los lanzadores nativos `libstarling_java.so`/`libstarling_javac.so` + `libc++_shared.so`, que
  arrancan el JDK 25 descargado al preparar.
- `ANDROID_HOME` (o `ANDROID_SDK_ROOT`) apuntando al SDK y `$HOME/.cargo/bin` en `PATH`.

## APK VR (dos variantes)

`packaging/vr/build_vr_apk.py` construye una de dos variantes:

- **Probe F1** (por defecto): `crates/vr-probe` → `libvr_probe.so`, paquete
  `dev.vrustcraft.probe`, versión `0.1.0-probe`, etiqueta `VRustCraft VR`.
- **Starling VR-first** (`--variant starling`): crate `horizon-android` (`libhorizon_android.so`),
  paquete `dev.vrustcraft`, versión `0.2.0-vr-dev` (versionCode 2), etiqueta `VRustCraft`, manifiesto
  `AndroidManifest.starling.xml` con permiso `INTERNET`; además empaqueta loader Khronos, kit de
  preparación y lanzadores nativos.

```sh
# Probe F1
python3 packaging/vr/build_vr_apk.py
# -> target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
python3 packaging/vr/build_vr_apk.py --install        # requiere Quest con adb

# Starling VR-first
python3 packaging/vr/build_vr_apk.py --variant starling
# -> target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
python3 packaging/vr/verify_apk.py --variant starling \
  target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk
python3 packaging/vr/build_vr_apk.py --variant starling --install
```

El script compila el crate correspondiente con `cargo ndk` (`--profile` por defecto `quick`; para la
variante Starling usa `-Zbuild-std=std,panic_unwind`, `has-thread-local`, páginas de 16 KiB y
`llvm-strip --strip-unneeded`), enlaza el manifiesto con `aapt2` declarando directamente
`android.app.NativeActivity`, empaqueta la `.so` y el loader Khronos `libopenxr_loader.so`, almacena
las `.so` sin comprimir, alinea a 16 KiB (`zipalign -P 16`) y firma con el **keystore debug público
versionado** `packaging/vr/vrustcraft-debug.keystore` (alias `vrustcraft`, contraseña `android`, solo
debug; el script no ejecuta `keytool` ni genera `target/vr/debug.keystore`). En `--variant probe`
añade `libc++_shared.so` solo si el ELF lo necesita; en `--variant starling` empaqueta además:
`libstarling_java.so` y `libstarling_javac.so` compilados de `packaging/android/native/java_launcher.c`
(con `-DJAVAC`), el `libc++_shared.so` de la NDK r28c que esos lanzadores cargan, y
`assets/prepare-kit.zip` con fuentes/clases propias de Horizon/Starling (`mods/horizon/src/test/java/dev/horizonlab/parity/*.java`,
`exporters/{client,server}/dev/horizonlab/parity/*.class`, `exporters/manifest.json`,
`crates/horizon-prepare/src/exporters.rs` y `research-lock.json`; sin jars/assets de Mojang).

`verify_apk.py --variant starling` comprueba el manifiesto Starling (categorías VR/IMMERSIVE_HMD,
permisos, `INTERNET`, dispositivos, `hasCode=false`), la allowlist exacta del ZIP, exportes
`ANativeActivity_onCreate`/`android_main`, ELF/LOAD alineados, la estructura/hashes del prepare-kit y
de los lanzadores nativos (ELFs PIE) y la firma; por defecto fija el SHA-256 del certificado debug
público y acepta `--signer-sha256 HEX` para otra clave. Para distribución hay que firmar con una
clave propia y conservarla entre actualizaciones (el script todavía no soporta keystore de release);
no publicar la clave debug.

APK de referencia ya construidos y verificados estáticamente (sin probar en visor físico):
- Probe F1: `target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk` (release `0.1.0-probe`, 3 494 387 bytes,
  SHA-256 `2c89d5721567c0e8b77310655bdc2057727843c23abc72c6ce14084395974f44`).
- Starling VR-first: `target/vr/VRustCraft-0.2.0-vr-dev-arm64-v8a.apk` (148 816 681 bytes, SHA-256
  `c38fc76451f6d1528d05e2e7807714eaaa3788dae3f20d40c8001d53f0734357`; paquete `dev.vrustcraft`,
  `0.2.0-vr-dev`, `minSdk 32`/`targetSdk 34`, `hasCode=false`). Contiene `AndroidManifest.xml`,
  `resources.arsc`, `lib/arm64-v8a/{libhorizon_android.so,libopenxr_loader.so,libstarling_java.so,libstarling_javac.so,libc++_shared.so}`,
  `assets/prepare-kit.zip` (fuentes/clases propias de exportadores Horizon/Starling) y `META-INF/`
  del firmante (`MANIFEST.MF`, `VRUSTCRA.SF`, `VRUSTCRA.RSA`); **sin `classes.dex`**, sin Java/Kotlin
  de Android ni JVM embebida, y sin jars/assets de Mojang. Repackaging provisional de `4d8d24f` (el
  build previo era `7f65c4a8…c4b2b`); **se reconstruirá otra vez tras los cambios en curso** (hash y
  tamaño volátiles hasta el rebuild final).

### Sideload en Meta Quest 3

1. Activa **Developer Mode** en la app Meta Horizon y conecta el visor por USB; acepta el aviso de
   depuración USB dentro del visor.
2. `adb devices` debe listar el visor.
3. Instala con `python3 packaging/vr/build_vr_apk.py [--variant starling] --install` o arrastra el APK
   a **Meta Quest Developer Hub → Add Build / Sideload APK**; también sirve `adb install -r`.
4. En el visor: **Biblioteca → Orígenes desconocidos → VRustCraft VR** (probe) o **VRustCraft**
   (Starling). El sistema arranca la actividad VR por `com.oculus.intent.category.VR` y
   `org.khronos.openxr.intent.category.IMMERSIVE_HMD`. Arranque manual por adb:
   `adb shell am start -n dev.vrustcraft.probe/android.app.NativeActivity` (probe) o
   `adb shell am start -n dev.vrustcraft/android.app.NativeActivity` (Starling).

## Build plana de Starling (upstream, sin VR)

El pipeline original sigue funcionando y se validó en este árbol:

```sh
python3 packaging/android/build_apk.py --profile quick
# -> target/android/starling-0.9.0-arm64-v8a.apk
```

No contiene datos de Minecraft: la preparación/importación de la copia legal del jugador es la de
Starling. Para el APK de probe VR no se necesita ninguna copia de Minecraft; el APK Starling VR-first
tampoco la incluye (el jugador debe aportar sus recursos; setup/login en VR es T6, pendiente).

## Tests puros y checks

```sh
cargo test -p horizon-xr -p horizon-vr-ui -p horizon-vr-world -p vr-vivecraft-options -p horizon-xr-gpu
# 61 + 36 + 29 + 92 + 22 tests respectivamente
cargo test -p vr-probe                         # 9 tests host
cargo test -p horizon-client --lib vr::        # 11 tests VR (última verificación, T1b)
cargo test -p horizon-client-render --lib gfx::vr_eye_tests  # 2 + 1 GPU ignorado (daily)
cargo check -p horizon-client --profile quick
cargo ndk -t arm64-v8a --platform 32 check --profile quick -p horizon-android
```

`vr_eye_tests` incluye un test GPU `#[ignore = "daily"]` con fila en
`tools/ci/ignored-tests/daily-horizon-client-render.txt`. El test de visor físico no se ha ejecutado;
ver `DEVICE_TEST.md`.

## Limitaciones conocidas de esta entrega

- El probe F1 dibuja su propia escena (cielo + rejilla + cubos estéreo con seguimiento de cabeza); no
  renderiza el mundo de Starling ni carga mods `.hmod`.
- El APK Starling VR-first (`--variant starling`) es un build debug de ~148,8 MB
  (148 816 681 bytes en el build verificado; `hasCode=false`, sin `classes.dex`, firmado con la
  clave debug pública) que arranca el juego en VR con T1b commiteado (`e6d8220`): boot/carga en
  estéreo, título y mundo con render por ojo. Incluye `assets/prepare-kit.zip` (fuentes/clases Java
  propias de exportadores Horizon/Starling) y los lanzadores nativos `libstarling_java.so`/
  `libstarling_javac.so` + `libc++_shared.so` (sin runtime Java embebido; el JDK 25 se descarga al
  preparar), y no contiene jars ni assets de Mojang. Se reconstruirá otra vez tras los cambios en
  curso; las primitivas quad OpenXR ya están commiteadas (`5968efe`/`ec56744`), pero la integración
  de driver/UI/láser en `horizon-client` (T3b) sigue pendiente, igual que la interacción con
  `horizon-vr-world` (T4b) y setup/login/recursos en VR (T6). **No se ha probado en visor físico.**
- No se probó ninguna build en un visor físico en el entorno de build (no había Quest conectado por
  adb); la verificación es estática (manifest, firma, ELF, loader) y por compilación/tests host.
- No se incluye login de Microsoft ni assets de Mojang. Cualquier APK que integrara el juego
  completo requiere preparar los recursos desde la copia legal del jugador.
- Los APK VR usan `minSdk 32` / `targetSdk 34`; la build plana de Starling conserva `26`/`35`.
- Licencias: `vr-vivecraft-options` es un derivado/portado LGPL-3.0-or-later aislado (no clean-room);
  los avisos de Helio/indite y sus textos están en `THIRD_PARTY_NOTICES.md`, `LICENSES/` y
  `LICENSES/IMPORTS` (con commits `cf11946…` y `a9d4e01…`). No se usa código de QuestCraft/Pojlib/
  Unity sin resolver antes la licencia (ver `CONTRIBUTING.md`).
