//! Docklume: a macOS-style dock for Windows 11.
//!
//! Usage:
//! - `docklume`                     starts the dock (does nothing if already running)
//! - `docklume --quit`              closes the running dock
//! - `docklume --restore`           restores the Windows taskbar
//! - `docklume --autostart on|off`  enables or disables startup with Windows
//! - `docklume --side`              internal: the optional side dock, started by the dock
//! - `docklume --guard <pid>`       internal watchdog process
//! - `docklume --usage-worker`      internal one-shot quota reader

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backbar;
mod banners;
mod bt;
mod deskclock;
mod drop;
mod flight;
mod gfx;
mod guard;
mod layered;
mod menu;
mod macpanel;
mod menubar;
mod net;
mod notecenter;
mod panel_close;
mod scene;
mod side_dock;
mod taskbar_size;
mod native_island;
mod previews;
mod quick;
mod strings;
mod taskbar_hover;
mod taskbar_icons;
mod thumbnails;
mod tray;
mod trayart;

use std::env;

use anyhow::{Context, Result, bail};
use docklume_shell::{autostart, taskbar};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::{
            Threading::CreateMutexW,
            WinRT::{
                CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN},
        },
    },
    core::w,
};

/// Writes why the dock stopped to `crash.log` beside the settings, since a
/// release build has no console. Kept small: it starts over past 64 KB.
fn log_panics() {
    std::panic::set_hook(Box::new(|info| log_line(&info.to_string())));
}

fn log_line(text: &str) {
    use std::io::Write;
    let file = docklume_config::default_path().with_file_name("crash.log");
    let big = std::fs::metadata(&file).is_ok_and(|data| data.len() > 64 * 1024);
    let mut options = std::fs::OpenOptions::new();
    options.create(true);
    if big {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    if let Ok(mut log) = options.open(file) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        let _ = writeln!(log, "{at} {} {text}", env!("CARGO_PKG_VERSION"));
    }
}

fn main() -> Result<()> {
    log_panics();
    let args: Vec<String> = env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["--preview"] => run_dock(),
        [side_dock::FLAG] => run_side_dock(),
        ["--quit"] => {
            app::request_quit();
            side_dock::request_quit();
            Ok(())
        }
        ["--restore-taskbar-size"] => {
            // Uninstalling: the Windows taskbar gets the size it had before Docklume changed it.
            taskbar_size::apply(docklume_config::TaskbarHeight::Windows);
            Ok(())
        }
        ["--restore"] => {
            app::request_quit();
            side_dock::request_quit();
            taskbar::give_back();
            taskbar_icons::restore_all();
            // Also used by the installer before uninstalling: Windows' own
            // notification pop-ups must come back even if no dock is running.
            banners::restore_all();
            Ok(())
        }
        ["--autostart", "on"] => {
            let exe = env::current_exe().context("no se pudo localizar docklume.exe")?;
            Ok(autostart::set(Some(&exe.to_string_lossy()))?)
        }
        ["--autostart", "off"] => Ok(autostart::set(None)?),
        [guard::FLAG, pid] => guard::run(pid.parse().context("pid no válido")?),

        _ => bail!("uso: docklume [--quit | --restore | --autostart on|off]"),
    }
}

fn run_dock() -> Result<()> {
    // SAFETY: The static name is valid; the handle is released when the process exits.
    let _single = unsafe { CreateMutexW(None, false, w!("Local\\Docklume.Dock"))? };
    // SAFETY: Reads the thread's last error immediately after the call.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        eprintln!("docklume: ya hay un dock en marcha");
        return Ok(());
    }

    // SAFETY: Sets DPI awareness and initializes the dispatcher before creating windows.
    let _queue = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // The compositor requires a dispatcher queue on its thread; this also
        // initializes COM, which icon extraction requires.
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };

    // Start the watchdog first so it can restore the taskbar if anything fails later.
    if !preview_mode() {
        // A dock without its watchdog is better than no dock.
        if let Err(error) = guard::spawn().or_else(|_| {
            std::thread::sleep(std::time::Duration::from_millis(500));
            guard::spawn()
        }) {
            log_line(&format!("no watchdog: {error:#}"));
        }
    }
    // On from the first run, repaired if lost; off the UI thread.
    if !preview_mode() {
        std::thread::spawn(autostart::ensure_for_this_program);
    }
    let result = app::run();
    if let Err(error) = &result {
        log_line(&format!("the dock could not run: {error:#}"));
    }
    taskbar_hover::stop();
    // Original taskbar icons come back, except while Windows signs out with
    // Docklume set to start again (see `taskbar::give_back_on_exit`).
    // SAFETY: Read-only system query.
    let signing_out = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 && autostart::is_enabled();
    if !preview_mode() && !signing_out {
        taskbar_icons::restore_all();
    }
    side_dock::stop();
    native_island::stop();
    // Windows' own notification pop-ups come back as soon as Docklume is gone.
    banners::restore_all();
    if !preview_mode() {
        taskbar::give_back_on_exit();
    }
    if result.is_err() && !preview_mode() {
        // Right after sign-in Windows may not be ready for a window yet. A
        // plain error exits with 1, which reads as "End task", so the watchdog
        // would leave the user without a dock until they opened it by hand.
        std::process::exit(guard::FAILED_TO_RUN as i32);
    }
    result
}

/// A reversible visual check that leaves the taskbar and window transitions
/// alone. The side dock runs the same way: it never touches the taskbar,
/// window transitions or the work area.
pub fn preview_mode() -> bool {
    env::args().any(|arg| arg == "--preview") || side_mode()
}

/// This process is the optional side dock (see `side_dock`).
pub fn side_mode() -> bool {
    env::args().any(|arg| arg == side_dock::FLAG)
}

/// The side dock: no watchdog, taskbar, island, menu bar or reserved space.
/// It exits when the main dock does.
fn run_side_dock() -> Result<()> {
    // SAFETY: The static name is valid; the handle is released when the process exits.
    let _single = unsafe { CreateMutexW(None, false, w!("Local\\Docklume.SideDock"))? };
    // SAFETY: Reads the thread's last error immediately after the call.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }
    // SAFETY: Sets DPI awareness and initializes the dispatcher before creating windows.
    let _queue = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    side_dock::follow_parent();
    app::run()
}
