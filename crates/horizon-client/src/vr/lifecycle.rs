//! Pure Android activity lifecycle folding shared by the VR runtime and its host tests.
//!
//! Events arrive in queue order. Transitions are folded in that order into both the current
//! state and the pending event summary so the last state wins: `Pause`/`Stop` clear `resumed`,
//! and `Resume` clears `paused`/`stopped`. Without this, a queued `Resume` followed by `Pause`
//! would leave a caller pausing and then immediately resuming.

/// Which display path the VR activity starts: the OpenXR VR-first path, or the flat winit
/// path when `vr.json` selects `display_mode: "flat"` / `"2d"` (or the runtime falls back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayRoute {
    Vr,
    Flat,
}

/// Pure `display_mode` decision for tests; sanitized configs only hold `"vr"`, `"flat"` or
/// `"2d"`, while unknown/empty values stay on the VR-first default.
pub fn display_route(display_mode: &str) -> DisplayRoute {
    match display_mode.trim().to_ascii_lowercase().as_str() {
        "flat" | "2d" => DisplayRoute::Flat,
        _ => DisplayRoute::Vr,
    }
}

/// Lifecycle transitions drained from the Android activity queue since the caller last took them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivityEvents {
    pub destroyed: bool,
    pub paused: bool,
    pub stopped: bool,
    pub resumed: bool,
}

/// Current activity lifecycle state, independent of which transitions were already taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivityState {
    pub destroyed: bool,
    pub paused: bool,
}

/// Lifecycle state machine for the VR activity (host-testable).
#[derive(Clone, Copy, Debug)]
pub struct ActivityLifecycle {
    destroyed: bool,
    paused: bool,
    pending: ActivityEvents,
}

impl Default for ActivityLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityLifecycle {
    pub const fn new() -> Self {
        Self {
            destroyed: false,
            paused: false,
            pending: ActivityEvents {
                destroyed: false,
                paused: false,
                stopped: false,
                resumed: false,
            },
        }
    }

    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.pending.destroyed = true;
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.pending.paused = true;
        self.pending.resumed = false;
    }

    pub fn stop(&mut self) {
        self.paused = true;
        self.pending.paused = true;
        self.pending.stopped = true;
        self.pending.resumed = false;
    }

    pub fn resume(&mut self) {
        self.paused = false;
        self.pending.resumed = true;
        self.pending.paused = false;
        self.pending.stopped = false;
    }

    /// Take the transition summary since the last call (transitions stay folded in order).
    pub fn take_events(&mut self) -> ActivityEvents {
        std::mem::take(&mut self.pending)
    }

    pub fn state(&self) -> ActivityState {
        ActivityState {
            destroyed: self.destroyed,
            paused: self.paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_then_pause_keeps_the_last_state() {
        let mut lifecycle = ActivityLifecycle::new();
        lifecycle.resume();
        lifecycle.pause();
        let events = lifecycle.take_events();
        assert!(events.paused);
        assert!(!events.resumed);
        assert!(!events.stopped);
        assert!(lifecycle.state().paused);
        // A second take is empty until another event arrives.
        assert_eq!(lifecycle.take_events(), ActivityEvents::default());
        assert!(lifecycle.state().paused);
    }

    #[test]
    fn pause_and_stop_then_resume_clears_pause() {
        let mut lifecycle = ActivityLifecycle::new();
        lifecycle.pause();
        lifecycle.resume();
        let events = lifecycle.take_events();
        assert!(events.resumed);
        assert!(!events.paused);
        assert!(!events.stopped);
        assert!(!lifecycle.state().paused);

        lifecycle.stop();
        lifecycle.resume();
        let events = lifecycle.take_events();
        assert!(events.resumed);
        assert!(!events.paused);
        assert!(!events.stopped);
        assert!(!lifecycle.state().paused);
    }

    #[test]
    fn stop_sets_paused_and_stopped_and_destroy_is_sticky() {
        let mut lifecycle = ActivityLifecycle::new();
        lifecycle.stop();
        let events = lifecycle.take_events();
        assert!(events.paused && events.stopped && !events.resumed);
        assert!(lifecycle.state().paused);
        lifecycle.destroy();
        assert!(lifecycle.state().destroyed);
        assert!(lifecycle.take_events().destroyed);
        assert!(lifecycle.state().destroyed);
    }

    #[test]
    fn pending_transitions_fold_across_takes() {
        let mut lifecycle = ActivityLifecycle::new();
        lifecycle.resume();
        // Pause arrives before the caller takes the Resume transition.
        lifecycle.pause();
        let events = lifecycle.take_events();
        assert!(events.paused && !events.resumed);

        lifecycle.pause();
        let _ = lifecycle.take_events();
        lifecycle.resume();
        let events = lifecycle.take_events();
        assert!(events.resumed && !events.paused);
        assert!(!lifecycle.state().paused);
    }

    #[test]
    fn display_mode_chooses_vr_or_flat_path() {
        assert_eq!(display_route("vr"), DisplayRoute::Vr);
        assert_eq!(display_route(" VR "), DisplayRoute::Vr);
        assert_eq!(display_route("unknown"), DisplayRoute::Vr);
        assert_eq!(display_route("vr"), DisplayRoute::Vr);
        assert_eq!(display_route("flat"), DisplayRoute::Flat);
        assert_eq!(display_route("2d"), DisplayRoute::Flat);
        assert_eq!(display_route(" FLAT "), DisplayRoute::Flat);
    }
}
