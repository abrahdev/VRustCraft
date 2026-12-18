# Construir e instalar VRustCraft

VRustCraft es un fork de Starling. La build VR propia (`packaging/vr`) no incluye datos de
Minecraft; el APK de probe F1 no lleva assets ni binarios de Mojang.

## Requisitos (Linux)

- Rust estable ≥ 1.95 con `aarch64-linux-android` y `rust-src`:
  ```sh
  rustup target add aarch64-linux-android
  rustup component add rust-src
  cargo install cargo-ndk --locked
  ```
- Android SDK con `platforms;android-36`, `build-tools;35.0.0`, `ndk;28.2.13676358`.
- JDK 25 (solo `keytool` para la clave de debug y el runtime que usa `apksigner`), Python ≥ 3.10, `adb`. No hace falta `javac`/`d8`: el APK es 100 % nativo (`android:hasCode="false"`, sin `classes.dex`).
- `ANDROID_HOME` (o `ANDROID_SDK_ROOT`) apuntando al SDK y `$HOME/.cargo/bin` en `PATH`.

## APK VR (F1: probe OpenXR)

```sh
python3 packaging/vr/build_vr_apk.py
# -> target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
python3 packaging/vr/verify_apk.py target/vr/VRustCraft-0.1.0-probe-arm64-v8a.apk
python3 packaging/vr/build_vr_apk.py --install        # requiere Quest con adb
```

El script compila `crates/vr-probe` con `cargo ndk` (arm64-v8a, API 32), enlaza el manifiesto VR
con `aapt2` declarando directamente `android.app.NativeActivity`, empaqueta `libvr_probe.so` y el
loader Khronos `libopenxr_loader.so`, alinea a 16 KiB y firma con la clave de debug
`target/vr/debug.keystore` (no hay soporte de keystore de release en este script todavía).
Para una build de distribución, firma con tu propia clave y no publiques la debug.

### Sideload en Meta Quest 3

1. Activa **Developer Mode** en la app Meta Horizon y conecta el visor por USB; acepta el aviso de
   depuración USB dentro del visor.
2. `adb devices` debe listar el visor.
3. `python3 packaging/vr/build_vr_apk.py --install` o arrastra el APK a **Meta Quest Developer Hub
   → Add Build / Sideload APK**; también sirve `adb install -r`.
4. En el visor: **Biblioteca → Orígenes desconocidos → VRustCraft VR**. El sistema arranca la
   actividad por `com.oculus.intent.category.VR` y `org.khronos.openxr.intent.category.IMMERSIVE_HMD`.

## Build plana de Starling (upstream, sin VR)

El pipeline original sigue funcionando y se validó en este árbol:

```sh
python3 packaging/android/build_apk.py --profile quick
# -> target/android/starling-0.9.0-arm64-v8a.apk
```

No contiene datos de Minecraft: la preparación/importación de la copia legal del jugador es la de
Starling. Para el APK de probe VR no se necesita ninguna copia de Minecraft.

## Tests puros

```sh
cargo test -p horizon-xr
```

## Limitaciones conocidas de esta entrega

- El APK VR de `packaging/vr` es el probe F1 (cielo + rejilla + cubos estéreo con seguimiento de
  cabeza). No renderiza todavía el mundo de Starling ni carga mods `.hmod`.
- No se probó en un visor físico en el entorno de build (no había Quest conectado por adb); la
  verificación es estática (manifest, firma, ELF, loader) y por compilación.
- No se incluye login de Microsoft ni assets de Mojang. Cualquier APK que integrara el juego
  completo requeriría preparar los recursos desde la copia legal del jugador.
- La build VR usa `minSdk 32` / `targetSdk 34`; la build plana de Starling conserva `26`/`35`.
