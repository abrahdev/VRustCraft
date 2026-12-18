//! Logcat logging under the tag `VRustCraftProbe` on Android, stderr on the host.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::sync::Once;

struct ProbeLogger;

static LOGGER: ProbeLogger = ProbeLogger;
static INIT: Once = Once::new();

impl log::Log for ProbeLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::LevelFilter::Debug
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = format!("{}", record.args());
        logcat(record.level(), &text);
    }

    fn flush(&self) {}
}

pub fn init() {
    INIT.call_once(|| {
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(log::LevelFilter::Debug);
    });
}

#[cfg(target_os = "android")]
fn logcat(level: log::Level, message: &str) {
    use std::ffi::CString;

    let priority = match level {
        log::Level::Error => 6,
        log::Level::Warn => 5,
        log::Level::Info => 4,
        log::Level::Debug => 3,
        log::Level::Trace => 2,
    };
    let tag = c"VRustCraftProbe";
    for line in message.lines() {
        let Ok(text) = CString::new(line.replace('\0', " ")) else {
            continue;
        };
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        unsafe { __android_log_write(priority, tag.as_ptr(), text.as_ptr()) };
    }
}

#[cfg(target_os = "android")]
#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

#[cfg(not(target_os = "android"))]
fn logcat(level: log::Level, message: &str) {
    if std::env::var_os("RUST_LOG").is_some() || cfg!(debug_assertions) {
        eprintln!("[{level}] {message}");
    }
}
