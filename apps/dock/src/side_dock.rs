//! The optional side dock: a second `docklume.exe --side` process that the
//! main dock starts and stops to match `Config::second_dock`. It shares the
//! configuration file, reserves no screen space and shows only while the
//! desktop is in front.

use std::{
    process::{Child, Command},
    sync::Mutex,
    time::{Duration, Instant},
};

use docklume_config::Config;
use docklume_shell::dock_link::SIDE_WINDOW_CLASS;
use windows::Win32::{
    Foundation::{CloseHandle, LPARAM, WPARAM},
    System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE},
};

/// Command-line flag of the side dock process.
pub const FLAG: &str = "--side";
const PARENT_VARIABLE: &str = "DOCKLUME_PARENT_PID";

static CHILD: Mutex<Option<Child>> = Mutex::new(None);

/// Starts or stops the side dock to match the settings. Never from a preview
/// or from the side dock itself.
pub fn configure(config: &Config) {
    if crate::preview_mode() {
        return;
    }
    // It works beside the dock and beside the Windows taskbar.
    if config.second_dock.enabled {
        start();
    } else {
        stop();
    }
}

fn start() {
    let Ok(mut slot) = CHILD.lock() else {
        return;
    };
    if slot
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    {
        return;
    }
    let spawned = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg(FLAG)
            .env(PARENT_VARIABLE, std::process::id().to_string())
            .spawn()
    });
    match spawned {
        Ok(child) => *slot = Some(child),
        Err(error) => eprintln!("Docklume side dock: {error}"),
    }
}

/// Asks the side dock to close (it then removes its windows cleanly) and
/// ends it if it has not after a second.
pub fn stop() {
    request_quit();
    let Ok(mut slot) = CHILD.lock() else {
        return;
    };
    if let Some(mut child) = slot.take() {
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Posts a close request to a running side dock, from any process.
pub fn request_quit() {
    // SAFETY: Looks up a window and posts a message with no associated data.
    unsafe {
        if let Ok(hwnd) = FindWindowW(SIDE_WINDOW_CLASS, None) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// In the side dock: closes it when the main dock that started it exits for
/// any reason, including a crash.
pub fn follow_parent() {
    let Some(pid) = std::env::var(PARENT_VARIABLE)
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
    else {
        return;
    };
    std::thread::spawn(move || {
        // SAFETY: The handle is only waited on and closed here.
        unsafe {
            if let Ok(parent) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(parent, INFINITE);
                let _ = CloseHandle(parent);
            }
        }
        request_quit();
    });
}
