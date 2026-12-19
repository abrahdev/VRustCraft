//! Horizon on Android / VRustCraft: the cdylib's NativeActivity entry points.
//!
//! The crate root of horizon-android (crates/horizon-android/Cargo.toml). Android looks up
//! `android_main` here (with android-activity's `ANativeActivity_onCreate` symbol) and calls the
//! game's Android hooks in `horizon_client::android`. The Starling Java launcher's JNI exports
//! and `starling_on_create` handover belong to the flat Java APK and are deliberately not part
//! of this VR-first library.
#![cfg(target_os = "android")]

use std::sync::atomic::{AtomicBool, Ordering};
use winit::platform::android::activity::AndroidApp;

/// android-activity's entry point calls it on the game's thread. A VR activity (categories
/// `com.oculus.intent.category.VR` / `org.khronos.openxr.intent.category.IMMERSIVE_HMD`, or
/// `HORIZON_VR=1`) takes the VR-first OpenXR loop instead of the flat game start.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    if horizon_client::vr::requested(&app) {
        horizon_client::vr::android_main(app, install_platform, start);
        return;
    }
    horizon_client::android::main(app, install_platform, start);
}

/// What the desktop's mod host installs before the engine starts (horizon-mod-host's `main_with`,
/// crates/horizon-mod-host/src/loading.rs), in its order: the engine's seal, the mods'
/// instrumentation, the engine platform socket (packages, registration data, parts, profiler) and
/// the render points. The phone starts the engine from here instead of through `main_with`, which
/// loads native libraries next to an executable the phone does not have; without these the game
/// stops at its first mod guard ("engine platform socket is not installed").
fn install_platform() -> Result<(), String> {
    // Process-wide sockets/seals are set once. A cached VR process that launches a second
    // activity in the same process must reuse the providers installed by the first start.
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.load(Ordering::Acquire) {
        return Ok(());
    }
    horizon_engine_slots::install_seal(mod_points::__private::seal)
        .map_err(|error| format!("engine seal: {error}"))?;
    mod_platform::__private::initialize()
        .map_err(|error| format!("mod instrumentation is unavailable: {error}"))?;
    horizon_engine_slots::install_platform(horizon_engine_slots::Platform {
        install_packages: mod_platform::__private::install_packages,
        install_registration_data: mod_platform::__private::install_registration_data,
        install_parts: mod_platform::__private::install_parts,
        profiler_is_enabled: mod_platform::__private::profiler::is_enabled,
        profiler_start: mod_platform::__private::profiler::start,
        profiler_stop: mod_platform::__private::profiler::stop,
        profiler_summary: mod_platform::__private::profiler::summary,
        profiler_firefox_profile: mod_platform::__private::profiler::firefox_profile,
    })
    .map_err(|error| error.to_string())?;
    mod_render::render::install();
    INSTALLED.store(true, Ordering::Release);
    Ok(())
}

/// Where the native mod libraries for this game build are, in the app's own storage
/// (`HORIZON_PRIVATE`): `native-mods.json`, each mod's library, and each mod's package in
/// `horizon-native-mods/<id>/`, as the desktop keeps them beside its fixed executable.
const NATIVE_LIBRARIES: &str = "native-libs";

/// The engine's start with the native mod libraries of [`NATIVE_LIBRARIES`], loaded as the
/// desktop's fixed executable loads the ones beside it (horizon-mod-host's `open`, then
/// `load_code`). A build of this library with native mods compiled in
/// (packaging/android/native_build.sh) has none in that folder.
fn start(startup: horizon_client::entry::Startup) {
    let (entries, slots, native) = native_libraries();
    horizon_client::entry::start(
        native,
        move |native, launch| horizon_mod_host::load_code(entries, &slots, native, launch),
        horizon_mod_host::code_runtime(),
        startup,
    );
}

/// The native mod libraries of [`NATIVE_LIBRARIES`], checked and opened, with their packages. Each
/// was built for this exact game build (its `horizon_native_build`). A folder that does not check
/// out is left out with a line in logcat, and the game starts without those mods.
fn native_libraries() -> (
    Vec<mod_platform::ModEntry>,
    Vec<horizon_mod_host::SlotListener>,
    horizon_mod_package::runtime::Runtime,
) {
    let Some(private) = std::env::var_os("HORIZON_PRIVATE") else {
        return Default::default();
    };
    let folder = std::path::PathBuf::from(private).join(NATIVE_LIBRARIES);
    if !folder.join("native-mods.json").is_file() {
        return Default::default();
    }
    let opened = match horizon_mod_host::open(&folder) {
        Ok(opened) => opened,
        Err(error) => {
            horizon_client::android::warn(&format!("native mods left out: {error}"));
            return Default::default();
        }
    };
    match horizon_mod_host::packages_beside(&folder, opened.built) {
        Ok(native) => {
            horizon_client::android::set_native_libs_opened(
                opened.built.iter().map(|built| built.id).collect(),
            );
            (opened.entries, opened.slots, native)
        }
        Err(error) => {
            // Their patch copies are installed already; none of their hooks will be called.
            horizon_client::android::warn(&format!("native mods left out: {error}"));
            Default::default()
        }
    }
}


