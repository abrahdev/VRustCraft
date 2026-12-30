//! VR-first glue between OpenXR, the wgpu renderer and the game loops.
//!
//! The pure parts live on every target so the pose/projection/input rules have host tests:
//! [`camera`] (stage rig, f64 camera-relative eye views, yaw/pitch sign), [`input`] (frame
//! state over `horizon_xr::input` plus sanitized [`HandPose`]/[`HandPoses`] controller poses)
//! and [`frame`] (the boot/title frame). On Android the [`runtime`] module opens
//! OpenXR through `horizon-xr-gpu`, creates the wgpu device and swapchain and owns their
//! destruction order; [`actions`] adapts Touch Plus OpenXR actions (buttons/axes and
//! left/right `aim`/`grip` pose action spaces) to `horizon_xr::input::VrInputFrame` and
//! [`HandPoses`]; [`android`] is the NativeActivity entry point sharing the flat Android
//! preamble.
//!
//! T1b scope (game/runtime/vr.rs): the resource loader runs without winit while the boot
//! screen is drawn in stereo with `Renderer::new_vr`; the loaded pack builds the real VR
//! renderer and `Game`, and one real `Frame` per XR frame is drawn to both eyes with
//! `Renderer::render_eye_to_view` while `Game::idle` keeps the 20 TPS simulation. Basic input
//! drives head look, movement, rig snap/smooth turn, attack/use, jump/sneak/sprint, pause and
//! inventory/drop through the existing key/mouse mapping routes. Pending for T2/T3/T4: the
//! spatial quad-layer UI/laser (screens and the title are currently drawn in-frame per eye),
//! full locomotion/roomscale/comfort, hand interaction and setup/login; see
//! `docs/vr/INTEGRATION.md`.

use std::path::Path;

use horizon_xr::VrConfig;

pub mod aim;
pub mod camera;
pub mod frame;
pub mod input;
pub mod jni_hooks;
pub mod lifecycle;
pub mod setup;
pub mod tuning;

#[cfg(target_os = "android")]
pub mod actions;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub mod runtime;

#[cfg(target_os = "android")]
pub use actions::VrActions;
#[cfg(target_os = "android")]
pub use android::{android_main, requested};
#[cfg(target_os = "android")]
pub use camera::{EyeView, VrRig};
#[cfg(target_os = "android")]
pub use input::VrInputState;
pub use input::{HandPose, HandPoses};
#[cfg(target_os = "android")]
pub use runtime::VrPlatformState;

#[cfg(target_os = "android")]
mod platform_scope {
    use std::cell::{Cell, RefCell};

    thread_local! {
        static PLATFORM_INFO: RefCell<Option<openxr::AndroidPlatformInfo>> =
            const { RefCell::new(None) };
        static VR_ACTIVE: Cell<bool> = const { Cell::new(false) };
    }

    /// Store the activity's OpenXR platform info on the game thread for the duration of the
    /// VR engine start. Dropped by [`clear_platform_info`] before `android_main` returns.
    pub(crate) fn install(info: openxr::AndroidPlatformInfo) {
        PLATFORM_INFO.with(|slot| *slot.borrow_mut() = Some(info));
    }

    /// Drop the stored OpenXR platform info (and any JNI references it holds).
    pub(crate) fn clear() {
        PLATFORM_INFO.with(|slot| {
            let _ = slot.borrow_mut().take();
        });
    }

    /// Borrow the stored OpenXR platform info. `None` outside a VR activity start.
    pub(crate) fn with<R>(f: impl FnOnce(&openxr::AndroidPlatformInfo) -> R) -> Option<R> {
        PLATFORM_INFO.with(|slot| slot.borrow().as_ref().map(f))
    }

    /// Marks the game thread as running the VR-first activity; `game::run_with` and
    /// `entry::start` route their final loop/error handling accordingly.
    pub(crate) fn set_active(active: bool) {
        VR_ACTIVE.with(|active_cell| active_cell.set(active));
    }

    pub(crate) fn is_active() -> bool {
        VR_ACTIVE.with(|active_cell| active_cell.get())
    }
}

#[cfg(target_os = "android")]
pub(crate) use platform_scope::{
    clear as clear_platform_info, install as install_platform_info, is_active, set_active,
    with as with_platform_info,
};

/// Load `vr.json` from `home`, falling back to [`VrConfig::default`] with a warning when the
/// file is malformed or unreadable.
pub fn load_config(home: &Path) -> VrConfig {
    let path = home.join("vr.json");
    match VrConfig::load_or_default(&path) {
        Ok(mut config) => {
            if config.defaults_revision != Some(horizon_xr::config::VR_DEFAULTS_REVISION) {
                config.migrate_legacy_defaults();
                if path.exists()
                    && let Err(error) = config.save(&path)
                {
                    log::warn!(
                        "VR: could not save migrated defaults to {}: {error}",
                        path.display()
                    );
                }
            }
            log::info!(
                "VR config {}: display_mode={}, eye_resolution_scale={}, world_scale={}, hud_lock={:?}, refresh_hz={}, snap_turn={}deg smooth={}, standing_eye_height={} seated={}, move/turn bindings present",
                path.display(),
                config.display_mode,
                config.eye_resolution_scale,
                config.world_scale,
                config.hud_lock,
                config.refresh_hz,
                config.comfort.snap_turn_degrees,
                config.comfort.smooth_turn,
                config.comfort.standing_eye_height,
                config.comfort.mode.is_seated()
            );
            config
        }
        Err(error) => {
            log::warn!(
                "VR config {} could not be read ({error}); using defaults",
                path.display()
            );
            VrConfig::default()
        }
    }
}
