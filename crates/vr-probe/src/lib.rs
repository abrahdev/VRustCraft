//! VRustCraft OpenXR probe: a "hello VR" NativeActivity for Meta Quest 3.
//!
//! The Android entry point (`android_main`) takes the JavaVM and Activity pointers from the
//! `AndroidApp` that winit's `android-native-activity` glue hands us, then drives an OpenXR +
//! raw Vulkan 1.1 multiview session in this thread. No winit event loop is created; rendering is
//! entirely OpenXR swapchain images.

mod app;
mod logging;

/// Android NativeActivity entry point (android-activity's `android_main`).
///
/// android-activity declares this function with the Rust ABI (`extern "Rust"`), matching
/// `crates/horizon-android` and `crates/horizon-client/src/android_lib.rs`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "Rust" fn android_main(app: winit::platform::android::activity::AndroidApp) {
    logging::init();

    // SAFETY: NativeActivity owns the JVM and activity for the lifetime of this thread; the
    // OpenXR loader only keeps these pointers for XR_KHR_loader_init_android and
    // XR_KHR_android_create_instance during the session.
    let platform_info = unsafe {
        openxr::AndroidPlatformInfo::new(app.vm_as_ptr().cast(), app.activity_as_ptr().cast())
    };

    if let Err(error) = app::run(&platform_info) {
        log::error!("VRustCraft probe failed: {error}");
    }
}
