//! Window previews: resting the pointer on the icon of an app with open
//! windows shows, after a short delay, a frosted popup next to the icon with
//! one card per window: the app's icon and the window's title on top and a
//! live picture of the window below (a DWM thumbnail, the same mechanism as
//! the taskbar's previews). A click on a card brings that window forward; the
//! × of the card under the pointer closes the window.
//!
//! Like the tray panels, the popup is one layered window of the dock's
//! thread, drawn with Direct2D into a memory bitmap, and nothing runs while it
//! is hidden.

use std::{
    cell::RefCell,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    time::{Duration, Instant},
};

use docklume_shell::{launcher, tracker};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
                    D2D1_PIXEL_FORMAT,
                },
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
                D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap,
                ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dwm::{
                DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWM_THUMBNAIL_PROPERTIES,
                DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY,
                DWM_TNP_VISIBLE, DwmEnableBlurBehindWindow, DwmQueryThumbnailSourceSize,
                DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
                BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW,
                GetObjectW, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
                ReleaseDC, SelectObject,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW,
                GetCursorPos, GetIconInfo, HICON, HTCLIENT, HWND_TOPMOST, ICON_BIG, ICON_SMALL2,
                ICONINFO, IDC_ARROW, KillTimer, LoadCursorW, RegisterClassW, SMTO_ABORTIFHUNG,
                SMTO_BLOCK, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW,
                PostMessageW, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_GETICON,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WM_TIMER, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};
use windows_numerics::{Matrix3x2, Vector2};

pub use launcher::FlyoutSide as Side;

/* ---------------------------------------------------------------- sizes */

/// Dips.
const PAD: f32 = 10.0;
const GAP: f32 = 8.0;
const CARD_PAD: f32 = 7.0;
const HEADER: f32 = 26.0;
const THUMB_H: f32 = 116.0;
const THUMB_MIN_W: f32 = 150.0;
const THUMB_MAX_W: f32 = 220.0;
const MARGIN: f32 = 24.0;
const RADIUS: f32 = 14.0;
const CARD_RADIUS: f32 = 9.0;
const OFFSET: f32 = 10.0;
const MAX_CARDS: usize = 16;

/// The pointer rests this long on an icon before its previews show.
const DELAY_MS: u32 = 400;
const FADE_MS: u64 = 160;
const CLOSE_MS: u64 = 120;
/// How long the pointer may be away from both the icon and the popup.
const GRACE_MS: u64 = 280;
const FRAME_MS: u32 = 15;

const TIMER_DELAY: usize = 1;
const TIMER_FRAME: usize = 2;
const MOUSE_LEAVE: u32 = 0x02A3;

/* ---------------------------------------------------------------- model */

/// What the dock asks to preview.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub windows: Vec<isize>,
    /// The middle of the icon's edge facing the screen's centre.
    pub anchor: (i32, i32),
    pub side: Side,
    /// The dock: while the pointer is on it, the popup stays.
    pub zone: RECT,
    pub light: bool,
    /// Told with `notify` whenever the popup shows or hides, so the dock
    /// can hide the icon's name while the previews stand in for it.
    pub owner: HWND,
    pub notify: u32,
}

static OWNER: AtomicIsize = AtomicIsize::new(0);
static NOTIFY: AtomicU32 = AtomicU32::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Whether previews are on screen.
pub fn is_open() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

fn set_shown(shown: bool) {
    if SHOWN.swap(shown, Ordering::Relaxed) != shown {
        let owner = OWNER.load(Ordering::Relaxed);
        let message = NOTIFY.load(Ordering::Relaxed);
        if owner != 0 && message != 0 {
            // SAFETY: Posting to the dock's window; a stale handle just fails.
            unsafe {
                let _ = PostMessageW(Some(HWND(owner as *mut c_void)), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct Card {
    hwnd: isize,
    title: String,
    icon: Option<Vec<u8>>,
    icon_size: u32,
    bitmap: Option<ID2D1Bitmap>,
    /// Card rectangle and thumbnail box, in dips inside the panel.
    rect: D2D_RECT_F,
    thumb: D2D_RECT_F,
    handle: isize,
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.handle != 0 {
            // SAFETY: The handle came from DwmRegisterThumbnail.
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
        }
    }
}

struct Open {
    request: Request,
    cards: Vec<Card>,
    width: f32,
    height: f32,
    scale: f32,
    /// The panel on screen without its shadow margin, in pixels.
    panel: RECT,
    started: Instant,
    closing: Option<(Instant, f32)>,
    hover: Option<(usize, bool)>,
    tracking: bool,
    /// Since when the pointer has been away from the icon and the popup.
    away: Option<Instant>,
    /// The dock no longer points at this app.
    left_icon: bool,
    shown: bool,
    blur: Option<RECT>,
}

struct Draw {
    #[allow(dead_code)]
    factory: ID2D1Factory,
    #[allow(dead_code)]
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    title: IDWriteTextFormat,
}

#[derive(Default)]
struct State {
    window: Option<HWND>,
    draw: Option<Draw>,
    pending: Option<Request>,
    open: Option<Open>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

/* --------------------------------------------------------------- public */

/// The pointer is on the icon of an app with these windows: show their
/// previews after the delay, or at once when previews are already showing
/// (moving along the dock switches them, as on the taskbar).
pub fn hover(request: Request) {
    if request.windows.is_empty() {
        unhover();
        return;
    }
    let (window, showing_same, showing) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.window.is_none() {
            state.window = create_window();
        }
        let open = state.open.as_ref().filter(|open| open.closing.is_none());
        let same = open.is_some_and(|open| open.request.windows == request.windows);
        (state.window, same, open.is_some())
    });
    let Some(window) = window else {
        return;
    };
    if showing_same {
        STATE.with(|state| {
            if let Some(open) = state.borrow_mut().open.as_mut() {
                open.left_icon = false;
                open.away = None;
            }
        });
        return;
    }
    if showing {
        show(request);
        return;
    }
    STATE.with(|state| state.borrow_mut().pending = Some(request));
    // SAFETY: A timer on our own window.
    unsafe { SetTimer(Some(window), TIMER_DELAY, DELAY_MS, None) };
}

/// A click on the icon: shows the previews at once (keeps them when they
/// already show these windows).
pub fn show_now(request: Request) {
    if request.windows.is_empty() {
        return;
    }
    let (window, showing_same) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.pending = None;
        let same = state
            .open
            .as_ref()
            .filter(|open| open.closing.is_none())
            .is_some_and(|open| open.request.windows == request.windows);
        (state.window, same)
    });
    if let Some(window) = window {
        // SAFETY: A timer on our own window; killing one that is not set is harmless.
        unsafe {
            let _ = KillTimer(Some(window), TIMER_DELAY);
        }
    }
    if showing_same {
        STATE.with(|state| {
            if let Some(open) = state.borrow_mut().open.as_mut() {
                open.left_icon = false;
                open.away = None;
            }
        });
        return;
    }
    show(request);
}

/// The pointer left the icon (for another icon without windows, or the dock).
pub fn unhover() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.pending = None;
        if let Some(open) = state.open.as_mut() {
            open.left_icon = true;
        }
        state.window
    });
    if let Some(window) = window {
        // SAFETY: A timer on our own window; killing one that is not set is harmless.
        unsafe {
            let _ = KillTimer(Some(window), TIMER_DELAY);
        }
    }
}

/// Hides the previews at once (a click on the dock, a menu, a drag).
pub fn dismiss() {
    unhover();
    hide_now();
}

/* ----------------------------------------------------------------- show */

fn dpi_factor() -> f32 {
    // SAFETY: No arguments.
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

fn monitor_rect(point: (i32, i32)) -> RECT {
    // SAFETY: Read-only queries with a correctly sized structure.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

fn window_icon(hwnd: isize) -> Option<HICON> {
    let window = HWND(hwnd as *mut _);
    // SAFETY: Messages with a timeout, so a hung app cannot stall the dock.
    unsafe {
        for size in [ICON_SMALL2, ICON_BIG] {
            let mut result = 0usize;
            let ok = SendMessageTimeoutW(
                window,
                WM_GETICON,
                WPARAM(size as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                80,
                Some(&mut result),
            );
            if ok.0 != 0 && result != 0 {
                return Some(HICON(result as *mut _));
            }
        }
        for index in [GCLP_HICONSM, GCLP_HICON] {
            let icon = GetClassLongPtrW(window, index);
            if icon != 0 {
                return Some(HICON(icon as *mut _));
            }
        }
    }
    None
}

/// The icon's pixels, premultiplied BGRA, and its side.
fn icon_pixels(icon: HICON) -> Option<(Vec<u8>, u32)> {
    // SAFETY: The bitmaps from GetIconInfo are deleted here; buffers outlive the calls.
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let color = info.hbmColor;
        let mask = info.hbmMask;
        let result = (|| {
            if color.is_invalid() {
                return None;
            }
            let mut bitmap = BITMAP::default();
            if GetObjectW(HGDIOBJ(color.0), size_of::<BITMAP>() as i32, Some(ptr::from_mut(&mut bitmap).cast())) == 0 {
                return None;
            }
            let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
            if width <= 0 || height <= 0 || width > 256 {
                return None;
            }
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let screen = GetDC(None);
            let rows = GetDIBits(screen, color, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            if rows == 0 {
                return None;
            }
            let has_alpha = pixels.chunks_exact(4).any(|pixel| pixel[3] != 0);
            for pixel in pixels.chunks_exact_mut(4) {
                let alpha = if has_alpha { pixel[3] } else { 255 };
                pixel[3] = alpha;
                for channel in &mut pixel[..3] {
                    *channel = (u16::from(*channel) * u16::from(alpha) / 255) as u8;
                }
            }
            Some((pixels, width as u32))
        })();
        if !color.is_invalid() {
            let _ = DeleteObject(color.into());
        }
        if !mask.is_invalid() {
            let _ = DeleteObject(mask.into());
        }
        result
    }
}

fn show(request: Request) {
    hide_now();
    OWNER.store(request.owner.0 as isize, Ordering::Relaxed);
    NOTIFY.store(request.notify, Ordering::Relaxed);
    let ready = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.window.is_none() {
            state.window = create_window();
        }
        if state.draw.is_none() {
            state.draw = create_draw();
        }
        state.window.is_some() && state.draw.is_some()
    });
    if !ready {
        return;
    }
    let Some(window) = STATE.with(|state| state.borrow().window) else {
        return;
    };
    let scale = dpi_factor();
    // One card per window, sized after the window's shape.
    let mut cards: Vec<Card> = Vec::new();
    for &hwnd in request.windows.iter().take(MAX_CARDS) {
        // SAFETY: Both windows exist; a window that just closed makes this fail.
        let Ok(handle) = (unsafe { DwmRegisterThumbnail(window, HWND(hwnd as *mut _)) }) else {
            continue;
        };
        let (icon, icon_size) = window_icon(hwnd)
            .and_then(icon_pixels)
            .map_or((None, 0), |(pixels, side)| (Some(pixels), side));
        cards.push(Card {
            hwnd,
            title: tracker::title(hwnd),
            icon,
            icon_size,
            bitmap: None,
            rect: D2D_RECT_F::default(),
            thumb: D2D_RECT_F::default(),
            handle,
        });
    }
    if cards.is_empty() {
        return;
    }
    let screen = monitor_rect(request.anchor);
    let vertical = matches!(request.side, Side::RightOf | Side::LeftOf);
    let room = if vertical {
        (screen.bottom - screen.top) as f32 / scale - 2.0 * (PAD + 8.0)
    } else {
        (screen.right - screen.left) as f32 / scale - 2.0 * (PAD + 8.0)
    };
    let widths: Vec<f32> = cards
        .iter()
        .map(|card| {
            // SAFETY: A valid thumbnail handle.
            let source = unsafe { DwmQueryThumbnailSourceSize(card.handle) }.unwrap_or_default();
            let ratio = if source.cx > 0 && source.cy > 0 { source.cx as f32 / source.cy as f32 } else { 16.0 / 10.0 };
            (THUMB_H * ratio).clamp(THUMB_MIN_W, THUMB_MAX_W)
        })
        .collect();
    let card_h = HEADER + THUMB_H + CARD_PAD;
    let card_w: Vec<f32> = widths.iter().map(|w| w + 2.0 * CARD_PAD).collect();
    // The other direction's room: how far the popup may reach into the screen.
    let depth = if vertical {
        (screen.right - screen.left) as f32 / scale * 0.8
    } else {
        (screen.bottom - screen.top) as f32 / scale * 0.7
    };
    // Cards run along the dock: side by side above a bottom dock, stacked
    // beside a side dock. Too many for one line wrap into more lines; each
    // count of lines is tried and the one that keeps the cards biggest wins.
    let n = cards.len();
    let mut best = (1usize, 0.0f32);
    for lines in 1..=n.min(4) {
        let per = n.div_ceil(lines);
        let along = card_w
            .chunks(per)
            .map(|chunk| {
                if vertical {
                    chunk.len() as f32 * card_h + (chunk.len() - 1) as f32 * GAP
                } else {
                    chunk.iter().sum::<f32>() + (chunk.len() - 1) as f32 * GAP
                }
            })
            .fold(0.0, f32::max);
        let widest = card_w.iter().copied().fold(0.0, f32::max);
        let across = if vertical {
            lines as f32 * widest + (lines - 1) as f32 * GAP
        } else {
            lines as f32 * card_h + (lines - 1) as f32 * GAP
        };
        let fit = (room / along).min(depth / across).min(1.0);
        // A new line only when it makes the cards clearly bigger.
        if fit > best.1 * 1.15 {
            best = (lines, fit);
        }
    }
    let (lines, shrink) = best;
    let per = n.div_ceil(lines);
    let widest = card_w.iter().copied().fold(0.0, f32::max);
    let (mut extent_along, mut extent_across) = (0.0f32, 0.0f32);
    for (line, chunk) in cards.chunks_mut(per).enumerate() {
        let mut cursor = PAD;
        let first = line * per;
        for (offset, card) in chunk.iter_mut().enumerate() {
            let width = widths[first + offset];
            let w = if vertical { widest * shrink } else { card_w[first + offset] * shrink };
            let h = card_h * shrink;
            let (left, top) = if vertical {
                (PAD + line as f32 * (widest * shrink + GAP), cursor)
            } else {
                (cursor, PAD + line as f32 * (h + GAP))
            };
            card.rect = D2D_RECT_F { left, top, right: left + w, bottom: top + h };
            let thumb_h = THUMB_H * shrink;
            let thumb_w = width * shrink;
            let tl = left + (w - thumb_w) / 2.0;
            let tt = top + HEADER * shrink;
            card.thumb = D2D_RECT_F { left: tl, top: tt, right: tl + thumb_w, bottom: tt + thumb_h };
            cursor += (if vertical { h } else { w }) + GAP;
            extent_along = extent_along.max(cursor - GAP + PAD);
            extent_across = extent_across.max(if vertical { left + w } else { top + h } + PAD);
        }
    }
    let (width, height) = if vertical {
        (extent_across, extent_along)
    } else {
        (extent_along, extent_across)
    };
    let mut open = Open {
        request,
        cards,
        width,
        height,
        scale,
        panel: RECT::default(),
        started: Instant::now(),
        closing: None,
        hover: None,
        tracking: false,
        away: None,
        left_icon: false,
        shown: false,
        blur: None,
    };
    place(&mut open);
    STATE.with(|state| state.borrow_mut().open = Some(open));
    // SAFETY: A timer on our own window.
    unsafe { SetTimer(Some(window), TIMER_FRAME, FRAME_MS, None) };
    render(window);
}

fn place(open: &mut Open) {
    let f = open.scale;
    let (w, h) = ((open.width * f).round() as i32, (open.height * f).round() as i32);
    let gap = (OFFSET * f).round() as i32;
    let edge = (6.0 * f).round() as i32;
    let screen = monitor_rect(open.request.anchor);
    let (x, y) = open.request.anchor;
    let clamp = |value: i32, low: i32, high: i32| value.clamp(low, high.max(low));
    let (left, top) = match open.request.side {
        Side::Above => (x - w / 2, y - gap - h),
        Side::Below => (x - w / 2, y + gap),
        Side::RightOf => (x + gap, y - h / 2),
        Side::LeftOf => (x - gap - w, y - h / 2),
    };
    let left = clamp(left, screen.left + edge, screen.right - edge - w);
    let top = clamp(top, screen.top + edge, screen.bottom - edge - h);
    open.panel = RECT { left, top, right: left + w, bottom: top + h };
}

fn hide_now() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.open = None;
        state.window
    });
    if let Some(window) = window {
        // SAFETY: The window belongs to this thread.
        unsafe {
            let _ = KillTimer(Some(window), TIMER_FRAME);
            let _ = ShowWindow(window, SW_HIDE);
        }
    }
    set_shown(false);
}

fn close() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(open) = state.open.as_mut()
            && open.closing.is_none()
        {
            let value = value_of(open);
            open.closing = Some((Instant::now(), value));
        }
        state.window
    });
    if let Some(window) = window {
        // SAFETY: The window belongs to this thread.
        unsafe { SetTimer(Some(window), TIMER_FRAME, FRAME_MS, None) };
    }
}

fn value_of(open: &Open) -> f32 {
    match open.closing {
        Some((since, from)) => from * (1.0 - ease_out(since.elapsed().as_secs_f32() / (CLOSE_MS as f32 / 1000.0))),
        None => ease_out(open.started.elapsed().as_secs_f32() / (FADE_MS as f32 / 1000.0)),
    }
}

fn create_window() -> Option<HWND> {
    // SAFETY: Registers a class and creates a window for this thread.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = w!("DocklumeWindowPreviews");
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

fn create_draw() -> Option<Draw> {
    // SAFETY: Creates Direct2D and DirectWrite objects for this thread.
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let target = factory
            .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })
            .ok()?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = target.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 1.0), None).ok()?;
        let title = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0,
                w!("en-us"),
            )
            .ok()?;
        let _ = title.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = title.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&title).ok();
        let _ = title.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            },
            ellipsis.as_ref(),
        );
        Some(Draw { factory, dwrite, target, brush, title })
    }
}

/* ---------------------------------------------------------------- input */

fn to_dips(open: &Open, x: i32, y: i32) -> (f32, f32) {
    (x as f32 / open.scale - MARGIN, y as f32 / open.scale - MARGIN)
}

fn close_box(card: &Card) -> (f32, f32) {
    (card.rect.right - 14.0, card.rect.top + HEADER / 2.0 - 0.5)
}

fn hit(open: &Open, x: f32, y: f32) -> Option<(usize, bool)> {
    let index = open.cards.iter().position(|card| {
        x >= card.rect.left && x <= card.rect.right && y >= card.rect.top && y <= card.rect.bottom
    })?;
    let (cx, cy) = close_box(&open.cards[index]);
    Some((index, (x - cx).powi(2) + (y - cy).powi(2) <= 10.0 * 10.0))
}

fn contains(rect: &RECT, point: POINT) -> bool {
    (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
}

/// While shown: closes the popup once the pointer has been away from both
/// the dock icon and the popup for a moment.
fn watch_pointer() {
    let mut point = POINT::default();
    // SAFETY: `point` outlives the call.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return;
    }
    let leave = STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return false;
        };
        let Some(open) = state.open.as_mut() else {
            return false;
        };
        if open.closing.is_some() {
            return false;
        }
        let over_popup = contains(&open.panel, point);
        let over_dock = contains(&open.request.zone, point) && !open.left_icon;
        if over_popup || over_dock {
            open.away = None;
            return false;
        }
        let since = *open.away.get_or_insert_with(Instant::now);
        since.elapsed() >= Duration::from_millis(GRACE_MS)
    });
    if leave {
        close();
    }
}

unsafe extern "system" fn wndproc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => LRESULT(3),
        WM_MOUSEMOVE => {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let mut redraw = false;
            let mut track = false;
            STATE.with(|state| {
                let Ok(mut state) = state.try_borrow_mut() else {
                    return;
                };
                let Some(open) = state.open.as_mut() else {
                    return;
                };
                let (dx, dy) = to_dips(open, x, y);
                let now = hit(open, dx, dy);
                if now != open.hover {
                    open.hover = now;
                    redraw = true;
                }
                if !open.tracking {
                    open.tracking = true;
                    track = true;
                }
            });
            if track {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                // SAFETY: `event` is valid for the call.
                let _ = unsafe { TrackMouseEvent(&mut event) };
            }
            if redraw {
                render(window);
            }
            LRESULT(0)
        }
        MOUSE_LEAVE => {
            let redraw = STATE.with(|state| {
                state.try_borrow_mut().is_ok_and(|mut state| {
                    state.open.as_mut().is_some_and(|open| {
                        open.tracking = false;
                        open.hover.take().is_some()
                    })
                })
            });
            if redraw {
                render(window);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let target = STATE.with(|state| {
                let state = state.try_borrow().ok()?;
                let open = state.open.as_ref().filter(|open| open.closing.is_none())?;
                let (dx, dy) = to_dips(open, x, y);
                let (index, on_close) = hit(open, dx, dy)?;
                Some((open.cards[index].hwnd, on_close))
            });
            match target {
                Some((hwnd, true)) => {
                    launcher::close(&[hwnd]);
                    // The card goes; the others stay, laid out again.
                    let rest = STATE.with(|state| {
                        state.borrow().open.as_ref().map(|open| {
                            let mut request = open.request.clone();
                            request.windows.retain(|&other| other != hwnd);
                            request
                        })
                    });
                    match rest {
                        Some(request) if !request.windows.is_empty() => show(request),
                        _ => close(),
                    }
                }
                Some((hwnd, false)) => {
                    hide_now();
                    launcher::activate(&[hwnd]);
                }
                None => {}
            }
            LRESULT(0)
        }
        WM_TIMER if w.0 == TIMER_DELAY => {
            // SAFETY: The window belongs to this thread.
            unsafe {
                let _ = KillTimer(Some(window), TIMER_DELAY);
            }
            if let Some(request) = STATE.with(|state| state.borrow_mut().pending.take()) {
                show(request);
            }
            LRESULT(0)
        }
        WM_TIMER if w.0 == TIMER_FRAME => {
            watch_pointer();
            let gone = STATE.with(|state| {
                state.try_borrow().is_ok_and(|state| {
                    state.open.as_ref().is_none_or(|open| {
                        open.closing
                            .is_some_and(|(since, _)| since.elapsed() >= Duration::from_millis(CLOSE_MS))
                    })
                })
            });
            if gone {
                hide_now();
            } else {
                render(window);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/* -------------------------------------------------------------- drawing */

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn fill_round(draw: &Draw, rect: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
    // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
    unsafe {
        draw.brush.SetColor(&c);
        draw.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &draw.brush);
    }
}

fn stroke_round(draw: &Draw, rect: D2D_RECT_F, radius: f32, width: f32, c: D2D1_COLOR_F) {
    // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
    unsafe {
        draw.brush.SetColor(&c);
        draw.target.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &draw.brush, width, None);
    }
}

fn paint(draw: &Draw, open: &mut Open, light: bool) {
    let (glass, rim, ink, card_fill, card_hover, shadow) = if light {
        (color(0.965, 0.965, 0.975, 0.93), color(1.0, 1.0, 1.0, 0.6), color(0.0, 0.0, 0.0, 0.86), color(0.0, 0.0, 0.0, 0.045), color(0.0, 0.0, 0.0, 0.09), 0.05)
    } else {
        (color(0.13, 0.13, 0.15, 0.93), color(1.0, 1.0, 1.0, 0.13), color(1.0, 1.0, 1.0, 0.93), color(1.0, 1.0, 1.0, 0.06), color(1.0, 1.0, 1.0, 0.12), 0.09)
    };
    let panel = D2D_RECT_F { left: MARGIN, top: MARGIN, right: MARGIN + open.width, bottom: MARGIN + open.height };
    for k in 1..=12 {
        let grow = k as f32 * 1.6;
        let alpha = shadow * (1.0 - k as f32 / 13.0).powi(2);
        stroke_round(
            draw,
            D2D_RECT_F { left: panel.left - grow, top: panel.top - grow + 3.0, right: panel.right + grow, bottom: panel.bottom + grow + 3.0 },
            RADIUS + grow,
            1.7,
            color(0.0, 0.0, 0.0, alpha),
        );
    }
    fill_round(draw, panel, RADIUS, glass);
    stroke_round(
        draw,
        D2D_RECT_F { left: panel.left + 0.5, top: panel.top + 0.5, right: panel.right - 0.5, bottom: panel.bottom - 0.5 },
        RADIUS - 0.5,
        1.0,
        rim,
    );
    for (index, card) in open.cards.iter_mut().enumerate() {
        let rect = D2D_RECT_F {
            left: MARGIN + card.rect.left,
            top: MARGIN + card.rect.top,
            right: MARGIN + card.rect.right,
            bottom: MARGIN + card.rect.bottom,
        };
        let hovered = open.hover.map(|(at, _)| at) == Some(index);
        fill_round(draw, rect, CARD_RADIUS, if hovered { card_hover } else { card_fill });
        // The app icon, then the title.
        let mut text_left = rect.left + 8.0;
        if card.bitmap.is_none()
            && let Some(pixels) = card.icon.as_ref()
        {
            // SAFETY: The pixel buffer outlives the call; the bitmap is cached.
            card.bitmap = unsafe {
                draw.target
                    .CreateBitmap(
                        D2D_SIZE_U { width: card.icon_size, height: card.icon_size },
                        Some(pixels.as_ptr().cast::<c_void>()),
                        card.icon_size * 4,
                        &D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0,
                            dpiY: 96.0,
                        },
                    )
                    .ok()
            };
        }
        if let Some(bitmap) = card.bitmap.as_ref() {
            let cy = rect.top + HEADER / 2.0;
            // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
            unsafe {
                draw.target.DrawBitmap(
                    bitmap,
                    Some(&D2D_RECT_F { left: text_left, top: cy - 8.0, right: text_left + 16.0, bottom: cy + 8.0 }),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            text_left += 22.0;
        }
        let close_room = if hovered { 26.0 } else { 8.0 };
        let utf16: Vec<u16> = card.title.encode_utf16().collect();
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            draw.brush.SetColor(&ink);
            draw.target.DrawText(
                &utf16,
                &draw.title,
                &D2D_RECT_F { left: text_left, top: rect.top + 1.0, right: rect.right - close_room, bottom: rect.top + HEADER },
                &draw.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        if hovered {
            let (cx, cy) = close_box(card);
            let hot = open.hover == Some((index, true));
            // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
            unsafe {
                draw.brush.SetColor(&if hot { color(0.93, 0.27, 0.25, 1.0) } else { card_hover });
                draw.target.FillEllipse(
                    &D2D1_ELLIPSE { point: Vector2 { X: MARGIN + cx, Y: MARGIN + cy }, radiusX: 8.5, radiusY: 8.5 },
                    &draw.brush,
                );
                draw.brush.SetColor(&if hot { color(1.0, 1.0, 1.0, 1.0) } else { ink });
                let (x, y) = (MARGIN + cx, MARGIN + cy);
                draw.target.DrawLine(Vector2 { X: x - 3.0, Y: y - 3.0 }, Vector2 { X: x + 3.0, Y: y + 3.0 }, &draw.brush, 1.5, None);
                draw.target.DrawLine(Vector2 { X: x - 3.0, Y: y + 3.0 }, Vector2 { X: x + 3.0, Y: y - 3.0 }, &draw.brush, 1.5, None);
            }
        }
        // Where the live picture goes: a faint tray, the thumbnail on top.
        let thumb = D2D_RECT_F {
            left: MARGIN + card.thumb.left,
            top: MARGIN + card.thumb.top,
            right: MARGIN + card.thumb.right,
            bottom: MARGIN + card.thumb.bottom,
        };
        fill_round(draw, thumb, 5.0, card_fill);
    }
}

/// Fits each thumbnail in its box, keeping the window's shape.
fn place_thumbnails(open: &Open, opacity: u8) {
    let f = open.scale;
    for card in &open.cards {
        // SAFETY: A valid thumbnail handle.
        let source = unsafe { DwmQueryThumbnailSourceSize(card.handle) }.unwrap_or_default();
        let ratio = if source.cx > 0 && source.cy > 0 { source.cx as f32 / source.cy as f32 } else { 1.6 };
        let (bw, bh) = (card.thumb.right - card.thumb.left, card.thumb.bottom - card.thumb.top);
        let (w, h) = if ratio >= bw / bh { (bw, bw / ratio) } else { (bh * ratio, bh) };
        let left = MARGIN + card.thumb.left + (bw - w) / 2.0;
        let top = MARGIN + card.thumb.top + (bh - h) / 2.0;
        let destination = RECT {
            left: (left * f).round() as i32,
            top: (top * f).round() as i32,
            right: ((left + w) * f).round() as i32,
            bottom: ((top + h) * f).round() as i32,
        };
        let properties = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: destination,
            opacity,
            fVisible: (opacity > 0).into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        };
        // SAFETY: Valid handle and properties.
        unsafe {
            let _ = DwmUpdateThumbnailProperties(card.handle, &properties);
        }
    }
}

fn render(window: HWND) {
    let glass_blur = docklume_shell::system::transparency_enabled();
    STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return;
        };
        let State { draw, open, .. } = &mut *state;
        let (Some(draw), Some(open)) = (draw.as_ref(), open.as_mut()) else {
            return;
        };
        let value = value_of(open);
        let f = open.scale;
        let margin = (MARGIN * f).round() as i32;
        let (width, height) = (
            open.panel.right - open.panel.left + 2 * margin,
            open.panel.bottom - open.panel.top + 2 * margin,
        );
        if width <= 0 || height <= 0 {
            return;
        }
        let light = open.request.light;
        // SAFETY: A memory bitmap is created, drawn on and handed to the
        // window within this block; every handle is released.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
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
                let old = SelectObject(memory, bitmap.into());
                let area = RECT { left: 0, top: 0, right: width, bottom: height };
                if draw.target.BindDC(memory, &area).is_ok() {
                    draw.target.BeginDraw();
                    draw.target.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
                    draw.target.SetTransform(&Matrix3x2 { M11: f, M12: 0.0, M21: 0.0, M22: f, M31: 0.0, M32: 0.0 });
                    paint(draw, open, light);
                    let _ = draw.target.EndDraw(None, None);
                }
                let at = POINT { x: open.panel.left - margin, y: open.panel.top - margin };
                if !open.shown {
                    let _ = SetWindowPos(window, Some(HWND_TOPMOST), at.x, at.y, width, height, SWP_SHOWWINDOW | SWP_NOACTIVATE);
                    open.shown = true;
                    set_shown(true);
                }
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: (value.clamp(0.0, 1.0) * 255.0).round() as u8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    window,
                    Some(screen),
                    Some(&at),
                    Some(&SIZE { cx: width, cy: height }),
                    Some(memory),
                    Some(&POINT { x: 0, y: 0 }),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let blur = RECT { left: margin, top: margin, right: width - margin, bottom: height - margin };
                if glass_blur && open.blur != Some(blur) {
                    open.blur = Some(blur);
                    let radius = (RADIUS * f * 2.0).round() as i32;
                    let region = CreateRoundRectRgn(blur.left, blur.top, blur.right + 1, blur.bottom + 1, radius, radius);
                    let _ = DwmEnableBlurBehindWindow(
                        window,
                        &DWM_BLURBEHIND {
                            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                            fEnable: true.into(),
                            hRgnBlur: region,
                            fTransitionOnMaximized: false.into(),
                        },
                    );
                    let _ = DeleteObject(region.into());
                }
                SelectObject(memory, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
        }
        place_thumbnails(open, (value.clamp(0.0, 1.0) * 255.0).round() as u8);
    });
}
