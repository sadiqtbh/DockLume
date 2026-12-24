//! Watchdog process: a minimal second `docklume.exe` that waits for the dock to
//! exit (normally, after a failure, or via End Task) and then restores the
//! Windows taskbar. If the dock crashed, it also starts it again.

use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use docklume_shell::{power, system::set_window_transitions, taskbar, tracker::WindowTracker};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{
        GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN},
};

/// At most this many automatic restarts inside `RESTART_WINDOW`, so a dock
/// that fails at every start does not loop.
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(600);

pub const FLAG: &str = "--guard";

/// The dock's exit code when it could not start or run, as opposed to being
/// closed. In the range of failures, so the watchdog starts it again.
pub const FAILED_TO_RUN: u32 = 0xE000_0D0C;
/// Before starting it again, so three tries are not over in one second while
/// Windows is still signing in.
const RESTART_PAUSE: Duration = Duration::from_secs(3);

/// Starts without a console in its own process group so Ctrl+C in the dock's
/// terminal does not also terminate the watchdog.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

pub fn spawn() -> Result<()> {
    let exe = env::current_exe().context("no se pudo localizar docklume.exe")?;
    Command::new(exe)
        .args([FLAG, &std::process::id().to_string()])
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .context("no se pudo lanzar el proceso guardián")?;
    Ok(())
}

/// Watchdog body: waits for dock process `pid` and restores the taskbar.
pub fn run(pid: u32) -> Result<()> {
    // The watchdog may wait for weeks, so it should not compete for CPU or memory.
    power::run_as_background_process();
    let mut code = 0u32;
    // SAFETY: The handle is closed after the wait.
    unsafe {
        let process = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
        .context("el dock a vigilar ya no existe")?;
        WaitForSingleObject(process, INFINITE);
        let _ = GetExitCodeProcess(process, &mut code);
        let _ = CloseHandle(process);
    }
    // If the dock exited cleanly, it already restored the taskbar; repeating this is harmless.
    taskbar::give_back_on_exit();
    // The same for Windows' own notification pop-ups, if Docklume hid them.
    crate::banners::restore_all();
    // The dock turns off window transitions while it runs (genie effect); if
    // it died without restoring them, do it here.
    for window in WindowTracker::default().list() {
        set_window_transitions(window.hwnd, true);
    }
    // SAFETY: Read-only system query.
    let signing_out = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0;
    if crashed(code) && !signing_out {
        if code == FAILED_TO_RUN {
            std::thread::sleep(RESTART_PAUSE);
        }
        restart_after_crash();
    }
    Ok(())
}

/// Whether an exit code means the dock failed, not that someone closed it.
/// Normal exit is 0 and Task Manager's "End task" is 1.
fn crashed(code: u32) -> bool {
    // Ctrl+C.
    const CONTROL_C: u32 = 0xC000_013A;
    // Seen in real reports: a graphics component ending the process.
    const GRAPHICS_FAULT: u32 = 0x087A;
    (code >= 0xC000_0000 && code != CONTROL_C) || code == GRAPHICS_FAULT
}

/// Records one restart in `file` and says whether it is still within limits.
fn may_restart(file: &Path, now: Duration) -> bool {
    let mut recent: Vec<u64> = fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .filter(|&at| now.as_secs().saturating_sub(at) < RESTART_WINDOW.as_secs())
        .collect();
    if recent.len() >= MAX_RESTARTS {
        return false;
    }
    recent.push(now.as_secs());
    let text: Vec<String> = recent.iter().map(u64::to_string).collect();
    // Without the record the limit cannot be kept, so then do not restart.
    fs::write(file, text.join("\n")).is_ok()
}

fn restart_after_crash() {
    let file = docklume_config::default_path().with_file_name("crash-restarts.txt");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    if !may_restart(&file, now) {
        return;
    }
    if let Ok(exe) = env::current_exe() {
        let _ = Command::new(exe)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_failures_count_as_crashes() {
        assert!(crashed(0xC000_0409) && crashed(0xC000_0005) && crashed(0x087A));
        assert!(crashed(FAILED_TO_RUN));
        assert!(!crashed(0) && !crashed(1) && !crashed(0xC000_013A));
    }

    #[test]
    fn restarts_are_limited_in_time() {
        let file = env::temp_dir().join(format!("docklume-restarts-{}", std::process::id()));
        let _ = fs::remove_file(&file);
        let start = Duration::from_secs(1_000_000);
        for _ in 0..MAX_RESTARTS {
            assert!(may_restart(&file, start));
        }
        assert!(!may_restart(&file, start));
        assert!(may_restart(&file, start + RESTART_WINDOW));
        let _ = fs::remove_file(&file);
    }
}
