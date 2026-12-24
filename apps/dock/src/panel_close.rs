//! A small close button for the panels Windows opens from the tray: quick
//! settings (with its sound and network pages) and the hidden-icons flyout.
//! Those panels are Windows' own and cannot be changed, so the button is a
//! window of the dock, drawn in the dock's look, that sits at the top right
//! corner of the panel while it is open and fades in and out with it.
//!
//! Esc and a click outside the panel close it too: Windows does not do that
//! for a panel the dock opened, since it never takes the keyboard focus. While
//! a panel is open, two hooks only look at Esc and at mouse clicks, never
//! change them.
//!
//! Nothing runs until a tray click calls [`watch`]; the timer and the hooks
//! stop once the panel has closed, so it costs nothing while idle.

use std::{
    cell::RefCell,
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
            ReleaseDC, SelectObject,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE},
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DefWindowProcW, GetWindowRect, HHOOK, HTCLIENT,
                HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, KillTimer, LoadCursorW, MSLLHOOKSTRUCT,
                PostMessageW, RegisterClassW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
                WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_SHOWWINDOW, SetTimer, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WM_TIMER, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

use docklume_shell::launcher;

const MOUSE_LEAVE: u32 = 0x02A3;
const MA_NOACTIVATE: isize = 3;
const TIMER: usize = 1;
/// Posted by the hooks: Esc, or a click outside the panel.
const DISMISS: u32 = WM_APP + 1;
/// Frame of the fade, and the slower pace while nothing moves.
const FRAME_MS: u32 = 16;
const IDLE_MS: u32 = 60;
/// Ease-out fade of the button, like the dock's other animations.
const FADE: Duration = Duration::from_millis(170);
/// How long to wait for the panel to show up after a tray click.
const GIVE_UP: Duration = Duration::from_millis(3500);
/// Button size, space above the panel and slide, in device-independent pixels.
const SIZE_DIP: i32 = 26;
const GAP_DIP: i32 = 6;
const SLIDE_DIP: i32 = 6;

#[derive(Default)]
struct State {
    window: Option<HWND>,
    light: bool,
    hover: bool,
    /// The panel was seen open since the last tray click.
    seen: bool,
    /// The button was clicked: it stays hidden until the panel is gone.
    dismissed: bool,
    watching_since: Option<Instant>,
    /// Where the panel was when last seen, for fading out.
    panel: Option<RECT>,
    /// How visible the button is, `0` to `1`, and where that is heading.
    value: f32,
    from: f32,
    target: f32,
    moved_at: Option<Instant>,
    /// What is drawn now, to draw again only when it changes.
    drawn: Option<(i32, bool, bool)>,
    fast: bool,
    /// The keyboard and mouse hooks, while a panel is open.
    hooks: Option<(HHOOK, HHOOK)>,
    /// Where the button is, for the mouse hook.
    button: Option<RECT>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// `0` to `1`, fast at first and then settling.
fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

/// Starts following the panel that a tray click is opening. `light` is the
/// dock's theme.
pub fn watch(light: bool) {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.light = light;
        state.seen = false;
        state.dismissed = false;
        state.watching_since = Some(Instant::now());
        if state.window.is_none() {
            state.window = create_window();
        }
        state.window
    });
    if let Some(window) = window {
        // SAFETY: The window belongs to this thread.
        unsafe { SetTimer(Some(window), TIMER, FRAME_MS, None) };
        STATE.with(|state| state.borrow_mut().fast = true);
    }
}

fn create_window() -> Option<HWND> {
    // SAFETY: Registers a class and creates a window for this thread, which
    // runs the dock's message loop.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = w!("DocklumePanelClose");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
            lpszClassName: class,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            w!("Docklume"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

unsafe extern "system" fn wndproc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),
        WM_MOUSEMOVE => {
            let changed = STATE.with(|state| {
                let mut state = state.borrow_mut();
                !std::mem::replace(&mut state.hover, true)
            });
            if changed {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                // SAFETY: `track` is valid for the call.
                let _ = unsafe { TrackMouseEvent(&mut track) };
                restart_timer(window);
            }
            LRESULT(0)
        }
        MOUSE_LEAVE => {
            STATE.with(|state| state.borrow_mut().hover = false);
            restart_timer(window);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            dismiss(window);
            LRESULT(0)
        }
        DISMISS => {
            // Only while the panel is open and not already closing.
            let open = STATE.with(|state| {
                let state = state.borrow();
                state.panel.is_some() && state.target > 0.0 && !state.dismissed
            });
            if open {
                dismiss(window);
            }
            LRESULT(0)
        }
        WM_TIMER if w.0 == TIMER => {
            tick(window);
            LRESULT(0)
        }
        _ => {
            // SAFETY: Default handling of a message of this window.
            unsafe { DefWindowProcW(window, message, w, l) }
        }
    }
}

/// Closes the panel, as the button does.
fn dismiss(window: HWND) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.dismissed = true;
        state.hover = false;
    });
    launcher::dismiss_panel();
    restart_timer(window);
}

/// Closes the panel that is open, from a tray click on its own item.
pub fn close() {
    let window = STATE.with(|state| state.borrow().window);
    if let Some(window) = window {
        dismiss(window);
    } else {
        launcher::dismiss_panel();
    }
}

fn restart_timer(window: HWND) {
    STATE.with(|state| state.borrow_mut().fast = true);
    // SAFETY: The window belongs to this thread.
    unsafe { SetTimer(Some(window), TIMER, FRAME_MS, None) };
}

/// One step: follow the panel, fade towards what it needs, draw.
fn tick(window: HWND) {
    let panel = launcher::open_panel();
    let now = Instant::now();
    let (value, panel, light, hover, done, stable) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(panel) = panel {
            state.seen = true;
            state.panel = Some(panel);
        } else if state.seen {
            state.dismissed = false;
        }
        let want = if panel.is_some() && !state.dismissed { 1.0 } else { 0.0 };
        if (want - state.target).abs() > f32::EPSILON {
            state.from = state.value;
            state.target = want;
            state.moved_at = Some(now);
        }
        let progress = state
            .moved_at
            .map_or(1.0, |at| (now - at).as_secs_f32() / FADE.as_secs_f32());
        let eased = ease_out(progress);
        state.value = state.from + (state.target - state.from) * eased;
        if progress >= 1.0 {
            state.value = state.target;
        }
        let waited = state.watching_since.is_some_and(|since| now - since > GIVE_UP);
        // The sound panel can show, hide and show again as Windows settles
        // it, so the button keeps watching for a few seconds after a click.
        let done = state.value <= 0.0 && state.target <= 0.0 && panel.is_none() && waited;
        let stable = progress >= 1.0;
        (state.value, state.panel, state.light, state.hover, done, stable)
    });
    match panel {
        Some(panel) if value > 0.0 => draw(window, panel, value, light, hover),
        _ => hide(window),
    }
    let mut button = RECT::default();
    // SAFETY: Reads the rectangle of this thread's window.
    let button = unsafe { GetWindowRect(window, &mut button) }.ok().map(|()| button);
    let open = panel.is_some();
    set_hooks(window, open);
    STATE.with(|state| state.borrow_mut().button = button);
    if done {
        // SAFETY: The window belongs to this thread.
        unsafe {
            let _ = KillTimer(Some(window), TIMER);
        }
        set_hooks(window, false);
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.watching_since = None;
            state.panel = None;
            state.seen = false;
        });
        return;
    }
    let idle = stable;
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let fast = !idle;
        if fast != state.fast {
            state.fast = fast;
            // SAFETY: The window belongs to this thread.
            unsafe { SetTimer(Some(window), TIMER, if fast { FRAME_MS } else { IDLE_MS }, None) };
        }
    });
}

/// Looks at Esc and at clicks while a panel is open.
fn set_hooks(window: HWND, on: bool) {
    let installed = STATE.with(|state| state.borrow().hooks.is_some());
    if on == installed {
        return;
    }
    if on {
        // SAFETY: The hooks only post a message to the dock's own window and
        // always pass the event on; they are removed when the panel closes.
        let hooks = unsafe {
            let instance: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(|module| module.into());
            (
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), instance, 0),
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), instance, 0),
            )
        };
        if let (Ok(key), Ok(mouse)) = hooks {
            STATE.with(|state| state.borrow_mut().hooks = Some((key, mouse)));
        }
        let _ = window;
    } else if let Some((key, mouse)) = STATE.with(|state| state.borrow_mut().hooks.take()) {
        // SAFETY: Both hooks were installed by this thread.
        unsafe {
            let _ = UnhookWindowsHookEx(key);
            let _ = UnhookWindowsHookEx(mouse);
        }
    }
}

/// Asks the dock's panel window to dismiss the panel.
fn post_dismiss() {
    let window = STATE.with(|state| state.try_borrow().ok().and_then(|state| state.window));
    if let Some(window) = window {
        // SAFETY: A message to a window of this thread.
        unsafe {
            let _ = PostMessageW(Some(window), DISMISS, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn key_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: For these messages `l` points to a `KBDLLHOOKSTRUCT`.
        let key = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(VK_ESCAPE.0) {
            post_dismiss();
        }
    }
    // SAFETY: Passes the event on, untouched.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
        // SAFETY: For these messages `l` points to a `MSLLHOOKSTRUCT`.
        let point = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) }.pt;
        let outside = STATE.with(|state| {
            let Ok(state) = state.try_borrow() else {
                return false;
            };
            let inside = |rect: Option<RECT>| {
                rect.is_some_and(|rect| {
                    (rect.left..rect.right).contains(&point.x)
                        && (rect.top..rect.bottom).contains(&point.y)
                })
            };
            state.panel.is_some() && !inside(state.panel) && !inside(state.button)
        });
        if outside {
            post_dismiss();
        }
    }
    // SAFETY: Passes the event on, untouched.
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn hide(window: HWND) {
    let was_drawn = STATE.with(|state| state.borrow_mut().drawn.take().is_some());
    if was_drawn {
        // SAFETY: The window belongs to this thread.
        unsafe {
            let _ = SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn draw(window: HWND, panel: RECT, value: f32, light: bool, hover: bool) {
    // SAFETY: No arguments.
    let scale = unsafe { GetDpiForSystem() } as i32;
    let dip = |value: i32| value * scale / 96;
    let size = dip(SIZE_DIP).max(16);
    // Right-aligned with the panel, above it; it slides down into place.
    let x = panel.right - size;
    let slide = ((1.0 - value) * dip(SLIDE_DIP) as f32).round() as i32;
    let y = (panel.top - dip(GAP_DIP) - size + slide).max(0);
    let key = (size, light, hover);
    let first = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let first = state.drawn.is_none();
        state.drawn = Some(key);
        first
    });
    let bits = render(size, light, hover);
    present(window, &bits, size, (x, y), (value * 255.0).round() as u8, first);
}

/// Puts `bits` (premultiplied BGRA, `size` × `size`) on the layered window.
fn present(window: HWND, bits: &[u32], size: i32, at: (i32, i32), alpha: u8, show: bool) {
    // SAFETY: A memory bitmap of the pixels is made, handed to the window and
    // freed in this function; every handle is released.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels: *mut c_void = ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut pixels, None, 0)
            && !pixels.is_null()
        {
            ptr::copy_nonoverlapping(bits.as_ptr(), pixels.cast::<u32>(), bits.len());
            let old = SelectObject(memory, bitmap.into());
            if show {
                let _ = SetWindowPos(
                    window,
                    Some(HWND_TOPMOST),
                    at.0,
                    at.1,
                    size,
                    size,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                window,
                Some(screen),
                Some(&POINT { x: at.0, y: at.1 }),
                Some(&SIZE { cx: size, cy: size }),
                Some(memory),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
    }
}

/// The button: a dark round chip with a thin edge and a light X, or the
/// reverse on a light theme, as premultiplied BGRA.
#[must_use]
fn render(size: i32, light: bool, hover: bool) -> Vec<u32> {
    let side = size as f32;
    let centre = side / 2.0;
    let radius = centre - 0.5;
    // Colors as (red, green, blue, alpha).
    let (chip, edge, ink) = if light {
        (
            if hover { (214.0, 214.0, 214.0, 0.96) } else { (246.0, 246.0, 246.0, 0.92) },
            (0.0, 0.0, 0.0, 0.14),
            (32.0, 32.0, 32.0, 0.95),
        )
    } else {
        (
            if hover { (78.0, 78.0, 78.0, 0.96) } else { (34.0, 34.0, 34.0, 0.9) },
            (255.0, 255.0, 255.0, 0.18),
            (245.0, 245.0, 245.0, 0.95),
        )
    };
    let reach = side * 0.17;
    let half_stroke = (side * 0.055).max(1.0);
    let line = |x: f32, y: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt()
    };
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for row in 0..size {
        for column in 0..size {
            let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
            let distance = ((x - centre).powi(2) + (y - centre).powi(2)).sqrt();
            let circle = (radius - distance + 0.5).clamp(0.0, 1.0);
            let ring = circle - (radius - 1.0 - distance + 0.5).clamp(0.0, 1.0);
            let stroke = line(
                x,
                y,
                (centre - reach, centre - reach),
                (centre + reach, centre + reach),
            )
            .min(line(
                x,
                y,
                (centre - reach, centre + reach),
                (centre + reach, centre - reach),
            ));
            let cross = (half_stroke - stroke + 0.5).clamp(0.0, 1.0);
            // Premultiplied "over", layer by layer.
            let mut out = [0.0f32; 4];
            for (color, coverage) in [(chip, circle), (edge, ring), (ink, cross)] {
                let alpha = color.3 * coverage;
                out[0] = color.0 * alpha + out[0] * (1.0 - alpha);
                out[1] = color.1 * alpha + out[1] * (1.0 - alpha);
                out[2] = color.2 * alpha + out[2] * (1.0 - alpha);
                out[3] = 255.0 * alpha + out[3] * (1.0 - alpha);
            }
            let byte = |value: f32| value.round().clamp(0.0, 255.0) as u32;
            pixels.push(byte(out[3]) << 24 | byte(out[0]) << 16 | byte(out[1]) << 8 | byte(out[2]));
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pixel: u32) -> u32 {
        pixel >> 24
    }

    #[test]
    fn button_is_a_round_chip_with_a_cross() {
        let pixels = render(26, false, false);
        assert_eq!(pixels.len(), 26 * 26);
        // The corners are transparent, the middle of the cross is not.
        assert_eq!(alpha(pixels[0]), 0);
        assert_eq!(alpha(pixels[26 * 26 - 1]), 0);
        let middle = pixels[13 * 26 + 13];
        assert!(alpha(middle) > 200);
        // The cross is lighter than the chip around it on a dark theme.
        let chip = pixels[13 * 26 + 5];
        assert!((middle >> 8 & 0xFF) > (chip >> 8 & 0xFF));
    }

    #[test]
    fn hover_changes_the_chip() {
        assert_ne!(render(26, false, false), render(26, false, true));
        assert_ne!(render(26, true, false), render(26, false, false));
    }
}
