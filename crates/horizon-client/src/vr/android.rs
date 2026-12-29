//! VR-first NativeActivity entry point.
//!
//! `android_main` in `android_lib.rs` asks [`requested`] whether this activity is the VR
//! activity (the `com.oculus.intent.category.VR` / `org.khronos.openxr.intent.category.IMMERSIVE_HMD`
//! categories, or `HORIZON_VR=1`); if so it calls [`android_main`] here instead of the flat
//! start, keeping the flat path untouched.
//!
//! The VR entry shares the Android process preamble (`android::process_preamble` /
//! `android::game_preamble`) with the flat game — folders, `APP`/`ARGS`, platform hooks,
//! diagnostics, GPU driver and after-log hooks — then runs the engine (`entry::start`), whose
//! `game::run_with` sees the active VR scope and drives the OpenXR loading/Game loop. On
//! `MainEvent::Destroy` nothing calls `finish_and_exit`: the XR resources are released, the
//! stored platform info is dropped and `android_main` returns so `android-activity` can finish
//! the activity; a normal exit or error calls `android::finish_activity` instead of blocking
//! in `onDestroy`.

use winit::platform::android::activity::AndroidApp;

const VR_CATEGORIES: [&str; 2] = [
    "com.oculus.intent.category.VR",
    "org.khronos.openxr.intent.category.IMMERSIVE_HMD",
];

/// The last `HORIZON_VR=...` line of the app's private `horizon-args.txt` (the same file the
/// Android preamble later turns into environment variables). The decision runs before the
/// preamble, so it has to read the file itself to see a test override written over adb.
fn horizon_vr_from_args_text(text: &str) -> Option<String> {
    let mut value = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, setting)) = line.split_once('=')
            && name.trim() == "HORIZON_VR"
        {
            value = Some(setting.trim().to_owned());
        }
    }
    value
}

fn horizon_vr_from_args_file(app: &AndroidApp) -> Option<String> {
    let private = app.internal_data_path()?;
    let text = std::fs::read_to_string(private.join("horizon-args.txt")).ok()?;
    horizon_vr_from_args_text(&text)
}

/// Pure VR-first decision used by [`requested`]:
///
/// 1. runtime `HORIZON_VR` override (`1`/`true`/`vr` forces VR, `0`/`false`/`flat`/`2d` forces
///    flat); an unrecognised value falls through;
/// 2. a VRustCraft VR build (`HORIZON_VR_BUILD=1` at compile time) starts VR-first even when
///    Android's launcher intent omits the VR category;
/// 3. otherwise the activity's intent categories decide.
fn requested_vr(
    override_value: Option<&str>,
    build_vr_default: bool,
    has_vr_category: impl FnOnce() -> bool,
) -> bool {
    if let Some(value) = override_value {
        match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "vr" | "on" => return true,
            "0" | "false" | "no" | "flat" | "2d" | "off" => return false,
            _ => {}
        }
    }
    if build_vr_default {
        true
    } else {
        has_vr_category()
    }
}

/// Whether this activity should start VR-first.
///
/// `HORIZON_VR` overrides detection (`1`/`true`/`vr` forces VR, `0`/`false` forces flat):
/// the app's `horizon-args.txt` setting wins (it is applied over the process environment by
/// the preamble), then the process environment. Without it, a `HORIZON_VR_BUILD=1` build
/// starts VR-first (the Quest library intent may not carry the VR category), and otherwise
/// the activity's intent categories decide. The triggers of a plain flat activity
/// (LAUNCHER only) are never in the VR categories, so the flat start is unchanged.
pub fn requested(app: &AndroidApp) -> bool {
    let override_value =
        horizon_vr_from_args_file(app).or_else(|| std::env::var("HORIZON_VR").ok());
    requested_vr(
        override_value.as_deref(),
        option_env!("HORIZON_VR_BUILD") == Some("1"),
        || activity_has_vr_category(app),
    )
}

fn activity_has_vr_category(app: &AndroidApp) -> bool {
    let vm_ptr = app.vm_as_ptr();
    let activity_ptr = app.activity_as_ptr();
    if vm_ptr.is_null() || activity_ptr.is_null() {
        return false;
    }
    // SAFETY: `vm_ptr` is the activity's live `JavaVM*` (checked non-null above); `from_raw`
    // only wraps it and the JavaVM outlives this call.
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr.cast()) }) else {
        return false;
    };
    // SAFETY: the current game thread is NativeActivity's thread; the guard attaches it to
    // the JVM for this scope and detaches it on drop when it was not attached already.
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    // SAFETY: `activity_ptr` is the activity's live global JNI reference (checked non-null
    // above), valid for the lifetime of the NativeActivity; `JObject::from_raw` borrows it
    // for the JNI calls below and never deletes it.
    let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr.cast()) };
    // A local frame bounds the Intent/category local references on this attached thread; the
    // outer exception check clears anything a failed framework call left pending.
    let result = env.with_local_frame(16, |env| -> jni::errors::Result<bool> {
        let intent = env
            .call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[])?
            .l()?;
        if intent.is_null() {
            return Ok(false);
        }
        for category in VR_CATEGORIES {
            let category = env.new_string(category)?;
            let matched = env
                .call_method(
                    &intent,
                    "hasCategory",
                    "(Ljava/lang/String;)Z",
                    &[jni::objects::JValue::Object(&category)],
                )?
                .z()?;
            if matched {
                return Ok(true);
            }
        }
        Ok(false)
    });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.unwrap_or(false)
}

/// The VR-first `android_main`: the shared Android process preamble, OpenXR platform info and
/// the engine start (whose `game::run_with` takes the VR loading/Game path).
pub fn android_main(
    app: AndroidApp,
    platform: fn() -> Result<(), String>,
    start: fn(crate::entry::Startup),
) {
    let ctx = crate::android::process_preamble(app.clone(), true);
    let vm = app.vm_as_ptr();
    let activity = app.activity_as_ptr();
    if vm.is_null() || activity.is_null() {
        log::error!("VRustCraft: the activity has no JVM/activity pointer");
        crate::android::finish_activity();
        crate::android::clear_activity_state();
        return;
    }
    // Drop any previous start's thread-local platform info/active flag before installing this
    // activity's handle (a cached process can relaunch another VR activity).
    crate::vr::clear_platform_info();
    crate::vr::set_active(false);
    // SAFETY: the JVM and activity pointers are valid for the activity's lifetime; the
    // platform info is moved into the thread-local scope below and dropped by
    // `clear_platform_info` before `android_main` returns, after the XR runtime has been
    // released by `game::run_with`.
    let platform_info = unsafe { openxr::AndroidPlatformInfo::new(vm.cast(), activity.cast()) };
    crate::vr::set_active(true);
    crate::vr::install_platform_info(platform_info);
    crate::android::game_preamble(&ctx, platform);
    // The engine start runs the VR loop (which polls the activity queue for Destroy/Pause/Stop)
    // or, for `display_mode` flat/2d or an OpenXR start failure, the flat winit path (which
    // drains the same activity queue itself). Polling here before that would consume lifecycle
    // events the chosen path still needs.
    start(crate::entry::prepare());
    // A fallback or `display_mode` flat/2d run cleared the VR scope and ran the flat winit
    // EventLoop; its process must end like the flat activity (winit cannot make a second loop).
    let flat_path = !crate::vr::is_active();
    let destroyed = crate::android::activity_destroyed() || crate::android::activity_is_finishing();
    crate::vr::clear_platform_info();
    crate::vr::set_active(false);
    crate::logging::flush();
    drop(ctx);
    drop(app);
    if flat_path {
        if destroyed {
            log::info!("VRustCraft: flat path finished after activity destroy; ending the process");
            crate::android::finish_process();
            crate::android::end_process();
        }
        // Normal flat exit: winit cannot make a second event loop in this process, so end the
        // activity and process exactly as the flat android_main would (without going through
        // the VR entry's `finish_and_exit` call).
        crate::android::finish_winit_path();
    }
    if destroyed {
        // Process cleanup always runs; JNI `activity.finish()` is only for a normal exit.
        // End the process so a later launch starts with fresh process-wide engine state:
        // the runtime environment, hooks, thread pools and graphics statics are initialized
        // once per process and cannot be started a second time in a cached one.
        log::info!("VRustCraft: activity destroyed; resources released, ending the process");
        crate::android::finish_process();
        crate::logging::flush();
        crate::android::end_process();
    } else {
        // Normal exit or error: finish the activity, then end the process for the same
        // single-initialization reason (give the activity finish a moment to reach Android).
        crate::android::finish_activity();
        std::thread::sleep(std::time::Duration::from_millis(300));
        crate::logging::flush();
        crate::android::end_process();
    }
}

#[cfg(test)]
mod tests {
    use super::{horizon_vr_from_args_text, requested_vr};

    #[test]
    fn vr_override_reads_the_last_non_comment_line() {
        let text = "# HORIZON_VR=0\nHORIZON_VR=1\nHORIZON_OTHER=yes\nHORIZON_VR = flat \n";
        assert_eq!(horizon_vr_from_args_text(text).as_deref(), Some("flat"));
        assert_eq!(
            horizon_vr_from_args_text("HORIZON_VR=vr\n"),
            Some("vr".into())
        );
        assert_eq!(horizon_vr_from_args_text("# HORIZON_VR=1\n\n"), None);
        assert_eq!(horizon_vr_from_args_text("HORIZON_VRX=1\n"), None);
        // The value is trimmed here and normalised by requested_vr.
        assert_eq!(
            horizon_vr_from_args_text(" HORIZON_VR =  VR \n"),
            Some("VR".into())
        );
    }

    #[test]
    fn runtime_override_wins_and_invalid_values_fall_through() {
        assert!(requested_vr(Some("1"), false, || false));
        assert!(requested_vr(Some(" VR "), false, || panic!(
            "category must not be read"
        )));
        assert!(!requested_vr(Some("0"), true, || panic!(
            "category must not be read"
        )));
        assert!(!requested_vr(Some("flat"), true, || true));
        assert!(!requested_vr(Some("2d"), true, || true));
        assert!(!requested_vr(Some("off"), true, || true));
        // Unknown override falls through to the build default/category.
        assert!(requested_vr(Some("bogus"), true, || false));
        assert!(requested_vr(Some("bogus"), false, || true));
    }

    #[test]
    fn vr_build_starts_vr_without_launcher_category() {
        assert!(requested_vr(None, true, || panic!(
            "category must not be read"
        )));
        assert!(!requested_vr(None, false, || false));
        assert!(requested_vr(None, false, || true));
    }
}
