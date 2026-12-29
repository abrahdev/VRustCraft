//! Android hooks of the game (Horizon on Android / VRustCraft): what `game` reaches through
//! `crate::android::`, and the process's start-up on a NativeActivity.
//!
//! The cdylib (horizon-android, `android_lib.rs`) exposes only NativeActivity's entry points
//! (`ANativeActivity_onCreate`/`android_main`): the VR-first OpenXR activity or the flat start
//! call the functions here. `main` gives the process what the desktop binary gets from its
//! launcher (the game folder as the current directory and `HORIZON_HOME`, the command line) and
//! then starts the game as `entry::main` does.
//!
//! The VR-first NativeActivity APK (`android:hasCode="false"`) has no Java launcher or
//! `StarlingActivity`: its activity starts directly in the app's own files, and the platform
//! hooks in this file use framework JNI directly (`vr::jni_hooks`: clipboard, browser Intent,
//! Android Keystore AES-GCM, screen-on flag, `ApplicationInfo.nativeLibraryDir`, DNS servers,
//! package version, refresh modes) or safe defaults where the feature needs Java UI/Activity
//! plumbing (SAF file picker/folder, shared storage settings, Horizon Android import, Java
//! `TextMirror` IME, restart/update provider, diagnostics activity, Java services for
//! gyroscope/haptics/mouse capture). Those defaults log at most once and never leave a pending
//! Java exception or flood logcat per frame; the VR setup part 2 replaces import from the
//! private folder and the IME with VR equivalents.
//!
//! On the flat Java APK the game folder can be `Starling` in shared storage once the player
//! allows it (legacy Java launcher callback), else the app's own files. The prepared resources,
//! the caches, the import inbox and the test arguments always stay in the app's own files
//! (`HORIZON_PRIVATE`).
use crate::logging;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use winit::platform::android::activity::{AndroidApp, InputStatus, MainEvent, PollEvent};

/// The current activity's `AndroidApp` handle. Unlike a `OnceLock`, this is replaced on a new
/// activity start in a cached process after a VR Destroy + relaunch.
static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);
/// The current start's command line (from `horizon-args.txt`), replaced per start.
static ARGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Shared storage's Starling folder, when the player allowed the app to use it. The launcher
/// callback refreshes it for each activity.
static SHARED_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

fn current_app() -> Option<AndroidApp> {
    APP.lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

fn shared_folder() -> Option<PathBuf> {
    SHARED_FOLDER
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

/// Log a warning at most once per process: unavailable hooks and framework failures must not
/// flood logcat on every frame.
pub(crate) fn warn_once(slot: &OnceLock<()>, message: &str) {
    if slot.set(()).is_ok() {
        log::warn!("{message}");
    }
}

/// Legacy flat Java APK's `StarlingActivity.onStorage`, called on the UI thread before the
/// game's thread starts. Not used by the VR-first NativeActivity, which stays in the app's
/// private files.
pub fn set_shared_folder(folder: PathBuf) {
    *SHARED_FOLDER
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(folder);
}

/// The native mods this start opened from their own libraries (Compile v2's folder, android_lib.rs),
/// by id: the Mods page's top says them.
static NATIVE_LIBS_OPENED: Mutex<Option<&'static [&'static str]>> = Mutex::new(None);

/// android_lib.rs's start, once the libraries and their packages are in.
pub fn set_native_libs_opened(ids: Vec<&'static str>) {
    // `native_libs_opened` hands out a `'static` slice; the list is tiny (mod ids only) and is
    // replaced when a VR activity restarts in a cached process.
    let ids: &'static [&'static str] = Box::leak(ids.into_boxed_slice());
    *NATIVE_LIBS_OPENED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(ids);
}

/// The native mods this start opened from their own libraries, none before or without them.
pub fn native_libs_opened() -> &'static [&'static str] {
    NATIVE_LIBS_OPENED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .unwrap_or(&[])
}

/// Run `f` with the activity, on the calling thread (attached to the VM for the call). None
/// before the game starts, or when the call threw (the exception is cleared without printing a
/// stack trace to logcat). A local frame releases every local reference the closure created,
/// which matters on threads already attached to the JVM (worker threads, the game thread).
pub(crate) fn with_activity<R>(
    f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let app = current_app()?;
    let vm_ptr = app.vm_as_ptr();
    let activity_ptr = app.activity_as_ptr();
    if vm_ptr.is_null() || activity_ptr.is_null() {
        return None;
    }
    // SAFETY: the VM and the activity are NativeActivity's, alive as long as the process; the
    // activity is a global reference, which this neither deletes nor keeps.
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    // SAFETY: `activity_ptr` is the non-null global JNI reference checked above; from_raw
    // borrows it for the call and never deletes it.
    let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr.cast()) };
    let result = env.with_local_frame(64, |env| f(env, &activity));
    if matches!(env.exception_check(), Ok(true)) {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// Display cutout/orientation/rotation preferences were a StarlingActivity (Java
/// DisplayPreferences) feature; the no-dex NativeActivity has no such helper and VR display
/// settings are owned by the OpenXR activity/headset, so this is a safe no-op.
pub(crate) fn apply_display_settings(_settings: &horizon_client::settings::Settings) {}

/// The platform hooks (horizon_client::platform). The no-dex APK has no StarlingActivity class;
/// these use framework JNI (`vr::jni_hooks`) or documented safe defaults.
///
/// Opening a folder in the system file manager needs a DocumentsUI URI/provider or a Java
/// Activity helper (GameFolderProvider in the Java APK); unavailable without dex.
fn open_folder(_dir: &Path) -> bool {
    false
}

/// The system SAF document picker cannot deliver its result without Java Activity plumbing
/// (`onActivityResult` -> native); unavailable in the no-dex APK. Part 2 imports from the app's
/// private folder instead.
fn pick_file() -> bool {
    false
}

fn clipboard_get() -> Option<String> {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::clipboard_get(env, activity))).flatten()
}

/// The app's own folder on shared storage (`Context.getExternalFilesDir(null)`,
/// `Android/data/<package>/files`): readable and writable without a storage permission and
/// reachable over USB or `adb push`. None without an activity or external storage.
pub fn external_files_dir() -> Option<PathBuf> {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::external_files_dir(env, activity)))
        .flatten()
}

/// `<external files>/import`: the folder the running game drains into its game folder
/// (`shaderpacks/`, `resourcepacks/`, `horizon-mods/`, ...), created on first call. This is
/// the NativeActivity build's import inbox, since it has no Java document picker.
pub fn external_import_inbox() -> Option<PathBuf> {
    let dir = external_files_dir()?.join("import");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The folder Android extracted the APK's libraries to (`ApplicationInfo.nativeLibraryDir`),
/// read through framework JNI; falls back to the directory of the loaded library in
/// `/proc/self/maps` when the field is empty.
fn library_dir() -> Option<PathBuf> {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::library_dir(env, activity))).flatten()
}

/// A file of the APK's `assets/`, whole. `AndroidApp::asset_manager()` is the framework
/// `Application.getAssets()` `AssetManager` wrapped through `AAssetManager_fromJava` by
/// android-activity; it needs no Java class or dex and is valid for the process lifetime, so the
/// current JNI path works in the NativeActivity APK (including `prepare-kit.zip`).
fn asset(name: &str) -> Option<Vec<u8>> {
    if !crate::vr::jni_hooks::asset_name_ok(name) {
        return None;
    }
    let name = std::ffi::CString::new(name).ok()?;
    let mut asset = current_app()?.asset_manager().open(&name)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut asset, &mut bytes).ok()?;
    Some(bytes)
}

/// The device's Android API level (`android.os.Build.VERSION.SDK_INT`), for a custom GPU
/// driver's `minApi`.
fn device_api() -> Option<i32> {
    with_activity(|env, _| {
        let version = env.find_class("android/os/Build$VERSION")?;
        env.get_static_field(version, "SDK_INT", "I")?.i()
    })
}

/// libadrenotools' driver flags (`include/adrenotools/priv.h`, third_party/libadrenotools).
const ADRENOTOOLS_DRIVER_CUSTOM: std::ffi::c_int = 1;
const ADRENOTOOLS_DRIVER_FILE_REDIRECT: std::ffi::c_int = 2;

/// A path with the trailing `/` adrenotools' directories need, as a C string.
fn cstring_dir(path: &Path) -> Option<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    if bytes.contains(&0) {
        return None;
    }
    bytes.push(b'/');
    std::ffi::CString::new(bytes).ok()
}

/// Load the chosen custom GPU driver, if any: adrenotools hooks libvulkan so the renderer
/// opens the driver's Vulkan instead of the system's. Falls back to the system driver when
/// nothing is chosen, the phone cannot run it, or it was set aside or failed to load.
fn load_custom_driver() -> Vec<(log::Level, String)> {
    let mut notes = Vec::new();
    let mut warn = |message: String| notes.push((log::Level::Warn, message));
    let Some(id) = crate::gpu_drivers::selected() else {
        return notes;
    };
    let Some(driver) = crate::gpu_drivers::list().into_iter().find(|d| d.id == id) else {
        return notes;
    };
    if crate::vr::is_active() {
        // The VR bridge creates its Vulkan instance through OpenXR (`create_wgpu_instance`),
        // which opens the system Vulkan loader rather than wgpu's Android hook. Never load
        // adrenotools or record it as active here: say plainly that the selected driver is not
        // applied and let the system GPU driver play.
        warn(format!(
            "Horizon: custom GPU driver {} is selected, but the OpenXR VR renderer uses the system Vulkan loader in this build; the system GPU driver plays (select the system driver to silence this)",
            driver.label(),
        ));
        return notes;
    }
    let Some(api) = device_api() else {
        warn("Horizon: cannot ask Android's API level; the system GPU driver plays".into());
        return notes;
    };
    if !crate::gpu_drivers::compatible(&driver.meta, api) {
        warn(format!(
            "Horizon: the {} driver needs Android {} (this phone: {api}); the system GPU driver plays",
            driver.label(),
            driver.meta.min_api,
        ));
        return notes;
    }
    if !crate::gpu_drivers::note_start() {
        if let Some(notice) = crate::gpu_drivers::take_notice() {
            warn(format!("Horizon: {notice}"));
        }
        return notes;
    }
    // SAFETY: NUL-terminated names; RTLD_NOW (2), RTLD_LOCAL (0).
    let adrenotools = unsafe { dlopen(c"libadrenotools.so".as_ptr(), 2) };
    if adrenotools.is_null() {
        warn("Horizon: libadrenotools is missing; the system GPU driver plays".into());
        return notes;
    }
    type OpenLibVulkan = unsafe extern "C" fn(
        std::ffi::c_int,
        std::ffi::c_int,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *mut *mut std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    // SAFETY: as above; the symbol has the signature declared here when found.
    let open = unsafe {
        let open = dlsym(adrenotools, c"adrenotools_open_libvulkan".as_ptr());
        if open.is_null() {
            warn("Horizon: libadrenotools has no driver hook; the system GPU driver plays".into());
            return notes;
        }
        std::mem::transmute::<*mut std::ffi::c_void, OpenLibVulkan>(open)
    };
    let (Some(hook), Some(custom), Some(name)) = (
        library_dir().and_then(|dir| cstring_dir(&dir)),
        cstring_dir(&driver.dir()),
        std::ffi::CString::new(driver.meta.library_name.as_str()).ok(),
    ) else {
        warn("Horizon: the GPU driver's folders are unusable; the system GPU driver plays".into());
        return notes;
    };
    let redirect_dir = driver.dir().join(crate::gpu_drivers::REDIRECT);
    let Some(redirect) = std::fs::create_dir_all(&redirect_dir)
        .ok()
        .and(cstring_dir(&redirect_dir))
    else {
        warn("Horizon: the GPU driver's folders are unusable; the system GPU driver plays".into());
        return notes;
    };
    // SAFETY: NUL-terminated directories (each ends in `/`, as adrenotools requires) and
    // library name; null for the tmp dir (memfd on Android 9+) and the unused mapping
    // handle. Both handles stay loaded for the process; nothing closes them.
    let handle = unsafe {
        open(
            2, // RTLD_NOW | RTLD_LOCAL
            ADRENOTOOLS_DRIVER_CUSTOM | ADRENOTOOLS_DRIVER_FILE_REDIRECT,
            std::ptr::null(),
            hook.as_ptr(),
            custom.as_ptr(),
            name.as_ptr(),
            redirect.as_ptr(),
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() {
        warn(format!(
            "Horizon: the {} driver did not load; the system GPU driver plays",
            driver.label(),
        ));
        return notes;
    }
    // SAFETY: as above.
    let get = unsafe { dlsym(handle, c"vkGetInstanceProcAddr".as_ptr()) };
    if get.is_null() {
        warn(format!(
            "Horizon: the {} driver gave no Vulkan; the system GPU driver plays",
            driver.label(),
        ));
        return notes;
    }
    let addr = get as usize;
    wgpu::hal::vulkan::set_custom_get_instance_proc_addr(addr);
    crate::gpu_drivers::set_active(&id, addr);
    notes.push((
        log::Level::Info,
        format!(
            "Horizon: custom GPU driver {} from {}",
            driver.label(),
            driver.dir().display()
        ),
    ));
    notes
}

/// `data` sealed with the Android Keystore AES-256-GCM key (`horizon-account` alias, same key
/// the Java helper used) in the versioned envelope from [`crate::vr::jni_hooks`]. Returns
/// `None` and logs a clear reason once when the Keystore or activity is unavailable; never a
/// fake success.
fn seal_secret(data: &[u8]) -> Option<Vec<u8>> {
    static WARNED: OnceLock<()> = OnceLock::new();
    match with_activity(|env, _activity| Ok(crate::vr::jni_hooks::seal_secret(env, data))) {
        Some(Ok(sealed)) => Some(sealed),
        Some(Err(error)) => {
            warn_once(&WARNED, &format!("Android Keystore: {error}"));
            None
        }
        None => {
            warn_once(
                &WARNED,
                "Android Keystore: cannot seal a secret without the activity/JVM",
            );
            None
        }
    }
}

/// What [`seal_secret`] sealed, including the legacy Java envelope on the same device key.
fn open_secret(sealed: &[u8]) -> Option<Vec<u8>> {
    static WARNED: OnceLock<()> = OnceLock::new();
    match with_activity(|env, _activity| Ok(crate::vr::jni_hooks::open_secret(env, sealed))) {
        Some(Ok(open)) => Some(open),
        Some(Err(error)) => {
            warn_once(&WARNED, &format!("Android Keystore: {error}"));
            None
        }
        None => {
            warn_once(
                &WARNED,
                "Android Keystore: cannot open a sealed secret without the activity/JVM",
            );
            None
        }
    }
}

fn clipboard_set(text: &str) -> bool {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::clipboard_set(env, activity, text)))
        .unwrap_or(false)
}

/// The active network's DNS servers, read with framework `ConnectivityManager` JNI, for SRV
/// lookups. Empty without the network-state permission or active network.
fn dns_servers() -> Vec<std::net::SocketAddr> {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::dns_servers(env, activity)))
        .unwrap_or_default()
}

/// Keep sign-in/download work in the foreground. The Java APK held a foreground `WorkService`;
/// without dex there is no service, so this only sets the framework window flag
/// `FLAG_KEEP_SCREEN_ON` while work is active and leaves it set for the Activity (releasing the
/// reason does not clear what the Java APK's `onCreate` also kept). Android may still stop a
/// backgrounded process; nothing here pretends a service is running.
fn keep_working(reason: &str, line: &str, on: bool) {
    let _ = (reason, line);
    if !on {
        return;
    }
    static WARNED: OnceLock<()> = OnceLock::new();
    match with_activity(|env, activity| Ok(crate::vr::jni_hooks::keep_screen_on(env, activity))) {
        Some(Ok(())) => {}
        Some(Err(error)) => warn_once(&WARNED, &format!("Horizon: {error}")),
        None => warn_once(
            &WARNED,
            "Horizon: cannot keep the screen on without the activity/JVM",
        ),
    }
}

/// The system's browser on an https:// page via framework `Intent.ACTION_VIEW` +
/// `Uri.parse`, with `FLAG_ACTIVITY_NEW_TASK`. Returns false on invalid links or browser errors
/// (the exception is cleared; a warning is logged once per process, not per frame).
fn open_link(url: &str) -> bool {
    if let Err(error) = crate::vr::jni_hooks::validate_https_url(url) {
        log::debug!("Horizon: not opening link: {error}");
        return false;
    }
    static WARNED: OnceLock<()> = OnceLock::new();
    match with_activity(|env, activity| Ok(crate::vr::jni_hooks::open_link(env, activity, url))) {
        Some(Ok(())) => true,
        Some(Err(error)) => {
            warn_once(&WARNED, &format!("Horizon: could not open link: {error}"));
            false
        }
        None => {
            warn_once(
                &WARNED,
                "Horizon: could not open link: activity unavailable",
            );
            false
        }
    }
}

/// Shared storage's Starling folder needs the Java APK's all-files permission flow and
/// `StarlingActivity.onStorage`; the no-dex VR APK keeps everything in its private folder, so
/// this is always false (the legacy setup offer is bypassed/replaced in part 2).
pub fn file_access_allowed() -> bool {
    false
}

/// The legacy Horizon Android import uses a SAF tree picker and Java `HorizonImport`; the
/// no-dex NativeActivity has no `onActivityResult` plumbing, so onboarding skips it. Part 2
/// brings imports in from the app's private folder.
pub fn horizon_android_installed() -> bool {
    false
}

/// See [`horizon_android_installed`]: SAF folder picker unavailable without dex.
pub fn import_horizon_android() -> bool {
    false
}

/// Opens Android's all-files access setting; not used by the no-dex APK (no shared folder),
/// so this stays a safe no-op without touching JNI or logging every frame.
pub fn open_file_access_settings() {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "Horizon: shared-storage access is unavailable in this NativeActivity build; files stay in the app's private folder",
    );
}

/// The game drew its first frame: the Java activity used this to reveal its startup window
/// (`StartupRecovery`/`NativeMods`); without dex there is no startup window or Java state to
/// update, so only the Rust-side play acknowledgement and GPU driver liveness note remain.
/// The VR-first start acknowledges nothing to Horizon Android's launcher.
pub fn first_frame_shown() {
    use std::sync::atomic::Ordering;
    if IN_GAME.load(Ordering::Relaxed)
        && !SHOWN_GAME.swap(true, Ordering::Relaxed)
        && uses_launcher_state(VR_FIRST.load(Ordering::Relaxed))
    {
        // Use the same directory as `main` did when selecting the startup route,
        // even when a test overrides HORIZON_PRIVATE for its resources and logs.
        let private = current_app()
            .and_then(|app| app.internal_data_path())
            .unwrap_or_else(|| PathBuf::from("/data/local/tmp/horizon"));
        crate::ha_launcher::acknowledge_play(&private);
    }
    crate::gpu_drivers::note_first_frame();
}

/// Choosing a native-mod build server was a Java dialog (`StarlingActivity.askBuildServer`).
/// Without dex there is no dialog; the build server stays unchanged and the limitation is
/// logged once instead of throwing on the UI thread.
pub fn ask_build_server(_current: &str) {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "Horizon: the native-mod build server dialog needs the Java activity; unchanged",
    );
}

/// Puts the system on-screen keyboard away. The no-dex APK has no `TextMirror`/IME bridge (VR
/// keyboard comes in part 2), so there is no keyboard to hide; safe no-op.
pub fn hide_keyboard() {}

/// Start the game again in a new process (the game folder is chosen at start). A restart the game
/// asks for comes back to the game, not to the launcher (ha_launcher).
pub fn restart_app() {
    restart_app_saying(&horizon_client::lang::get_or(
        "starling.restart.again",
        "Starting VRustCraft again…",
    ));
}

/// `restart_app`, with what the restart screen says meanwhile: why the game starts again.
/// The Java launcher (`StarlingActivity.restart` / `LauncherActivity`) is absent in the no-dex
/// APK, so [`call_restart`] refuses cleanly and no stale play marker is written. The VR-first
/// start keeps no launcher state.
pub fn restart_app_saying(message: &str) {
    if call_restart(message)
        && IN_GAME.load(std::sync::atomic::Ordering::Relaxed)
        && uses_launcher_state(VR_FIRST.load(std::sync::atomic::Ordering::Relaxed))
    {
        crate::ha_launcher::restart_into_game();
    }
}

/// Restarting into `StarlingActivity.restart(message)` needs the Java launcher activity and its
/// restart screen; the NativeActivity no-dex APK has neither, so this returns false with a
/// single clear warning instead of calling a missing method. Part 2 can replace this with a
/// native relaunch flow.
pub(crate) fn call_restart(_message: &str) -> bool {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "VRustCraft: restarting the app needs the Java launcher, which this NativeActivity APK does not include",
    );
    false
}

/// Whether this start uses Horizon Android's launcher state (`ha_launcher`): the flat path
/// does, the VR-first activity starts directly in the game folder and never enters or returns
/// to the launcher.
fn uses_launcher_state(vr_first: bool) -> bool {
    !vr_first
}

/// Whether this activity start is the VR-first NativeActivity (`process_preamble(_, true)`).
static VR_FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether this process runs the game, not Horizon Android's launcher (ha_launcher).
static IN_GAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set once per game start by `first_frame_shown` (reset by `process_preamble`).
static SHOWN_GAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This APK's version (`PackageInfo.versionName`) and whether it is a release (not debuggable),
/// read from framework `PackageManager`/`ApplicationInfo` via JNI.
pub fn app_version() -> Option<(String, bool)> {
    with_activity(|env, activity| Ok(crate::vr::jni_hooks::app_version(env, activity))).flatten()
}

/// Android's installer for an update APK needs the Java `UpdateProvider` content URI and
/// `REQUEST_INSTALL_PACKAGES`; the no-dex VR APK has neither, so updates report unavailable
/// instead of throwing.
pub fn install_update(_name: &str) -> bool {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "Horizon: installing an update needs the Java update provider, unavailable in this NativeActivity build",
    );
    false
}

/// What the player made, moved with the game folder when it goes to shared storage: options.txt
/// last, so a copy cut short is redone next time. GameFolder.java shows these of the app's own
/// files, from the same list (tests/test_android_game_folder.py), and the logs.
const PLAYER_FILES: &[&str] = &[
    "saves",
    "backups",
    "resourcepacks",
    "datapacks",
    "shaderpacks",
    "horizon-mods",
    "screenshots",
    "servers.dat",
    "horizon-mods.txt",
    "horizon-graphics.txt",
    "horizon-extras.txt",
    "horizon-controller.txt",
    "horizon-player.txt",
    "horizon.txt",
    "touch-layout.json",
    "options.txt",
];

/// Folders whose images are the game's own (world icons, skins, pack art), made ahead with a
/// `.nomedia` so the gallery never lists what lands in them; screenshots are not.
const NO_MEDIA: &[&str] = &[
    "saves",
    "backups",
    "resourcepacks",
    "datapacks",
    "shaderpacks",
    "horizon-mods",
    "horizon-native-mods",
    "assets",
    "downloads",
    "skins",
];

/// Keeps a game folder's images out of the phone's gallery (and the photo pickers that read
/// it): a `.nomedia` in each of its folders but `screenshots`, the ones in `NO_MEDIA` made
/// first, and the same in each of the launcher's profiles (`profiles/profile-N`, a game folder
/// of its own). Pack icons, mod art and the catalog's pictures showed among the player's photos.
fn hide_from_gallery(home: &Path) {
    for name in NO_MEDIA {
        let _ = std::fs::create_dir_all(home.join(name));
    }
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        match entry.file_name().to_str() {
            Some("screenshots") => {}
            Some("profiles") => {
                for profile in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                    if profile.path().is_dir() {
                        hide_from_gallery(&profile.path());
                    }
                }
            }
            _ => {
                let marker = path.join(".nomedia");
                if !marker.exists() {
                    let _ = std::fs::write(marker, b"");
                }
            }
        }
    }
}

/// The game folder: shared storage's once allowed (and what the player made in the app's own
/// files moved there the first time), else the app's own files. Notes for the log, which
/// starts after. GameFolder.choose (Java) makes the same choice for the Files app.
fn game_folder(private: &Path, notes: &mut Vec<String>) -> PathBuf {
    let Some(shared) = shared_folder() else {
        return private.to_path_buf();
    };
    let earlier = shared.with_file_name("Horizon");
    if !shared.exists() && earlier.join("options.txt").exists() {
        match std::fs::rename(&earlier, &shared) {
            Ok(()) => notes.push(format!(
                "Horizon: renamed {} to {}",
                earlier.display(),
                shared.display()
            )),
            Err(e) => notes.push(format!(
                "Horizon: could not rename {} to {}: {e}",
                earlier.display(),
                shared.display()
            )),
        }
    }
    let probe = shared.join(".horizon-probe");
    if let Err(e) = std::fs::create_dir_all(&shared).and_then(|()| std::fs::write(&probe, b"")) {
        notes.push(format!("Horizon: cannot use {}: {e}", shared.display()));
        return private.to_path_buf();
    }
    let _ = std::fs::remove_file(&probe);
    if !shared.join("options.txt").exists() && private.join("options.txt").exists() {
        match move_player_files(private, &shared) {
            Ok(n) => notes.push(format!(
                "Horizon: moved {n} files and folders to {} (the old copies are in {})",
                shared.display(),
                private.join("moved-to-shared").display()
            )),
            Err(e) => {
                notes.push(format!(
                    "Horizon: could not move the game folder to {}: {e}; staying in {}",
                    shared.display(),
                    private.display()
                ));
                return private.to_path_buf();
            }
        }
    }
    hide_from_gallery(&shared);
    shared
}

/// Copy the player's files to shared storage, then set the private copies aside.
fn move_player_files(private: &Path, shared: &Path) -> std::io::Result<usize> {
    let present: Vec<&str> = PLAYER_FILES
        .iter()
        .copied()
        .filter(|name| private.join(name).exists())
        .collect();
    for name in &present {
        copy_tree(&private.join(name), &shared.join(name))?;
    }
    let aside = private.join("moved-to-shared");
    std::fs::create_dir_all(&aside)?;
    for name in &present {
        let _ = std::fs::rename(private.join(name), aside.join(name));
    }
    Ok(present.len())
}

/// Copy a file or a folder, checking each file's size (links are left out).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if meta.is_file() {
        std::fs::copy(from, to)?;
        if std::fs::metadata(to)?.len() != meta.len() {
            return Err(std::io::Error::other(format!(
                "{} came out short",
                to.display()
            )));
        }
    }
    Ok(())
}

/// The on-screen keyboard's height in window pixels, from StarlingActivity's insets listener.
static IME_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `StarlingActivity.onImeHeight` (packaging/android/java), called on the UI thread.
pub fn set_ime_height(pixels: i32) {
    IME_HEIGHT.store(pixels.max(0) as u32, std::sync::atomic::Ordering::Relaxed);
}

/// How far the on-screen keyboard covers the window from the bottom, in pixels.
pub fn ime_height() -> u32 {
    IME_HEIGHT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The camera cutout's safe insets in window pixels, from StarlingActivity's insets listener:
/// 16 bits each, left lowest, then top, right and bottom, so a frame never reads half a change.
static SAFE_INSETS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `StarlingActivity.onSafeInsets` (packaging/android/java), called on the UI thread.
pub fn set_safe_insets(insets: [i32; 4]) {
    let packed = insets.iter().rev().fold(0u64, |packed, &pixels| {
        (packed << 16) | pixels.clamp(0, 0xFFFF) as u64
    });
    SAFE_INSETS.store(packed, std::sync::atomic::Ordering::Relaxed);
}

/// How far the camera cutout reaches into the window from each edge, in pixels: left, top,
/// right, bottom (#166). All 0 without a cutout, and before Android 9.
pub fn safe_insets() -> [u32; 4] {
    let packed = SAFE_INSETS.load(std::sync::atomic::Ordering::Relaxed);
    std::array::from_fn(|i| ((packed >> (16 * i)) & 0xFFFF) as u32)
}

/// Start or stop listening to the gyroscope. The Java `SensorEventListener` bridge is absent in
/// the no-dex APK (and asked at most once per setting change), so report unavailable; the touch
/// controls keep working without gyro aim.
pub fn gyroscope(_on: bool) -> bool {
    false
}

/// What the gyroscope turned since the last call; none without the Java sensor bridge. Called
/// every frame, so this must stay a plain no-op (no JNI, no exception, no log).
pub fn take_gyro() -> Option<[f32; 3]> {
    None
}

/// A short buzz of the phone: needs the Java vibrator bridge (and the VIBRATE permission the
/// no-dex VR manifest does not request); safe no-op.
pub fn vibrate(_millis: u32) {}

/// What the keyboard's editor (TextMirror.java) did, for the game thread to apply in order
/// (game/touch/text_mirror.rs).
pub enum MirrorEvent {
    /// The whole text after an edit, the cursor and the selection's other end in characters,
    /// and the game's update the edit was made on.
    Edit {
        text: String,
        cursor: usize,
        anchor: usize,
        generation: i32,
    },
    /// The keyboard's action key (Send, Done...).
    Action,
    /// A key for the game: Android's KEYCODE_*.
    Key(i32),
}

/// The editor's events, from the UI thread, until the game's next frame.
static MIRROR_EVENTS: std::sync::Mutex<Vec<MirrorEvent>> = std::sync::Mutex::new(Vec::new());

fn mirror_event(event: MirrorEvent) {
    let mut events = MIRROR_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    // Each edit holds the whole text: of a run of them, the last is enough.
    if matches!(event, MirrorEvent::Edit { .. })
        && matches!(events.last(), Some(MirrorEvent::Edit { .. }))
    {
        events.pop();
    }
    events.push(event);
}

/// The editor's events since the last call.
pub fn take_mirror_events() -> Vec<MirrorEvent> {
    std::mem::take(&mut *MIRROR_EVENTS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// `TextMirror.onMirrorEdit`, called on the UI thread.
pub fn mirror_edit(text: String, cursor: i32, anchor: i32, generation: i32) {
    mirror_event(MirrorEvent::Edit {
        text,
        cursor: cursor.max(0) as usize,
        anchor: anchor.max(0) as usize,
        generation,
    });
}

/// `TextMirror.onMirrorAction`, called on the UI thread.
pub fn mirror_action() {
    mirror_event(MirrorEvent::Action);
}

/// `TextMirror.onMirrorKey`, called on the UI thread.
pub fn mirror_key(code: i32) {
    mirror_event(MirrorEvent::Key(code));
}

/// The text field in the keyboard's editor (`StarlingActivity.showTextMirror`/
/// `updateTextMirror` with Java `TextMirror`). The no-dex APK has no IME/editor view, so this is
/// a safe no-op; VR text input (a native VR keyboard) replaces it in setup part 2. Hardware
/// keyboard keys still reach the game through the normal key path.
pub fn text_mirror(
    _show: bool,
    _text: &str,
    _cursor: i32,
    _anchor: i32,
    _max: i32,
    _flags: i32,
    _generation: i32,
) {
}

/// The keyboard and its editor put away (`StarlingActivity.hideTextMirror`): no editor in the
/// no-dex APK, so safe no-op.
pub fn hide_text_mirror() {}

/// Controllers, the mouse and the keyboard: what winit's Android backend makes touches of or drops
/// (a pad's sticks become a finger, its buttons unknown keys; the mouse's hover, wheel and buttons
/// are lost), taken from each input event before it does (`set_input_hook`, third_party/winit).
mod input {
    use horizon_client::{
        gamepad::{
            PadState,
            android::{self as pad, AndroidPads, Axes},
        },
        input_mode,
    };
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use winit::event::MouseButton;
    use winit::platform::android::activity::{
        InputStatus,
        input::{Axis, InputEvent, KeyAction, KeyEvent, MotionAction, MotionEvent},
    };

    /// `InputDevice.SOURCE_MOUSE` and `SOURCE_MOUSE_RELATIVE` (the captured pointer's) without
    /// their class bits.
    const SOURCE_MOUSE: u32 = 0x2000;
    const SOURCE_MOUSE_RELATIVE: u32 = 0x0002_0000;
    /// `MotionEvent.BUTTON_PRIMARY`, `_SECONDARY` and `_TERTIARY`. The back and forward buttons
    /// are left to Android, which makes the Back and Forward keys of them.
    const BUTTONS: [(u32, MouseButton); 3] = [
        (1, MouseButton::Left),
        (2, MouseButton::Right),
        (4, MouseButton::Middle),
    ];
    /// The most mouse events kept for a game that is not reading them (a save on quit).
    const MOUSE_QUEUE: usize = 512;

    /// What a mouse did, for the game's next loop iteration (game/input_mode.rs).
    pub enum MouseEvent {
        /// The pointer moved to this window position, in pixels.
        Moved(f64, f64),
        Button(MouseButton, bool),
        /// The wheel, in lines: winit's `LineDelta` (right and up positive).
        Wheel(f32, f32),
        /// How far the mouse went, in pixels, right and down positive: the view turns by it
        /// while the game holds the pointer.
        Motion(f64, f64),
    }

    struct Mouse {
        /// The game reads the mouse's events (from its first loop iteration): before, the loading
        /// screen gets them as winit makes them, as a finger.
        taken: bool,
        events: Vec<MouseEvent>,
        buttons: u32,
        at: Option<(f32, f32)>,
    }

    static PADS: Mutex<AndroidPads> = Mutex::new(AndroidPads::new());
    static MOUSE: Mutex<Mouse> = Mutex::new(Mouse {
        taken: false,
        events: Vec::new(),
        buttons: 0,
        at: None,
    });
    /// A physical keyboard's key went down since the game last asked.
    static KEYBOARD_USED: AtomicBool = AtomicBool::new(false);

    /// Clear queued input between activity starts in a cached process (and the pad state).
    pub(super) fn reset() {
        {
            let mut mouse = MOUSE.lock().unwrap_or_else(|e| e.into_inner());
            mouse.taken = false;
            mouse.events.clear();
            mouse.buttons = 0;
            mouse.at = None;
        }
        *PADS.lock().unwrap_or_else(|e| e.into_inner()) = AndroidPads::new();
        KEYBOARD_USED.store(false, Ordering::Relaxed);
    }

    /// The hook: the events taken are answered as handled; the others go on to winit.
    pub(super) fn hook(event: &InputEvent<'_>) -> Option<InputStatus> {
        match event {
            InputEvent::KeyEvent(key) => key_input(key),
            InputEvent::MotionEvent(motion) => motion_input(motion),
            _ => None,
        }
    }

    fn key_input(key: &KeyEvent<'_>) -> Option<InputStatus> {
        let source: u32 = key.source().into();
        let code = u32::from(key.key_code()) as i32;
        let down = match key.action() {
            KeyAction::Down => true,
            KeyAction::Up => false,
            _ => return None,
        };
        if let Some(button) = pad::pad_key(source, code) {
            let mut pads = PADS.lock().unwrap_or_else(|e| e.into_inner());
            pads.key(key.device_id(), button, down);
            return Some(InputStatus::Handled);
        }
        // winit turns it into a key event as on a computer; this only notes the keyboard in use.
        if down && input_mode::android_keyboard(source, key.device_id(), key.scan_code(), code) {
            KEYBOARD_USED.store(true, Ordering::Relaxed);
        }
        None
    }

    fn motion_input(motion: &MotionEvent<'_>) -> Option<InputStatus> {
        let source: u32 = motion.source().into();
        if pad::joystick(source) {
            if motion.pointer_count() > 0 {
                let pointer = motion.pointer_at_index(0);
                let axis = |a| pointer.axis_value(a);
                let axes = Axes {
                    x: axis(Axis::X),
                    y: axis(Axis::Y),
                    z: axis(Axis::Z),
                    rz: axis(Axis::Rz),
                    hat_x: axis(Axis::HatX),
                    hat_y: axis(Axis::HatY),
                    ltrigger: axis(Axis::Ltrigger),
                    rtrigger: axis(Axis::Rtrigger),
                    brake: axis(Axis::Brake),
                    gas: axis(Axis::Gas),
                };
                let mut pads = PADS.lock().unwrap_or_else(|e| e.into_inner());
                pads.motion(motion.device_id(), axes);
            }
            return Some(InputStatus::Handled);
        }
        let relative = source & SOURCE_MOUSE_RELATIVE != 0;
        if source & SOURCE_MOUSE == 0 && !relative {
            return None;
        }
        let mut mouse = MOUSE.lock().unwrap_or_else(|e| e.into_inner());
        if !mouse.taken {
            return None;
        }
        if motion.pointer_count() == 0 {
            return Some(InputStatus::Handled);
        }
        let mut events = Vec::new();
        let pointer = motion.pointer_at_index(0);
        if !relative && motion.action() != MotionAction::HoverExit {
            let at = (pointer.x(), pointer.y());
            if mouse.at != Some(at) {
                mouse.at = Some(at);
                events.push(MouseEvent::Moved(f64::from(at.0), f64::from(at.1)));
            }
        }
        // How far the mouse went, the moves batched into the event before it too: captured, its
        // x and y; free, its RELATIVE_X and RELATIVE_Y (the pointer's own, accelerated), which
        // turn the view while the game holds a pointer Android has not captured (yet).
        let (x, y) = if relative {
            (Axis::X, Axis::Y)
        } else {
            (Axis::RelativeX, Axis::RelativeY)
        };
        let (mut dx, mut dy) = (pointer.axis_value(x), pointer.axis_value(y));
        for earlier in pointer.history() {
            dx += earlier.axis_value(x);
            dy += earlier.axis_value(y);
        }
        if dx != 0.0 || dy != 0.0 {
            events.push(MouseEvent::Motion(f64::from(dx), f64::from(dy)));
        }
        if motion.action() == MotionAction::Scroll {
            let right = pointer.axis_value(Axis::Hscroll);
            let up = pointer.axis_value(Axis::Vscroll);
            if right != 0.0 || up != 0.0 {
                // winit's wheel moves the content: right is negative.
                events.push(MouseEvent::Wheel(-right, up));
            }
        }
        let buttons = motion.button_state().0;
        for (bit, button) in BUTTONS {
            if (buttons ^ mouse.buttons) & bit != 0 {
                events.push(MouseEvent::Button(button, buttons & bit != 0));
            }
        }
        mouse.buttons = buttons;
        if mouse.events.len() + events.len() <= MOUSE_QUEUE {
            mouse.events.append(&mut events);
        }
        Some(InputStatus::Handled)
    }

    /// The active controller's device id and state, `None` before one was used.
    pub fn pad_state() -> Option<(i32, PadState)> {
        PADS.lock().unwrap_or_else(|e| e.into_inner()).active()
    }

    /// The mouse's events since the last call; the game reads the mouse from the first.
    pub fn take_mouse_events() -> Vec<MouseEvent> {
        let mut mouse = MOUSE.lock().unwrap_or_else(|e| e.into_inner());
        mouse.taken = true;
        std::mem::take(&mut mouse.events)
    }

    /// Whether a physical keyboard's key went down since the last call.
    pub fn keyboard_used() -> bool {
        KEYBOARD_USED.swap(false, Ordering::Relaxed)
    }
}

pub use input::{MouseEvent, keyboard_used, pad_state, take_mouse_events};

/// Android took the captured pointer back while the game held it (StarlingActivity).
static POINTER_LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `StarlingActivity.onPointerCaptureLost`, called on the UI thread.
pub fn note_pointer_capture_lost() {
    POINTER_LOST.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether Android took the captured pointer back since the last call (focus lost, the system's
/// own shortcut).
pub fn pointer_capture_lost() -> bool {
    POINTER_LOST.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Capture the mouse for mouse look. The Java `View.requestPointerCapture` needs the UI-thread
/// Activity helper (`StarlingActivity.capturePointer`); the no-dex APK has no such helper (and
/// VR uses OpenXR controllers/pointers), so safe no-op.
pub fn capture_pointer(_capture: bool) {}

/// A controller's USB vendor id (`InputDevice.getDevice(id).getVendorId()`), framework JNI.
pub fn pad_vendor(device: i32) -> Option<u16> {
    with_activity(|env, _activity| Ok(crate::vr::jni_hooks::pad_vendor(env, device))).flatten()
}

/// A controller's name (`InputDevice.getDevice(id).getName()`), framework JNI.
pub fn pad_name(device: i32) -> Option<String> {
    with_activity(|env, _activity| Ok(crate::vr::jni_hooks::pad_name(env, device))).flatten()
}

/// Vibrate a controller's motors. The Java `InputDevice`/`VibratorManager` bridge is absent in
/// the no-dex APK; safe no-op.
pub fn vibrate_pad(_device: i32, _millis: i32, _strong: i32, _weak: i32) {}

/// The activity, for the event loop (`EventLoopBuilderExtAndroid::with_android_app`).
pub fn android_app() -> AndroidApp {
    current_app().expect("android_main sets the app first")
}

/// The command line the desktop binary would get, without the program name.
pub fn args() -> Vec<String> {
    ARGS.lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

/// The game's command line and environment: `--resources` in the game folder, then
/// `horizon-args.txt` there (written over adb for tests), which may override it: one argument per
/// line, or `NAME=value` for an environment variable (`HORIZON_GPU_CULL=0`, `WGPU_BACKEND=...`).
fn command_line(home: &Path) -> (Vec<String>, Vec<(String, String)>) {
    let mut args = vec![
        "--resources".to_owned(),
        home.join("resources").display().to_string(),
    ];
    let mut env = Vec::new();
    let text = std::fs::read_to_string(home.join("horizon-args.txt")).unwrap_or_default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.split_once('=') {
            Some((name, value))
                if !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
            {
                env.push((name.to_owned(), value.to_owned()))
            }
            _ => args.push(line.to_owned()),
        }
    }
    (args, env)
}

/// A warning in logcat, for the library's entry points (android_lib.rs), which run before the
/// game's logger.
pub fn warn(message: &str) {
    logcat(log::Level::Warn, message);
}

/// The game's console lines in logcat, under the tag `starling`.
pub(crate) fn logcat(level: log::Level, message: &str) {
    use std::ffi::CString;
    let priority = match level {
        log::Level::Error => 6,
        log::Level::Warn => 5,
        log::Level::Info => 4,
        log::Level::Debug => 3,
        log::Level::Trace => 2,
    };
    let tag = c"starling";
    for line in message.lines() {
        let Ok(text) = CString::new(line.replace('\0', " ")) else {
            continue;
        };
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        unsafe { __android_log_write(priority, tag.as_ptr(), text.as_ptr()) };
    }
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

/// bionic's `struct mallinfo`: every field a `size_t`.
#[repr(C)]
struct Mallinfo {
    arena: usize,
    ordblks: usize,
    smblks: usize,
    hblks: usize,
    hblkhd: usize,
    usmblks: usize,
    fsmblks: usize,
    /// Bytes allocated and not freed.
    uordblks: usize,
    fordblks: usize,
    keepcost: usize,
}

unsafe extern "C" {
    fn mallinfo() -> Mallinfo;
    fn dlopen(filename: *const std::ffi::c_char, flags: std::ffi::c_int) -> *mut std::ffi::c_void;
    fn dlsym(
        handle: *mut std::ffi::c_void,
        symbol: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_void;
}

/// The native heap in use (the Stats overlay's `heap`).
fn heap_bytes() -> Option<u64> {
    // SAFETY: mallinfo takes nothing and returns a plain struct.
    Some(unsafe { mallinfo() }.uordblks as u64)
}

/// The NDK's thermal API (AThermal, Android 11; the headroom Android 12), looked up at run time
/// so the library still loads on Android 8.
struct Thermal {
    manager: usize,
    status: Option<unsafe extern "C" fn(usize) -> std::ffi::c_int>,
    headroom: Option<unsafe extern "C" fn(usize, std::ffi::c_int) -> f32>,
}

fn thermal() -> Option<&'static Thermal> {
    static THERMAL: OnceLock<Option<Thermal>> = OnceLock::new();
    THERMAL
        .get_or_init(|| {
            // SAFETY: dlopen and dlsym get NUL-terminated names; each symbol found is cast to the
            // signature the NDK headers give it (thermal.h), and the manager it acquires lives
            // for the process.
            unsafe {
                let lib = dlopen(c"libandroid.so".as_ptr(), 2 /* RTLD_NOW */);
                if lib.is_null() {
                    return None;
                }
                let acquire = dlsym(lib, c"AThermal_acquireManager".as_ptr());
                if acquire.is_null() {
                    return None;
                }
                let acquire: unsafe extern "C" fn() -> usize = std::mem::transmute(acquire);
                let manager = acquire();
                if manager == 0 {
                    return None;
                }
                let symbol = |name: &std::ffi::CStr| {
                    let s = dlsym(lib, name.as_ptr());
                    (!s.is_null()).then_some(s)
                };
                Some(Thermal {
                    manager,
                    status: symbol(c"AThermal_getCurrentThermalStatus")
                        .map(|s| std::mem::transmute(s)),
                    headroom: symbol(c"AThermal_getThermalHeadroom")
                        .map(|s| std::mem::transmute(s)),
                })
            }
        })
        .as_ref()
}

fn thermal_status() -> Option<i32> {
    let t = thermal()?;
    // SAFETY: the function and the manager came from the NDK (`thermal`).
    t.status.map(|f| unsafe { f(t.manager) })
}

fn thermal_headroom() -> Option<f32> {
    let t = thermal()?;
    // SAFETY: as `thermal_status`. The forecast is for 10 s ahead; NaN when asked too often.
    t.headroom
        .map(|f| unsafe { f(t.manager, 10) })
        .filter(|h| h.is_finite())
}

/// Functions of libandroid.so newer than Android 8, looked up at run time like `thermal`.
struct FrameHints {
    /// ADPF's performance hint (Android 13): the manager's session for the render thread.
    create: Option<unsafe extern "C" fn(usize, *const i32, usize, i64) -> usize>,
    manager: usize,
    update: Option<unsafe extern "C" fn(usize, i64) -> std::ffi::c_int>,
    report: Option<unsafe extern "C" fn(usize, i64) -> std::ffi::c_int>,
    /// ANativeWindow_setFrameRate (Android 11).
    set_frame_rate: Option<unsafe extern "C" fn(*mut std::ffi::c_void, f32, i8) -> i32>,
}

fn frame_hints() -> &'static FrameHints {
    static HINTS: OnceLock<FrameHints> = OnceLock::new();
    HINTS.get_or_init(|| {
        // SAFETY: as `thermal`: NUL-terminated names, each symbol cast to its signature in the
        // NDK headers (performance_hint.h, native_window.h); the manager lives for the process.
        unsafe {
            let lib = dlopen(c"libandroid.so".as_ptr(), 2 /* RTLD_NOW */);
            let symbol = |name: &std::ffi::CStr| {
                let s = if lib.is_null() {
                    std::ptr::null_mut()
                } else {
                    dlsym(lib, name.as_ptr())
                };
                (!s.is_null()).then_some(s)
            };
            let manager = symbol(c"APerformanceHint_getManager")
                .map(|f| {
                    std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn() -> usize>(
                        f,
                    )()
                })
                .unwrap_or(0);
            FrameHints {
                create: symbol(c"APerformanceHint_createSession").map(|s| std::mem::transmute(s)),
                manager,
                update: symbol(c"APerformanceHint_updateTargetWorkDuration")
                    .map(|s| std::mem::transmute(s)),
                report: symbol(c"APerformanceHint_reportActualWorkDuration")
                    .map(|s| std::mem::transmute(s)),
                set_frame_rate: symbol(c"ANativeWindow_setFrameRate")
                    .map(|s| std::mem::transmute(s)),
            }
        }
    })
}

unsafe extern "C" {
    fn gettid() -> i32;
    fn _exit(status: std::ffi::c_int) -> !;
}

/// The display's fastest refresh rate, read once from framework `Display.getSupportedModes()`
/// through JNI (0: unknown, no preference).
fn max_refresh_rate() -> f32 {
    static RATE: OnceLock<f32> = OnceLock::new();
    *RATE.get_or_init(|| {
        with_activity(|env, activity| Ok(crate::vr::jni_hooks::max_refresh_rate(env, activity)))
            .unwrap_or(0.0)
    })
}

/// The render thread's hint session, its target, and the window and rate last voted for.
#[derive(Default)]
struct HintState {
    session: usize,
    session_attempted: bool,
    target_ns: i64,
    window: usize,
    voted: f32,
}

thread_local! {
    static HINT_STATE: std::cell::RefCell<HintState> = std::cell::RefCell::default();
}

/// Tell Android about a frame the render thread finished: its CPU time against the time the
/// frame cap allows (ADPF), so the scheduler raises the clock or moves the thread to a bigger
/// core when a tick makes a frame late, rather than following a load average; and the frame
/// cap as the display's refresh rate, so a 60 FPS cap gets a 60 Hz screen (every frame shown
/// as long) instead of a 120 Hz one alternating one and two refreshes. `fps_limit` 260 and up
/// is no cap.
pub fn frame_hint(cpu: std::time::Duration, fps_limit: i32) {
    let hints = frame_hints();
    let cap = (fps_limit < 260).then(|| fps_limit.clamp(10, 240));
    let target_ns = 1_000_000_000 / i64::from(cap.unwrap_or(120));
    HINT_STATE.with_borrow_mut(|state| {
        if !state.session_attempted
            && hints.manager != 0
            && let Some(create) = hints.create
        {
            // Some Android builds expose ADPF but reject sessions. Do not retry every frame.
            state.session_attempted = true;
            // SAFETY: the manager came from APerformanceHint_getManager; one thread id, this one.
            state.session = unsafe {
                let tid = gettid();
                create(hints.manager, &tid, 1, target_ns)
            };
            state.target_ns = target_ns;
        }
        if state.session != 0 {
            // SAFETY: a session this thread created, never closed.
            unsafe {
                if state.target_ns != target_ns
                    && let Some(update) = hints.update
                {
                    update(state.session, target_ns);
                    state.target_ns = target_ns;
                }
                if let Some(report) = hints.report {
                    report(state.session, (cpu.as_nanos() as i64).max(1));
                }
            }
        }
        let Some(set_frame_rate) = hints.set_frame_rate else {
            return;
        };
        let Some(window) = android_app().native_window() else {
            return;
        };
        // No cap: the screen's fastest rate (Android's own choice may stay at 60 Hz).
        let rate = cap.map_or_else(max_refresh_rate, |c| c as f32);
        let ptr = window.ptr().as_ptr() as usize;
        if (state.window, state.voted) != (ptr, rate) {
            // SAFETY: the window is held for the call; 0 is
            // ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_DEFAULT, and a rate of 0 is no preference.
            unsafe { set_frame_rate(ptr as *mut std::ffi::c_void, rate, 0) };
            state.window = ptr;
            state.voted = rate;
        }
    });
}

/// Whether a flat/winit start (`android::main`: launcher or flat game) ran in this process.
/// winit's event loop can only be created once per process, so a second flat start ends the
/// process. VR-first starts use no winit loop, neither read nor set this marker, and may run
/// again in a cached process after Destroy.
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Process-wide start-up state shared by the flat game and the VR-first activity.
pub(crate) struct StartContext {
    pub(crate) private: PathBuf,
    pub(crate) folder: PathBuf,
    pub(crate) home: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) notes: Vec<String>,
    pub(crate) in_game: bool,
    /// The VR-first activity start (`process_preamble(_, true)`), not the flat launcher path.
    pub(crate) vr: bool,
}

/// The process preamble: the game folder, the environment (`HORIZON_HOME`, `HORIZON_PRIVATE`,
/// `horizon-args.txt`'s), the platform hooks and `APP`/`ARGS`. `force_game` starts the game in
/// the game folder directly (the VR-first activity never routes through the 2D launcher).
pub(crate) fn process_preamble(app: AndroidApp, force_game: bool) -> StartContext {
    // winit's event loop is made once a process. Android can start a new activity in a process
    // the game is ending (a restart into a world with other mods did: "EventLoop can't be
    // recreated", reported as a crash): end it at once, and the activity's next start is fresh.
    // Only the flat/winit start uses this marker; a VR-first start creates no winit loop and
    // may restart in a cached process after Destroy.
    let vr = force_game;
    let ordering = std::sync::atomic::Ordering::SeqCst;
    if !vr && STARTED.swap(true, ordering) {
        logcat(
            log::Level::Info,
            "a second flat start in a process the game ran in: ending it",
        );
        // SAFETY: ends the process at once, as the end of the first run does.
        unsafe { _exit(0) }
    }
    VR_FIRST.store(vr, std::sync::atomic::Ordering::Relaxed);
    // A new activity in a cached process starts from clean per-activity state: the previous
    // activity's Destroy flag, mouse/key queues, app handle and args must not leak into it.
    *ACTIVITY_LIFECYCLE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = ActivityLifecycle::new();
    IN_GAME.store(false, std::sync::atomic::Ordering::Relaxed);
    SHOWN_GAME.store(false, std::sync::atomic::Ordering::Relaxed);
    input::reset();
    POINTER_LOST.store(false, std::sync::atomic::Ordering::Relaxed);
    MIRROR_EVENTS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clear();
    crate::telemetry::mark_start();
    // The app's own files: resources, caches, the import inbox, test arguments.
    let private: PathBuf = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp/horizon"));
    let _ = std::fs::create_dir_all(&private);
    let mut notes = Vec::new();
    let folder = game_folder(&private, &mut notes);
    // Horizon Android's launcher, or the game in the instance it chose: one of them a process.
    // The VR activity always starts the game itself in the game folder.
    let (home, in_game) = if force_game {
        (folder.clone(), true)
    } else {
        let chosen = crate::ha_launcher::start(&private, &folder);
        let home = match &chosen {
            crate::ha_launcher::Start::Game(instance) => instance.clone(),
            crate::ha_launcher::Start::Launcher => folder.clone(),
        };
        (home, matches!(chosen, crate::ha_launcher::Start::Game(_)))
    };
    IN_GAME.store(in_game, std::sync::atomic::Ordering::Relaxed);
    // A profile made since `game_folder` looked (the launcher makes its folder): its own folders
    // stay out of the gallery from this start.
    if home != folder && shared_folder().is_some_and(|shared| home.starts_with(&shared)) {
        hide_from_gallery(&home);
    }
    let (args, env) = command_line(&private);
    // SAFETY: no other thread of ours runs yet; the game reads these from its threads afterwards.
    unsafe {
        std::env::set_var("HORIZON_HOME", &home);
        std::env::set_var("HORIZON_PRIVATE", &private);
        for (name, value) in &env {
            std::env::set_var(name, value);
        }
        // Starling is not Horizon: no live count ping to Horizon's telemetry server (and no
        // other sending) unless the test arguments ask; a phone has no Discord to show to.
        for (name, value) in [
            ("HORIZON_TELEMETRY_URL", "off"),
            ("HORIZON_NO_DISCORD", "1"),
        ] {
            if std::env::var_os(name).is_none() {
                std::env::set_var(name, value);
            }
        }
    }
    if let Err(e) = std::env::set_current_dir(&home) {
        logcat(
            log::Level::Error,
            &format!("Horizon: cannot enter {}: {e}", home.display()),
        );
    }
    logging::set_console(logcat);
    crate::system_stats::set_probes(crate::system_stats::Probes {
        heap_bytes,
        thermal_status,
        thermal_headroom,
    });
    crate::platform::set(crate::platform::Hooks {
        open_folder,
        pick_file,
        import_inbox: external_import_inbox,
        clipboard_get,
        clipboard_set,
        open_link,
        seal: seal_secret,
        open: open_secret,
        library_dir,
        asset,
        keep_working,
    });
    horizon_protocol::set_name_servers(dns_servers);
    *ARGS.lock().unwrap_or_else(|poison| poison.into_inner()) = args.clone();
    *APP.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(app);
    StartContext {
        private,
        folder,
        home,
        args,
        env,
        notes,
        in_game,
        vr,
    }
}

/// The game side of the Android preamble, shared by the flat game and the VR-first activity:
/// diagnostics, the chosen GPU driver, the after-log hooks (`put_shader_pack`, `accounts::resume`),
/// the platform install and the wasm std removal. The VR-first start does not read Horizon
/// Android's launcher state or install Starling Visuals.
pub(crate) fn game_preamble(ctx: &StartContext, platform: fn() -> Result<(), String>) {
    if uses_launcher_state(ctx.vr) {
        crate::ha_launcher::game_started(&ctx.folder, &ctx.home);
    }
    if let Err(error) = crate::diagnostics::initialize(
        &ctx.private,
        serde_json::json!({"abi":std::env::consts::ARCH}),
    ) {
        log::warn!("Could not initialize diagnostics: {error}");
    }
    crate::diagnostics::collect_exits(&ctx.private);
    // A chosen custom GPU driver replaces the system's libvulkan before anything loads Vulkan
    // (#470). Its report waits for the log: none runs yet. Captured by this start's after-log
    // hook so a relaunched VR activity in the same process reports its own load.
    let driver_notes = load_custom_driver();
    let args = ctx.args.clone();
    let env = ctx.env.clone();
    let notes = ctx.notes.clone();
    let home = ctx.home.clone();
    let private = ctx.private.clone();
    let vr = ctx.vr;
    crate::entry::set_after_log(move || {
        for (level, message) in &driver_notes {
            log::log!(*level, "{message}");
        }
        log::info!(
            "Horizon: Android, game folder {}, private files {}, arguments {args:?}, environment {env:?}",
            home.display(),
            private.display()
        );
        for note in notes {
            log::info!("{note}");
        }
        // Read from the APK's assets, which the app above opens. Starling Visuals is the flat
        // app's shader pack; the VR-first route leaves it out.
        if !vr {
            crate::preparer::put_shader_pack(&home);
        }
        // The saved Microsoft sign-in renews while the game loads.
        crate::accounts::resume();
        winit::platform::android::set_input_hook(input::hook);
    });
    // The engine's seal, the mods' instrumentation and platform socket, before anything registers.
    if let Err(error) = platform() {
        panic!("Horizon: {error}");
    }
    crate::preparer::remove_wasm_std();
}

/// The process's start-up, from the cdylib's `android_main`: the game folder, the environment
/// (`HORIZON_HOME`, `HORIZON_PRIVATE`, `horizon-args.txt`'s), the platform hooks, then the game as
/// the desktop binary starts it (`entry::start`), and the activity's end.
/// `platform` installs what the engine needs from the platform before it starts, and `start` starts
/// it with the code mods the phone loads (android_lib.rs).
pub fn main(
    app: AndroidApp,
    platform: fn() -> Result<(), String>,
    start: fn(crate::entry::Startup),
) {
    let ctx = process_preamble(app, false);
    if !ctx.in_game {
        // The launcher's log is its own, so the game's last one stays for the diagnostics.
        logging::init(&ctx.private.join("launcher"), "Launcher");
        log::info!(
            "Horizon Android launcher: game folder {}, private files {}",
            ctx.folder.display(),
            ctx.private.display()
        );
        for note in &ctx.notes {
            log::info!("{note}");
        }
        winit::platform::android::set_input_hook(input::hook);
        crate::ha_launcher::run(android_app(), ctx.folder.clone());
        finish_and_exit()
    }
    game_preamble(&ctx, platform);
    start(crate::entry::prepare());
    finish_and_exit()
}

use crate::vr::lifecycle::{ActivityEvents, ActivityLifecycle, ActivityState};

static ACTIVITY_LIFECYCLE: std::sync::Mutex<ActivityLifecycle> =
    std::sync::Mutex::new(ActivityLifecycle::new());

/// One lifecycle transition collected while polling the activity's looper, applied after the
/// poll callback returns so the lifecycle mutex is never held across `poll_events` (whose Java
/// callbacks can block waiting for the native thread).
#[derive(Clone, Copy)]
enum LifecycleMainEvent {
    Destroy,
    Pause,
    Stop,
    Resume,
}

/// Drain every lifecycle and input event currently queued on the activity's looper.
/// `ALooper_pollOnce` returns one event per call, so a single zero-timeout poll could leave
/// `Destroy` behind a `Pause`/`Stop`; poll until the queue reports Timeout (bounded so an
/// endless wake source cannot spin here).
///
/// `MainEvent::InputAvailable` is consumed here because android-activity detaches the
/// `AInputQueue` from the looper until `input_events_iter()` is called: ignoring it would stop
/// future input wake-ups and risk an ANR. Events are drained through the same input hook the
/// winit backend uses, and anything it does not claim is still finished as handled so Android
/// never waits on an unfinished event. Lifecycle transitions are applied in order after each
/// poll, and the mutex is released before polling again.
fn drain_android_activity() {
    let Some(app) = current_app() else {
        return;
    };
    for _ in 0..256 {
        let mut timed_out = false;
        let mut input_available = false;
        let mut lifecycle = Vec::new();
        app.poll_events(Some(std::time::Duration::ZERO), |event| match event {
            PollEvent::Timeout => timed_out = true,
            PollEvent::Wake => {}
            PollEvent::Main(main) => match main {
                MainEvent::Destroy => lifecycle.push(LifecycleMainEvent::Destroy),
                MainEvent::Pause => lifecycle.push(LifecycleMainEvent::Pause),
                MainEvent::Stop => lifecycle.push(LifecycleMainEvent::Stop),
                MainEvent::Resume { .. } => lifecycle.push(LifecycleMainEvent::Resume),
                MainEvent::InputAvailable => input_available = true,
                MainEvent::TerminateWindow { .. } => {
                    // OpenXR owns its own session/swapchain resources; android-activity clears
                    // the ANativeWindow after this callback and no lifecycle state changes.
                }
                MainEvent::SaveState { saver, .. } => {
                    // Worlds and options save themselves; no Android instance state is kept.
                    saver.store(&[]);
                }
                _ => {}
            },
            _ => {}
        });
        if !lifecycle.is_empty() {
            let mut state = ACTIVITY_LIFECYCLE
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            for event in lifecycle {
                match event {
                    LifecycleMainEvent::Destroy => state.destroy(),
                    LifecycleMainEvent::Pause => state.pause(),
                    LifecycleMainEvent::Stop => state.stop(),
                    LifecycleMainEvent::Resume => state.resume(),
                }
            }
        }
        if input_available {
            drain_android_input(&app);
        }
        if timed_out {
            break;
        }
    }
}

/// Drain all queued `AInputEvent`s, re-attaching the InputQueue to the looper for the next
/// wake-up. The controller/mouse hook sees each event first (feeding the pad/mouse state the
/// VR loop polls); touches and keys are acknowledged so they cannot stall the input queue.
fn drain_android_input(app: &AndroidApp) {
    let Ok(mut events) = app.input_events_iter() else {
        return;
    };
    loop {
        let read = events.next(|event| input::hook(event).unwrap_or(InputStatus::Handled));
        if !read {
            break;
        }
    }
}

/// Poll the Android activity and take the lifecycle events since the last call. The VR runtime
/// calls this every frame so Pause/Stop can save and pause, Resume can restore, and Destroy is
/// seen even when it follows other events in the same queue.
pub(crate) fn take_activity_events() -> ActivityEvents {
    drain_android_activity();
    let mut state = ACTIVITY_LIFECYCLE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    state.take_events()
}

/// Current lifecycle state after draining newly queued events (the pending transition summary
/// is kept for [`take_activity_events`]). Used at the loading-to-Game handoff to apply a
/// Pause/Stop that arrived while resources were loading.
pub(crate) fn activity_state() -> ActivityState {
    drain_android_activity();
    ACTIVITY_LIFECYCLE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .state()
}

/// Whether the activity was destroyed (draining queued events first, keeping them pending for
/// [`take_activity_events`]).
pub(crate) fn activity_destroyed() -> bool {
    drain_android_activity();
    ACTIVITY_LIFECYCLE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .state()
        .destroyed
}

/// Whether Android reports the activity as destroyed or finishing, without polling its looper
/// queue. Used before the flat winit fallback, whose EventLoop needs the queued lifecycle
/// events (InitWindow, Resume, Start, Pause, ...) intact.
pub(crate) fn activity_is_finishing() -> bool {
    with_activity(|env, activity| {
        if env.call_method(activity, "isDestroyed", "()Z", &[])?.z()? {
            return Ok(true);
        }
        env.call_method(activity, "isFinishing", "()Z", &[])?.z()
    })
    .unwrap_or(false)
}

/// Drop the finished activity's per-activity state before returning from `android_main` so a
/// cached process can start a fresh VR activity without the previous handles/queues/state.
pub(crate) fn clear_activity_state() {
    *APP.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
    ARGS.lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clear();
    *NATIVE_LIBS_OPENED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = None;
    *ACTIVITY_LIFECYCLE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = ActivityLifecycle::new();
    VR_FIRST.store(false, std::sync::atomic::Ordering::Relaxed);
    IN_GAME.store(false, std::sync::atomic::Ordering::Relaxed);
    SHOWN_GAME.store(false, std::sync::atomic::Ordering::Relaxed);
    input::reset();
    POINTER_LOST.store(false, std::sync::atomic::Ordering::Relaxed);
    MIRROR_EVENTS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clear();
}

/// Process-level end of the game run (performance recording, diagnostics). Always runs for
/// the VR activity, including when the activity is being destroyed and `activity.finish()` JNI
/// must not be called.
pub fn finish_process() {
    crate::performance::stop();
    crate::diagnostics::finish();
}

/// Ends the activity without sleeping or ending the process: used by the VR activity on a
/// normal exit/error, whose `android_main` returns instead so `android-activity` and
/// `onDestroy` can run normally. Calls [`finish_process`] first, then Activity.finish (or, on
/// the flat path only, a launcher restart); if the launcher restart is unavailable in the
/// no-dex APK, finish the activity anyway so `android_main` does not return with a live
/// activity.
pub fn finish_activity() {
    finish_process();
    // The flat launcher's button: the app starts again into the launcher once this process is
    // gone. The VR-first activity never returns to Horizon Android's launcher.
    if uses_launcher_state(VR_FIRST.load(std::sync::atomic::Ordering::Relaxed))
        && crate::ha_launcher::launcher_next()
    {
        let message =
            horizon_client::lang::get_or("starling.restart.launcher", "Opening the launcher…");
        if call_restart(&message) {
            return;
        }
    }
    with_activity(|env, activity| env.call_method(activity, "finish", "()V", &[]).map(drop));
}

/// End the process without calling `finish()` on the activity: used when the flat winit path
/// ran inside the VR activity and the activity was already destroyed. `_exit`, not `exit`, so
/// the C library's exit handlers do not tear down mutexes the app's Java threads still use.
pub(crate) fn end_process() -> ! {
    crate::logging::flush();
    // SAFETY: ends the process at once; the activity is already gone.
    unsafe { _exit(0) }
}

/// End a process that ran the flat winit path: finish the activity (if it is not already
/// destroyed), give Android a moment, then `_exit` because winit cannot make a second
/// EventLoop in the same process. `_exit`, not `exit`, so the C library's exit handlers do not
/// tear down mutexes the app's Java threads (hwui) still use.
pub(crate) fn finish_winit_path() -> ! {
    finish_activity();
    std::thread::sleep(std::time::Duration::from_secs(3));
    // SAFETY: ends the process at once; the log was flushed before.
    unsafe { _exit(0) }
}

/// The end of the game's run, normal or not. Quit leaves the activity alive, and Android starts
/// again an app whose process ends under its top activity, as after a crash: finish it, and its
/// onDestroy ends the process.
pub fn finish_and_exit() -> ! {
    finish_winit_path()
}

/// Shares only a finished diagnostic ZIP through the Java `UpdateProvider` content URI; the
/// no-dex APK has no provider or Java chooser helper, so sharing reports unavailable without
/// throwing.
pub fn share_diagnostic(_name: &str) -> bool {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "Horizon: sharing diagnostics needs the Java provider, unavailable in this NativeActivity build",
    );
    false
}

/// Independent recovery process: only filesystem/JNI diagnostics, never a renderer.
pub fn recovery_report(
    env: &mut jni::JNIEnv<'_>,
    activity: &jni::objects::JObject<'_>,
    private: &Path,
    game: &Path,
    export: bool,
) -> Result<String, String> {
    let (args, _) = command_line(private);
    let value = |flag: &str| {
        args.windows(2).find(|pair| pair[0] == flag).map(|pair| {
            let path = PathBuf::from(&pair[1]);
            if path.is_absolute() {
                path
            } else {
                game.join(path)
            }
        })
    };
    let player = value("--player-dir")
        .or_else(|| value("--home"))
        .unwrap_or_else(|| game.to_path_buf());
    if export {
        // Exit history can be unavailable on an older Android; logs remain exportable.
        if let Err(error) = crate::diagnostics::recovery_exits(private, env, activity) {
            let _ = std::fs::write(
                private.join("performance/android-exits.json"),
                serde_json::json!({"schema":2,"collection_status":"failed","error":error})
                    .to_string(),
            );
        }
        crate::diagnostics::export_from(private, &player)
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
    } else {
        crate::diagnostics::tail(&player.join("logs/latest.log"), 32 * 1024)
            .map(|data| crate::diagnostics::redact(&String::from_utf8_lossy(&data)))
            .map_err(|e| e.to_string())
    }
}

/// Opens the Java `DiagnosticsActivity`; the no-dex APK has no such activity, so this only
/// notes the limitation once (the diagnostics files are already collected in private storage).
pub fn open_recovery() {
    static WARNED: OnceLock<()> = OnceLock::new();
    warn_once(
        &WARNED,
        "Horizon: the diagnostics screen needs the Java activity, unavailable in this NativeActivity build",
    );
}

#[cfg(test)]
mod tests {
    use super::uses_launcher_state;

    #[test]
    fn vr_first_start_skips_launcher_state() {
        assert!(uses_launcher_state(false));
        assert!(!uses_launcher_state(true));
    }
}
