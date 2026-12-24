//! How other Docklume processes talk to the running dock.

use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW},
    },
    core::{PCWSTR, w},
};

pub const DOCK_WINDOW_CLASS: PCWSTR = w!("DocklumeWindow");
/// Window class of the optional side dock (`docklume --side`), a separate
/// process started and stopped by the main dock.
pub const SIDE_WINDOW_CLASS: PCWSTR = w!("DocklumeSideWindow");
/// Name of the registered window message meaning "the configuration file changed".
pub const CONFIG_CHANGED: PCWSTR = w!("Docklume.ConfigChanged");

/// `true` if a dock is running in this session.
#[must_use]
pub fn is_running() -> bool {
    // SAFETY: Read-only window lookup.
    unsafe { FindWindowW(DOCK_WINDOW_CLASS, None).is_ok() }
}

/// Tells the dock, if it is running, to reload its configuration. A window
/// message instead of a file watcher: the dock spends nothing while idle.
pub fn notify_config_changed() {
    notify_class(DOCK_WINDOW_CLASS);
    notify_class(SIDE_WINDOW_CLASS);
}

/// Tells the windows of `class` (the main dock or the side dock), if one is
/// running, to reload the configuration.
pub fn notify_class(class: PCWSTR) {
    // SAFETY: Looks up a window and posts a message without associated data.
    unsafe {
        if let Ok(dock) = FindWindowW(class, None) {
            let message = RegisterWindowMessageW(CONFIG_CHANGED);
            let _ = PostMessageW(Some(dock), message, WPARAM(0), LPARAM(0));
        }
    }
}
