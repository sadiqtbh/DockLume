//! Hides the Windows taskbar while the dock is active and restores its previous state.
//!
//! Auto-hide (which frees the work area) is combined with making the taskbar
//! window invisible and click-through. `ShowWindow(SW_HIDE)` does not work on
//! Windows 11 because Explorer shows the taskbar again.
//!
//! The original auto-hide setting is saved the first time the taskbar is taken
//! over and deleted only when it is restored. If the dock exits unexpectedly
//! and restarts, its own auto-hide setting is not mistaken for the user's.

use std::{env, fs, mem::size_of, path::PathBuf};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, RECT},
        UI::{
            Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage},
            WindowsAndMessaging::{
                FindWindowExW, FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, LWA_ALPHA,
                SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_TRANSPARENT,
            },
        },
    },
    core::{PCWSTR, w},
};

const PRIMARY: PCWSTR = w!("Shell_TrayWnd");
const SECONDARY: PCWSTR = w!("Shell_SecondaryTrayWnd");
const GHOST_STYLES: isize = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;

fn state_file() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Docklume")
        .join("taskbar-original")
}

/// Hides the taskbar on all monitors.
///
/// Idempotent; can be called again after Explorer restarts or Windows redraws
/// the taskbar.
pub fn take_over() {
    if taskbars().is_empty() {
        // Explorer is not up yet. Reading the setting now would save a wrong
        // "original"; the dock comes back when the taskbar exists.
        return;
    }
    let file = state_file();
    if !file.exists() {
        let original = if autohide_enabled() { "1" } else { "0" };
        if let Some(folder) = file.parent() {
            let _ = fs::create_dir_all(folder);
        }
        if let Err(error) = fs::write(&file, original) {
            // Without a saved value, assume Windows' default: auto-hide disabled.
            eprintln!("docklume: no se pudo guardar el estado de la barra: {error}");
        }
    }
    set_autohide(true);
    for hwnd in taskbars() {
        set_ghost(hwnd, true);
    }
}

/// Whether a taskbar is on screen that `take_over` did not reach: Explorer
/// created it, or put it back as it was, after that call.
#[must_use]
pub fn needs_take_over() -> bool {
    taskbars().into_iter().any(|hwnd| {
        // SAFETY: Read-only query on a window handle.
        unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & GHOST_STYLES != GHOST_STYLES }
    })
}

/// What the dock and its watchdog do when the dock stops: give the taskbar
/// back, except while Windows shuts down, restarts or signs out with Docklume
/// set to start again. Then the taskbar stays auto-hidden for the next
/// sign-in; given back, Windows showed it in full at every start until the
/// dock took it over again. Turning autostart off, quitting or uninstalling
/// still gives it back.
pub fn give_back_on_exit() {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    // SAFETY: Read-only system query.
    let session_ending = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0;
    if session_ending && crate::autostart::is_enabled() {
        return;
    }
    give_back();
}

/// Restores the taskbar to its state before `take_over`. Has no effect if the
/// dock did not take it over.
pub fn give_back() {
    let file = state_file();
    let Ok(original) = fs::read_to_string(&file) else {
        // No saved state; make sure the taskbar is visible anyway.
        for hwnd in taskbars() {
            set_ghost(hwnd, false);
        }
        return;
    };
    for hwnd in taskbars() {
        set_ghost(hwnd, false);
    }
    set_autohide(original.trim() == "1");
    let _ = fs::remove_file(file);
}

fn taskbars() -> Vec<HWND> {
    let mut found = Vec::new();
    // SAFETY: Read-only calls with valid static strings.
    unsafe {
        if let Ok(hwnd) = FindWindowW(PRIMARY, None) {
            found.push(hwnd);
        }
        let mut previous = None;
        while let Ok(hwnd) = FindWindowExW(None, previous, SECONDARY, None) {
            found.push(hwnd);
            previous = Some(hwnd);
        }
    }
    found
}

/// Screen edge a bar sits on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// Where the taskbar window is right now, if it can be found.
pub fn primary_rect() -> Option<RECT> {
    let hwnd = taskbars().first().copied()?;
    let mut rect = RECT::default();
    // SAFETY: `hwnd` comes from FindWindow and `rect` is a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some(rect)
}

/// The band of the screen the taskbar still keeps out of the work area while
/// it is hidden. Windows builds that let the taskbar sit on any edge ignore
/// the request to auto-hide it: the invisible taskbar keeps reserving its
/// band, and the wallpaper shows there above maximized windows.
///
/// `work` is the monitor's work area and `tray` the taskbar's rectangle. The
/// band is only reported when the taskbar lies along a screen edge and the
/// work area really stops short of that edge by at least its thickness (give
/// or take a pixel); a taskbar that did hide (off screen, or a sliver) leaves
/// nothing to cover.
pub fn held_band(screen: RECT, work: RECT, tray: RECT) -> Option<(Side, RECT)> {
    let width = screen.right - screen.left;
    let height = screen.bottom - screen.top;
    let wide = tray.right - tray.left >= width - 2;
    let tall = tray.bottom - tray.top >= height - 2;
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    if wide && !tall && near(tray.top, screen.top) {
        let depth = tray.bottom - screen.top;
        let inset = work.top - screen.top;
        (depth > 2 && inset >= depth - 1)
            .then_some((Side::Top, RECT { bottom: screen.top + inset, ..screen }))
    } else if wide && !tall && near(tray.bottom, screen.bottom) {
        let depth = screen.bottom - tray.top;
        let inset = screen.bottom - work.bottom;
        (depth > 2 && inset >= depth - 1)
            .then_some((Side::Bottom, RECT { top: screen.bottom - inset, ..screen }))
    } else if tall && !wide && near(tray.left, screen.left) {
        let depth = tray.right - screen.left;
        let inset = work.left - screen.left;
        (depth > 2 && inset >= depth - 1)
            .then_some((Side::Left, RECT { right: screen.left + inset, ..screen }))
    } else if tall && !wide && near(tray.right, screen.right) {
        let depth = screen.right - tray.left;
        let inset = screen.right - work.right;
        (depth > 2 && inset >= depth - 1)
            .then_some((Side::Right, RECT { left: screen.right - inset, ..screen }))
    } else {
        None
    }
}

fn appbar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: taskbars().first().copied().unwrap_or_default(),
        ..Default::default()
    }
}

fn autohide_enabled() -> bool {
    let mut data = appbar_data();
    // SAFETY: `data` is a valid APPBARDATA with its size initialized.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    state as u32 & ABS_AUTOHIDE != 0
}

fn set_autohide(enabled: bool) {
    let mut data = appbar_data();
    data.lParam = LPARAM(if enabled { ABS_AUTOHIDE as isize } else { 0 });
    // SAFETY: Same as above.
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

fn set_ghost(hwnd: HWND, ghost: bool) {
    // SAFETY: `hwnd` comes from FindWindow; if the window no longer exists, the calls have no effect.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ghost {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | GHOST_STYLES);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        } else if style & GHOST_STYLES != 0 {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !GHOST_STYLES);
        }
    }
}

#[cfg(test)]
mod band_tests {
    use super::*;

    const SCREEN: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn hidden_taskbar_at_the_top_still_holding_its_band() {
        let work = RECT { top: 72, bottom: 1005, ..SCREEN };
        let tray = RECT { bottom: 72, ..SCREEN };
        assert_eq!(
            held_band(SCREEN, work, tray),
            Some((Side::Top, RECT { bottom: 72, ..SCREEN }))
        );
    }

    #[test]
    fn a_taskbar_that_really_hid_leaves_nothing_to_cover() {
        let work = RECT { bottom: 1005, ..SCREEN };
        let off_screen = RECT { top: -70, bottom: 2, ..SCREEN };
        assert_eq!(held_band(SCREEN, work, off_screen), None);
        let sliver = RECT { top: 1078, ..SCREEN };
        assert_eq!(held_band(SCREEN, work, sliver), None);
    }

    #[test]
    fn side_taskbars_and_odd_shapes() {
        let work = RECT { left: 60, ..SCREEN };
        let tray = RECT { right: 60, ..SCREEN };
        assert_eq!(
            held_band(SCREEN, work, tray),
            Some((Side::Left, RECT { right: 60, ..SCREEN }))
        );
        let floating = RECT { left: 400, top: 1000, right: 1500, bottom: 1080 };
        assert_eq!(held_band(SCREEN, RECT { bottom: 1000, ..SCREEN }, floating), None);
    }
}
