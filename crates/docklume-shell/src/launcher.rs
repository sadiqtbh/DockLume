use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use thiserror::Error;
use windows::{
    Win32::{
        Foundation::{CloseHandle, COLORREF, HANDLE, HWND, LPARAM, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{CreateRectRgn, DeleteObject, GetRgnBox, GetWindowRgn},
        },
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::{
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
                KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_A, VK_B, VK_D, VK_ESCAPE, VK_LCONTROL,
                VK_LWIN, VK_N, VK_RETURN, VK_S, VK_TAB, VK_V, VK_W,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GWL_EXSTYLE, GetForegroundWindow,
                GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
                WS_EX_LAYERED,
                GetWindowRect, GetWindowThreadProcessId, HWND_TOP, IsIconic, IsWindowVisible,
                PostMessageW, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow,
                ShowWindowAsync, SwitchToThisWindow, WM_CLOSE,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

#[derive(Debug, Error)]
#[error("no se pudo abrir `{id}` (código {code} del shell)")]
pub struct LaunchError {
    id: String,
    code: isize,
}

/// The dock never takes the focus, so Windows may refuse the foreground to the
/// app it starts and open it behind other windows. The click that asked for it
/// was the dock's, which lets the dock hand that right on.
fn allow_foreground() {
    // SAFETY: No pointers; failure only means Windows keeps its default.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

pub fn open(id: &str) -> Result<(), LaunchError> {
    shell_execute(w!("open"), id)
}

/// Opens `id` as administrator, with the UAC prompt, as the taskbar's
/// "Run as administrator" and Ctrl+Shift+click do.
pub fn open_as_admin(id: &str) -> Result<(), LaunchError> {
    shell_execute(w!("runas"), id)
}

fn shell_execute(verb: PCWSTR, id: &str) -> Result<(), LaunchError> {
    allow_foreground();
    // SAFETY: The strings live for the duration of the call.
    let result =
        unsafe { ShellExecuteW(None, verb, &HSTRING::from(id), None, None, SW_SHOWNORMAL) };
    // ShellExecute returns a value greater than 32 on success.
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(LaunchError {
            id: id.to_owned(),
            code,
        })
    }
}

const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// `true` if files dropped on the dock icon `id` can be handed to that app:
/// a program (`.exe`) or a Microsoft Store app (`shell:AppsFolder\…`).
#[must_use]
pub fn accepts_files(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.ends_with(".exe") || (id.starts_with(APPS_FOLDER) && id.len() > APPS_FOLDER.len())
}

/// Quotes one command-line argument the way the C runtime and
/// `CommandLineToArgvW` read it back. A path ending in a backslash, such as
/// a drive (`C:\`), would otherwise escape the closing quote and swallow the
/// files after it.
fn quote_argument(argument: &str) -> String {
    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    let mut backslashes = 0usize;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            other => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(other);
                backslashes = 0;
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');
    quoted
}

/// Opens `files` with the dock app `app`: a program path, or a Microsoft
/// Store app (`shell:AppsFolder\<AppUserModelID>`), which cannot be started
/// with file arguments and is activated for the files instead. Works whether
/// or not the app is already open.
pub fn open_with(app: &str, files: &[String]) -> Result<(), LaunchError> {
    if files.is_empty() {
        return open(app);
    }
    if let Some(aumid) = app.strip_prefix(APPS_FOLDER) {
        allow_foreground();
        return activate_for_files(aumid, files).map_err(|_| LaunchError {
            id: app.to_owned(),
            code: 0,
        });
    }
    let arguments: Vec<String> = files.iter().map(|file| quote_argument(file)).collect();
    allow_foreground();
    // SAFETY: The strings live for the duration of the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(app),
            &HSTRING::from(arguments.join(" ")),
            None,
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(LaunchError {
            id: app.to_owned(),
            code,
        })
    }
}

/// Asks Windows to open `files` in the packaged app `aumid`, as Explorer's
/// "Open with" does for Store apps.
fn activate_for_files(aumid: &str, files: &[String]) -> windows::core::Result<()> {
    use windows::Win32::{
        System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance},
        UI::Shell::{
            ApplicationActivationManager, IApplicationActivationManager, ILCreateFromPathW,
            ILFree, SHCreateShellItemArrayFromIDLists,
        },
    };
    // SAFETY: Each ID list is created from a live string and freed after the
    // shell item array, which copies them, is built.
    unsafe {
        let lists: Vec<_> = files
            .iter()
            .map(|file| ILCreateFromPathW(&HSTRING::from(file.as_str())))
            .filter(|list| !list.is_null())
            .collect();
        if lists.is_empty() {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG));
        }
        let constant: Vec<_> = lists.iter().map(|&list| list.cast_const()).collect();
        let items = SHCreateShellItemArrayFromIDLists(&constant);
        for list in lists {
            ILFree(Some(list.cast_const()));
        }
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        manager.ActivateForFile(&HSTRING::from(aumid), &items?, w!("open"))?;
        Ok(())
    }
}

/// `true` if the window in front belongs to a program running as
/// administrator (Task Manager, an admin terminal, an installer), or to one
/// the dock cannot even inspect, which is never less privileged.
fn foreground_is_elevated() -> bool {
    // SAFETY: Read-only queries on the foreground window.
    let pid = unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid
    };
    process_is_elevated(pid)
}

/// See [`foreground_is_elevated`].
#[must_use]
pub fn process_is_elevated(pid: u32) -> bool {
    // SAFETY: Read-only queries; both handles are closed before returning.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return true;
        };
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok();
        let _ = CloseHandle(process);
        if !opened {
            return true;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        !read || elevation.TokenIsElevated != 0
    }
}

/// Presses the given keys together and releases them.
///
/// Windows drops simulated input aimed at a program running as administrator
/// (UIPI), so with one in front the Windows key did nothing. In that case the
/// dock first takes the focus itself, which it may because the user just
/// clicked it, and the keys then go to an ordinary process.
fn tap(keys: &[VIRTUAL_KEY]) {
    if foreground_is_elevated() {
        // SAFETY: Looks up the dock's own window and focuses it.
        unsafe {
            if let Ok(dock) = FindWindowW(crate::dock_link::DOCK_WINDOW_CLASS, None) {
                bring_to_front(dock);
            }
        }
    }
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&vk| key(vk, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|&vk| key(vk, KEYEVENTF_KEYUP)))
        .collect();
    // SAFETY: The array lives for the duration of the call.
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Opens the Windows Start menu, exactly as the Windows key does.
pub fn open_start_menu() {
    tap(&[VK_LWIN]);
}

/// Opens the Windows 11 quick settings panel (network, volume, battery): Win+A.
pub fn open_quick_settings() {
    tap(&[VK_LWIN, VK_A]);
}

/// Opens the notification center and calendar: Win+N on Windows 11. Windows
/// 10 keeps notifications in the Action Center, which is Win+A there.
pub fn open_notifications() {
    if crate::system::is_windows_11() {
        tap(&[VK_LWIN, VK_N]);
    } else {
        tap(&[VK_LWIN, VK_A]);
    }
}

/// Windows Search, as the taskbar's search button: Win+S.
pub fn open_search() {
    tap(&[VK_LWIN, VK_S]);
}

/// Task View (open windows and virtual desktops): Win+Tab.
pub fn open_task_view() {
    tap(&[VK_LWIN, VK_TAB]);
}

/// The Widgets board: Win+W.
pub fn open_widgets() {
    tap(&[VK_LWIN, VK_W]);
}

/// The sound output page of quick settings (Windows 11 22H2+): Win+Ctrl+V.
/// Windows 10 has no shortcut for its volume flyout, so it opens the sound
/// page of Settings instead.
pub fn open_sound() {
    fade_panel_in();
    if crate::system::is_windows_11() {
        tap(&[VK_LWIN, VK_LCONTROL, VK_V]);
        // Win+Ctrl+V toggles the page, and a panel the dock hid is still open
        // as far as Windows knows, so the first press can close it: press
        // again when nothing shows up.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(900));
            if quick_settings().is_none() {
                tap(&[VK_LWIN, VK_LCONTROL, VK_V]);
            }
        });
    } else {
        let _ = open("ms-settings:sound");
    }
}

/// Shows the desktop, or brings the windows back: what the taskbar's corner
/// button does (Win+D).
pub fn show_desktop() {
    tap(&[VK_LWIN, VK_D]);
}

/// How long the taskbar takes to put the focus on its notification area.
const HIDDEN_ICONS_DELAY: Duration = Duration::from_millis(250);
/// How long Windows may take to show the flyout after Enter.
const HIDDEN_ICONS_WAIT: Duration = Duration::from_millis(1500);
/// Fading in and out, ease-out; the flyout also slides a few pixels toward
/// its place.
const FLYOUT_FADE_IN: Duration = Duration::from_millis(180);
const FLYOUT_FADE_OUT: Duration = Duration::from_millis(150);
const FLYOUT_SLIDE: i32 = 10;
/// Pause between two frames of the animation, and between two checks of a
/// flyout that is simply open (to keep it in place).
const FLYOUT_FRAME: Duration = Duration::from_millis(8);
const FLYOUT_WATCH: Duration = Duration::from_millis(16);
/// Space between the "^" icon and the flyout, in physical pixels.
const HIDDEN_ICONS_GAP: i32 = 6;
/// The hidden-icons flyout: Windows 11, then Windows 10.
const OVERFLOW_CLASSES: [PCWSTR; 2] = [
    w!("TopLevelWindowForOverflowXamlIsland"),
    w!("NotifyIconOverflowWindow"),
];

/// A thread is opening, showing or closing the flyout.
static FLYOUT_ACTIVE: AtomicBool = AtomicBool::new(false);
/// The flyout was asked to close; its thread fades it out first.
static FLYOUT_CLOSE: AtomicBool = AtomicBool::new(false);

/// Which side of the "^" icon the flyout opens on, away from the dock's edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyoutSide {
    /// Above the icon: a dock on the bottom edge.
    Above,
    /// Below the icon: a dock on the top edge.
    Below,
    /// To the right of the icon: a dock on the left edge.
    RightOf,
    /// To the left of the icon: a dock on the right edge.
    LeftOf,
}

/// The notification area's hidden icons, the taskbar's "^" button: Win+B
/// moves the focus to that button and Enter opens it. The taskbar itself
/// stays invisible while Docklume runs; only its flyout shows. Windows offers
/// no other way: the button is not exposed while the taskbar is hidden. The
/// icons in the flyout are Windows' own, so clicks and menus work as usual.
///
/// A click on "^" while the flyout is open only closes it: Win+B would then
/// move the focus into the flyout and Enter would start its first icon.
///
/// Windows opens the flyout at the bottom right of the screen, above where
/// the taskbar would be, so it is hidden at once, moved next to the dock's
/// "^" icon and faded in there: `anchor` is the middle of the icon's edge
/// that faces the screen's centre, read when the button was clicked.
pub fn open_hidden_icons(anchor: (i32, i32), side: FlyoutSide) {
    if open_overflow().is_some() {
        dismiss_panel();
        return;
    }
    if FLYOUT_ACTIVE.swap(true, Ordering::SeqCst) {
        // Already opening or closing: a second click does nothing.
        return;
    }
    FLYOUT_CLOSE.store(false, Ordering::SeqCst);
    // The rest waits on its own short-lived thread so the dock never sleeps.
    std::thread::spawn(move || {
        run_flyout(anchor, side);
        FLYOUT_ACTIVE.store(false, Ordering::SeqCst);
    });
}

/// `0` to `1`, fast at first and then settling: the ease-out of every dock
/// animation.
fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

/// Opens the flyout, keeps it by the "^" icon while it is open and closes it
/// when asked to or when Windows does.
fn run_flyout(anchor: (i32, i32), side: FlyoutSide) {
    tap(&[VK_LWIN, VK_B]);
    std::thread::sleep(HIDDEN_ICONS_DELAY);
    tap(&[VK_RETURN]);
    let started = Instant::now();
    let flyout = loop {
        if let Some(flyout) = open_overflow() {
            // Invisible before Windows paints it where it first puts it.
            set_alpha(flyout, 0);
            break flyout;
        }
        if started.elapsed() > HIDDEN_ICONS_WAIT {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let slide = FLYOUT_SLIDE * dpi_scale() / 96;
    let toward = |side: FlyoutSide, distance: i32| match side {
        FlyoutSide::Above => (0, distance),
        FlyoutSide::Below => (0, -distance),
        FlyoutSide::RightOf => (-distance, 0),
        FlyoutSide::LeftOf => (distance, 0),
    };
    // Fade and slide in.
    let begin = Instant::now();
    loop {
        let progress = ease_out(begin.elapsed().as_secs_f32() / FLYOUT_FADE_IN.as_secs_f32());
        let offset = toward(side, ((1.0 - progress) * slide as f32).round() as i32);
        keep_near(flyout, anchor, side, offset);
        set_alpha(flyout, (progress * 255.0).round() as u8);
        if progress >= 1.0 || open_overflow().is_none() {
            break;
        }
        std::thread::sleep(FLYOUT_FRAME);
    }
    // Open: hold it in place until it is closed.
    while open_overflow().is_some() {
        if FLYOUT_CLOSE.load(Ordering::SeqCst) {
            let begin = Instant::now();
            loop {
                let progress =
                    ease_out(begin.elapsed().as_secs_f32() / FLYOUT_FADE_OUT.as_secs_f32());
                let offset = toward(side, (progress * slide as f32 * 0.6).round() as i32);
                keep_near(flyout, anchor, side, offset);
                set_alpha(flyout, ((1.0 - progress) * 255.0).round() as u8);
                if progress >= 1.0 {
                    break;
                }
                std::thread::sleep(FLYOUT_FRAME);
            }
            tap(&[VK_ESCAPE]);
            let waited = Instant::now();
            while open_overflow().is_some() && waited.elapsed() < Duration::from_millis(600) {
                std::thread::sleep(Duration::from_millis(5));
            }
            break;
        }
        keep_near(flyout, anchor, side, (0, 0));
        std::thread::sleep(FLYOUT_WATCH);
    }
    // The next time Windows shows it, it must be visible.
    set_alpha(flyout, 255);
}

/// Sets how opaque `window` is, making it a layered window if it is not.
fn set_alpha(window: HWND, alpha: u8) {
    // SAFETY: Changes a window of the same user session; if it no longer
    // exists, the calls fail without further effect.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        if style & WS_EX_LAYERED.0 as isize == 0 {
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
    }
}

/// The scale of the display, as the dots per inch of the system.
fn dpi_scale() -> i32 {
    // SAFETY: No arguments.
    i32::try_from(unsafe { GetDpiForSystem() }).unwrap_or(96)
}

/// The hidden-icons flyout, if it is open.
fn open_overflow() -> Option<HWND> {
    OVERFLOW_CLASSES.iter().find_map(|&class| {
        // SAFETY: Read-only window lookups.
        unsafe {
            FindWindowW(class, None)
                .ok()
                .filter(|&window| IsWindowVisible(window).as_bool())
        }
    })
}

/// Where a flyout of `width` × `height` goes next to `anchor` on `side`,
/// kept inside `screen`.
fn flyout_origin(
    (x, y): (i32, i32),
    side: FlyoutSide,
    (width, height): (i32, i32),
    screen: RECT,
) -> (i32, i32) {
    let keep = |value: i32, low: i32, high: i32| value.clamp(low, high.max(low));
    let across_x = |value: i32| {
        keep(
            value,
            screen.left + HIDDEN_ICONS_GAP,
            screen.right - HIDDEN_ICONS_GAP - width,
        )
    };
    let across_y = |value: i32| {
        keep(
            value,
            screen.top + HIDDEN_ICONS_GAP,
            screen.bottom - HIDDEN_ICONS_GAP - height,
        )
    };
    match side {
        FlyoutSide::Above => (across_x(x - width / 2), y - HIDDEN_ICONS_GAP - height),
        FlyoutSide::Below => (across_x(x - width / 2), y + HIDDEN_ICONS_GAP),
        FlyoutSide::RightOf => (x + HIDDEN_ICONS_GAP, across_y(y - height / 2)),
        FlyoutSide::LeftOf => (x - HIDDEN_ICONS_GAP - width, across_y(y - height / 2)),
    }
}

/// Moves `flyout` (keeping its size) next to `anchor`, inside the primary
/// monitor, shifted by `offset`. Does nothing once it is there.
fn keep_near(flyout: HWND, anchor: (i32, i32), side: FlyoutSide, offset: (i32, i32)) {
    let Some(monitor) = crate::system::primary_monitor() else {
        return;
    };
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid out parameter.
    if unsafe { GetWindowRect(flyout, &mut rect) }.is_err() {
        return;
    }
    let size = (rect.right - rect.left, rect.bottom - rect.top);
    let (left, top) = flyout_origin(anchor, side, size, monitor.screen);
    let (left, top) = (left + offset.0, top + offset.1);
    if (rect.left, rect.top) == (left, top) {
        return;
    }
    // SAFETY: Moves a window of the same user session; its size and
    // z-order stay as Windows set them.
    unsafe {
        let _ = SetWindowPos(
            flyout,
            None,
            left,
            top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// The network panel: the Wi-Fi list of Windows 11 when the connection is
/// wireless or missing, and quick settings (Win+A's panel, opened with its
/// own address because Win+A is not reliable while the taskbar is hidden)
/// for a cable, which has no list of its own.
pub fn open_network(wireless: bool) {
    allow_foreground();
    fade_panel_in();
    let _ = open(if wireless {
        "ms-availablenetworks:"
    } else {
        "ms-actioncenter:controlcenter/&showFooter=true"
    });
}

/// Quick settings, the sound output page and the network list all open in
/// this one shell window, which is hidden, not closed, between uses.
const QUICK_SETTINGS_CLASS: PCWSTR = w!("ControlCenterWindow");
/// The panel's margin inside that window's region, in device-independent
/// pixels: room for its shadow.
const PANEL_MARGIN_TOP: i32 = 9;
const PANEL_MARGIN_RIGHT: i32 = 13;
/// Transparent margin around the hidden-icons flyout, in device-independent
/// pixels.
const FLYOUT_SHADOW_MARGIN: i32 = 18;

/// Where the panel Windows opened from the tray is on screen (the panel
/// itself, without its shadow), or `None` when no such panel is open: quick
/// settings, with its sound and network pages, or the hidden-icons flyout.
#[must_use]
pub fn open_panel() -> Option<RECT> {
    // SAFETY: Read-only window lookups; the out parameters are valid and the
    // region is freed.
    unsafe {
        if let Ok(window) = FindWindowW(QUICK_SETTINGS_CLASS, None)
            && IsWindowVisible(window).as_bool()
        {
            let mut frame = RECT::default();
            GetWindowRect(window, &mut frame).ok()?;
            // The window spans the screen's height; its region is the panel
            // and its shadow.
            let region = CreateRectRgn(0, 0, 0, 0);
            let mut shape = RECT::default();
            let has_shape = GetWindowRgn(window, region).0 != 0 && GetRgnBox(region, &mut shape).0 != 0;
            let _ = DeleteObject(region.into());
            let scale = |value: i32| value * GetDpiForSystem() as i32 / 96;
            let (top, right) = if has_shape {
                (frame.top + shape.top, frame.left + shape.right)
            } else {
                (frame.top, frame.right)
            };
            let mut panel = frame;
            panel.top = top + if has_shape { scale(PANEL_MARGIN_TOP) } else { 0 };
            panel.right = right - if has_shape { scale(PANEL_MARGIN_RIGHT) } else { 0 };
            return Some(panel);
        }
        let flyout = open_overflow()?;
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(
            flyout,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut bounds).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
        // The Windows 11 flyout's window includes a transparent margin for its
        // shadow; the panel itself is inside it.
        if FindWindowW(OVERFLOW_CLASSES[0], None).ok() == Some(flyout) {
            let margin = FLYOUT_SHADOW_MARGIN * GetDpiForSystem() as i32 / 96;
            bounds.left += margin;
            bounds.right -= margin;
            bounds.top += margin;
            bounds.bottom -= margin;
        }
        Some(bounds)
    }
}

/// Closes the panel that is open. Quick settings opened from the dock never
/// takes the keyboard focus, so Esc would not reach it: it is faded out and
/// hidden, which is what Windows does when it closes. The hidden icons are
/// faded out by their own thread.
pub fn dismiss_panel() {
    if FLYOUT_ACTIVE.load(Ordering::SeqCst) && open_overflow().is_some() {
        FLYOUT_CLOSE.store(true, Ordering::SeqCst);
    } else if let Some(panel) = quick_settings() {
        if !PANEL_BUSY.swap(true, Ordering::SeqCst) {
            let raw = panel.0 as isize;
            std::thread::spawn(move || {
                let panel = HWND(raw as *mut _);
                fade_alpha(panel, 1.0, 0.0, FLYOUT_FADE_OUT);
                // SAFETY: Hides a window of the same user session, as
                // Windows itself does when the panel closes.
                unsafe {
                    let _ = ShowWindow(panel, SW_HIDE);
                }
                // The next time Windows shows it, it must be visible.
                set_alpha(panel, 255);
                PANEL_BUSY.store(false, Ordering::SeqCst);
            });
        }
    } else {
        tap(&[VK_ESCAPE]);
    }
}

/// A panel is fading in or out.
static PANEL_BUSY: AtomicBool = AtomicBool::new(false);

/// Quick settings, if it is on screen.
fn quick_settings() -> Option<HWND> {
    // SAFETY: Read-only window lookups.
    unsafe {
        FindWindowW(QUICK_SETTINGS_CLASS, None)
            .ok()
            .filter(|&window| IsWindowVisible(window).as_bool())
    }
}

/// Fades `window` from opacity `from` to `to` (each `0` to `1`), ease-out.
fn fade_alpha(window: HWND, from: f32, to: f32, duration: Duration) {
    let begin = Instant::now();
    loop {
        let progress = ease_out(begin.elapsed().as_secs_f32() / duration.as_secs_f32());
        let value = from + (to - from) * progress;
        set_alpha(window, (value * 255.0).round() as u8);
        if progress >= 1.0 {
            break;
        }
        std::thread::sleep(FLYOUT_FRAME);
    }
}

/// Fades quick settings in once Windows shows it, unless it was open already.
fn fade_panel_in() {
    if quick_settings().is_some() || PANEL_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let started = Instant::now();
        while started.elapsed() < HIDDEN_ICONS_WAIT * 2 {
            if let Some(panel) = quick_settings() {
                // Invisible before Windows paints it, then eased in.
                set_alpha(panel, 0);
                fade_alpha(panel, 0.0, 1.0, FLYOUT_FADE_IN);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        PANEL_BUSY.store(false, Ordering::SeqCst);
    });
}

pub fn reveal(path: &str) -> Result<(), LaunchError> {
    let arguments = HSTRING::from(format!("/select,\"{path}\""));
    allow_foreground();
    // SAFETY: The strings live for the duration of the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            &arguments,
            None,
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(LaunchError {
            id: path.to_owned(),
            code,
        })
    }
}

/// Asks the windows to close, as the close button does; each app can prompt
/// the user to save changes.
pub fn close(windows: &[isize]) {
    for &hwnd in windows {
        // SAFETY: Only a message is sent; if the window no longer exists, the call has no effect.
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Brings an app's windows to the foreground. `windows` is ordered from front
/// to back; the first window receives focus.
///
/// If all windows are minimized, restores only the first one, as macOS does.
pub fn activate(windows: &[isize]) {
    let handles = || windows.iter().map(|&raw| HWND(raw as *mut _));
    // SAFETY: These operations target other windows; calls on a window that no
    // longer exists fail without further effect.
    unsafe {
        // Process from back to front to preserve their relative order.
        for hwnd in handles().rev().filter(|&hwnd| !IsIconic(hwnd).as_bool()) {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        let Some(front) = handles()
            .find(|&hwnd| !IsIconic(hwnd).as_bool())
            .or_else(|| handles().next())
        else {
            return;
        };
        if IsIconic(front).as_bool() {
            let _ = ShowWindow(front, SW_RESTORE);
            // Windows refuses ShowWindow on an app running as administrator
            // (Task Manager, for one). SwitchToThisWindow, what Alt+Tab uses,
            // restores it anyway and also brings it to the front.
            if IsIconic(front).as_bool() {
                SwitchToThisWindow(front, true);
            }
        }
        bring_to_front(front);
    }
}

/// Gives `hwnd` the focus. Windows only lets the process that received the
/// last input do this; when it refuses (the click was some time ago, or
/// another app grabbed the input since), an empty mouse input makes the dock
/// that process again, and the second attempt succeeds.
unsafe fn bring_to_front(hwnd: HWND) {
    // SAFETY: Calls on another window; they fail without effect if it is gone.
    unsafe {
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        let nudge = INPUT {
            r#type: INPUT_MOUSE,
            ..Default::default()
        };
        SendInput(&[nudge], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Minimizes an app's windows, as clicking the active app's taskbar button
/// does. Asynchronous, so an app that is not responding cannot block the dock.
pub fn minimize(windows: &[isize]) {
    for &raw in windows {
        let hwnd = HWND(raw as *mut _);
        // SAFETY: Calls on another window; they fail without effect if it is gone.
        unsafe {
            if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            }
        }
    }
}

#[cfg(test)]
mod flyout_tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn ease_out_should_start_fast_and_settle_at_one() {
        assert!(ease_out(0.0).abs() < f32::EPSILON);
        assert!((ease_out(1.0) - 1.0).abs() < f32::EPSILON);
        assert!(ease_out(0.5) > 0.8);
        assert!((ease_out(2.0) - 1.0).abs() < f32::EPSILON);
        assert!(ease_out(0.3) < ease_out(0.4));
    }

    #[test]
    fn flyout_should_open_above_a_bottom_icon_and_stay_on_screen() {
        let (x, y) = flyout_origin((1500, 1040), FlyoutSide::Above, (200, 100), SCREEN);
        assert_eq!((x, y), (1400, 1040 - HIDDEN_ICONS_GAP - 100));
        // Next to the right edge it is pulled back inside.
        let (x, _) = flyout_origin((1915, 1040), FlyoutSide::Above, (200, 100), SCREEN);
        assert_eq!(x, 1920 - HIDDEN_ICONS_GAP - 200);
    }

    #[test]
    fn flyout_should_open_beside_icons_of_side_docks() {
        let (x, y) = flyout_origin((60, 500), FlyoutSide::RightOf, (200, 100), SCREEN);
        assert_eq!((x, y), (60 + HIDDEN_ICONS_GAP, 450));
        let (x, _) = flyout_origin((1860, 500), FlyoutSide::LeftOf, (200, 100), SCREEN);
        assert_eq!(x, 1860 - HIDDEN_ICONS_GAP - 200);
        let (_, y) = flyout_origin((60, 1075), FlyoutSide::RightOf, (200, 100), SCREEN);
        assert_eq!(y, 1080 - HIDDEN_ICONS_GAP - 100);
    }

    #[test]
    fn flyout_should_open_below_an_icon_of_a_top_dock() {
        let (x, y) = flyout_origin((960, 70), FlyoutSide::Below, (200, 100), SCREEN);
        assert_eq!((x, y), (860, 70 + HIDDEN_ICONS_GAP));
    }
}

#[cfg(test)]
mod drop_tests {
    use super::{accepts_files, quote_argument};

    #[test]
    fn quote_argument_should_keep_plain_paths() {
        assert_eq!(quote_argument(r"C:\Users\me\a b.txt"), r#""C:\Users\me\a b.txt""#);
    }

    #[test]
    fn quote_argument_should_double_a_trailing_backslash() {
        assert_eq!(quote_argument(r"C:\"), r#""C:\\""#);
        assert_eq!(quote_argument(r"D:\Photos\"), r#""D:\Photos\\""#);
    }

    #[test]
    fn accepts_files_should_take_programs_and_store_apps() {
        assert!(accepts_files(r"c:\program files\app\app.exe"));
        assert!(accepts_files(r"C:\Apps\Tool.EXE"));
        assert!(accepts_files(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!accepts_files(r"shell:AppsFolder\"));
        assert!(!accepts_files("docklume:start"));
    }
}
