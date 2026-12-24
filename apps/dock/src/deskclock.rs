//! The desktop clock widget: a window that stays on the desktop, under app
//! windows, with four looks drawn here with Direct2D and system fonts (no
//! image or font files). It can be dragged while unlocked.

use std::cell::RefCell;

use anyhow::Result;
use docklume_config::{ClockStyle, Config, DeskClock};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
                    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
                },
                D2D1_CAP_STYLE_ROUND,
                D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
                D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget,
                ID2D1Factory, ID2D1StrokeStyle,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BLACK, DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_METRICS, DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
        },
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime},
        UI::{
            HiDpi::GetDpiForSystem,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GWL_EXSTYLE,
                GetWindowRect, HTCAPTION, HWND_BOTTOM, IDC_ARROW, IsWindow, KillTimer, LoadCursorW,
                MA_NOACTIVATE, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSCREEN,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetTimer,
                SetWindowLongPtrW, SetWindowPos, ShowWindow, GetSystemMetrics, WINDOWPOS,
                WM_EXITSIZEMOVE, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
                WM_NCRBUTTONUP, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, w},
};
use windows_numerics::Vector2;

use crate::{layered::Canvas, menu};

const CLASS: PCWSTR = w!("Docklume.DeskClock");
const TIMER: usize = 1;
const MARGIN: i32 = 48;

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];

/// Size of each look at 100 % and 96 DPI.
pub fn base_size(clock: &DeskClock) -> (f32, f32) {
    match clock.style {
        ClockStyle::Digital => (380.0, 200.0),
        ClockStyle::Tiles => (if clock.seconds { 484.0 } else { 328.0 }, 210.0),
        ClockStyle::Analog | ClockStyle::Rings => (260.0, 260.0),
    }
}

/// The hour as written, and "AM"/"PM" (empty on a 24-hour clock).
pub fn hour_text(hour: u16, hour24: bool) -> (String, &'static str) {
    if hour24 {
        return (format!("{hour:02}"), "");
    }
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    (format!("{shown:02}"), if hour < 12 { "AM" } else { "PM" })
}

struct Painter<'a> {
    target: &'a ID2D1DCRenderTarget,
    factory: &'a ID2D1Factory,
    dwrite: &'a IDWriteFactory,
    round: ID2D1StrokeStyle,
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn accent_of(clock: &DeskClock) -> D2D1_COLOR_F {
    let (r, g, b, _) = docklume_config::parse_color(&clock.accent).unwrap_or((255, 159, 10, 255));
    color(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0)
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

struct Text {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
}

impl Painter<'_> {
    fn text(&self, text: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<Text> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: Strings and structures live for each call.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            let layout = self.dwrite.CreateTextLayout(&utf16, &format, 4096.0, 1024.0)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok(Text { layout, width: metrics.width, height: metrics.height })
        }
    }

    /// Draws `text` with its layout box's top-left at `(x, y)`, over an
    /// optional soft shadow that keeps it readable on any wallpaper.
    fn put(&self, text: &Text, x: f32, y: f32, ink: D2D1_COLOR_F, shadow: Option<D2D1_COLOR_F>) -> Result<()> {
        // SAFETY: Brushes and the layout live for the drawing calls.
        unsafe {
            if let Some(shadow) = shadow {
                let brush = self.target.CreateSolidColorBrush(&shadow, None)?;
                for (dx, dy) in [(0.0, 2.0), (1.0, 3.0), (-1.0, 3.0)] {
                    self.target.DrawTextLayout(at(x + dx, y + dy), &text.layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            let brush = self.target.CreateSolidColorBrush(&ink, None)?;
            self.target.DrawTextLayout(at(x, y), &text.layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        Ok(())
    }

    /// Centres `text` on `(x, y)`.
    fn centre(&self, text: &Text, x: f32, y: f32, ink: D2D1_COLOR_F, shadow: Option<D2D1_COLOR_F>) -> Result<()> {
        self.put(text, x - text.width / 2.0, y - text.height / 2.0, ink, shadow)
    }

    fn round_rect(&self, area: D2D_RECT_F, radius: f32, fill: D2D1_COLOR_F) -> Result<()> {
        // SAFETY: The brush lives for the call.
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&fill, None)?;
            self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: area, radiusX: radius, radiusY: radius }, &brush);
        }
        Ok(())
    }

    fn disc(&self, x: f32, y: f32, radius: f32, fill: D2D1_COLOR_F) -> Result<()> {
        // SAFETY: The brush lives for the call.
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&fill, None)?;
            self.target.FillEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: radius, radiusY: radius }, &brush);
        }
        Ok(())
    }

    fn line(&self, a: Vector2, b: Vector2, ink: D2D1_COLOR_F, width: f32) -> Result<()> {
        // SAFETY: The brush and stroke style live for the call.
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&ink, None)?;
            self.target.DrawLine(a, b, &brush, width, &self.round);
        }
        Ok(())
    }

    /// An arc clockwise from 12 o'clock covering `fraction` of the circle.
    fn arc(&self, x: f32, y: f32, radius: f32, fraction: f32, ink: D2D1_COLOR_F, width: f32) -> Result<()> {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction <= 0.0 {
            return Ok(());
        }
        let steps = (fraction * 120.0).ceil().max(1.0) as u16;
        let points: Vec<Vector2> = (0..=steps)
            .map(|step| {
                let angle = fraction * f32::from(step) / f32::from(steps) * std::f32::consts::TAU;
                at(x + radius * angle.sin(), y - radius * angle.cos())
            })
            .collect();
        // SAFETY: The geometry, sink and brush live for the calls.
        unsafe {
            let shape = self.factory.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            let brush = self.target.CreateSolidColorBrush(&ink, None)?;
            self.target.DrawGeometry(&shape, &brush, width, &self.round);
        }
        Ok(())
    }

    /// Stacked date (weekday over month, large day number) above a large time.
    fn digital(&self, clock: &DeskClock, now: &SYSTEMTIME) -> Result<()> {
        let (ink, soft, shadow) = if clock.light {
            (color(1.0, 1.0, 1.0, 0.98), color(1.0, 1.0, 1.0, 0.78), color(0.0, 0.0, 0.0, 0.16))
        } else {
            (color(0.04, 0.04, 0.05, 0.98), color(0.04, 0.04, 0.05, 0.7), color(1.0, 1.0, 1.0, 0.18))
        };
        let shadow = Some(shadow);
        let weekday = self.text(&DAYS[usize::from(now.wDayOfWeek % 7)].to_uppercase(), 32.0, DWRITE_FONT_WEIGHT_BLACK)?;
        let month = self.text(&MONTHS[usize::from((now.wMonth.max(1) - 1) % 12)].to_uppercase(), 23.0, DWRITE_FONT_WEIGHT_LIGHT)?;
        let day = self.text(&format!("{:02}", now.wDay), 60.0, DWRITE_FONT_WEIGHT_BLACK)?;
        let (hour, half) = hour_text(now.wHour, clock.hour24);
        let time = self.text(&format!("{hour}:{:02}", now.wMinute), 92.0, DWRITE_FONT_WEIGHT_BLACK)?;
        let half = self.text(half, 34.0, DWRITE_FONT_WEIGHT_NORMAL)?;
        let seconds = self.text(&format!("{:02}", now.wSecond), 26.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;

        let (width, _) = base_size(clock);
        let left_width = weekday.width.max(month.width);
        let date_width = left_width + 10.0 + day.width;
        let date_x = (width - date_width) / 2.0;
        self.put(&weekday, date_x + left_width - weekday.width, 10.0, ink, shadow)?;
        self.put(&month, date_x + left_width - month.width, 44.0, soft, shadow)?;
        self.put(&day, date_x + left_width + 10.0, 2.0, ink, shadow)?;

        let tail = if clock.hour24 && !clock.seconds { 0.0 } else { half.width.max(if clock.seconds { seconds.width } else { 0.0 }) + 8.0 };
        let time_x = (width - time.width - tail) / 2.0;
        self.put(&time, time_x, 66.0, ink, shadow)?;
        let tail_x = time_x + time.width + 8.0;
        if clock.seconds {
            self.put(&seconds, tail_x, 96.0, accent_of(clock), shadow)?;
        }
        if !clock.hour24 {
            self.put(&half, tail_x, 128.0, soft, shadow)?;
        }
        Ok(())
    }

    /// Split-flap tiles for the hour, the minute and (optionally) the second.
    fn tiles(&self, clock: &DeskClock, now: &SYSTEMTIME) -> Result<()> {
        let (face, upper, ink, hinge, caption, shadow) = if clock.light {
            (color(0.10, 0.10, 0.11, 0.94), color(0.17, 0.17, 0.19, 0.96), color(0.96, 0.96, 0.96, 1.0),
             color(0.0, 0.0, 0.0, 0.9), color(1.0, 1.0, 1.0, 0.95), color(0.0, 0.0, 0.0, 0.2))
        } else {
            (color(0.90, 0.90, 0.91, 0.96), color(0.98, 0.98, 0.98, 0.98), color(0.10, 0.10, 0.12, 1.0),
             color(0.55, 0.55, 0.58, 0.9), color(0.06, 0.06, 0.08, 0.95), color(1.0, 1.0, 1.0, 0.2))
        };
        let (hour, half) = hour_text(now.wHour, clock.hour24);
        let mut values = vec![hour, format!("{:02}", now.wMinute)];
        if clock.seconds {
            values.push(format!("{:02}", now.wSecond));
        }
        for (index, value) in values.iter().enumerate() {
            let x = 8.0 + index as f32 * 156.0;
            let (top, size) = (8.0, 144.0);
            self.round_rect(rect(x, top + 5.0, x + size, top + size + 5.0), 18.0, color(0.0, 0.0, 0.0, 0.18))?;
            self.round_rect(rect(x, top, x + size, top + size), 18.0, face)?;
            self.round_rect(rect(x, top, x + size, top + size / 2.0 + 10.0), 18.0, upper)?;
            // SAFETY: The brush lives for the call.
            unsafe {
                let brush = self.target.CreateSolidColorBrush(&face, None)?;
                self.target.FillRectangle(&rect(x, top + size / 2.0, x + size, top + size / 2.0 + 10.0), &brush);
            }
            let digits = self.text(value, 92.0, DWRITE_FONT_WEIGHT_BOLD)?;
            self.centre(&digits, x + size / 2.0, top + size / 2.0 - 2.0, ink, None)?;
            let middle = top + size / 2.0;
            self.line(at(x + 1.0, middle), at(x + size - 1.0, middle), hinge, 2.0)?;
            for edge in [x + 4.0, x + size - 4.0] {
                self.round_rect(rect(edge - 3.0, middle - 8.0, edge + 3.0, middle + 8.0), 3.0, hinge)?;
            }
            if index == 0 && !half.is_empty() {
                let half = self.text(half, 15.0, DWRITE_FONT_WEIGHT_BOLD)?;
                self.put(&half, x + 12.0, top + size - half.height - 6.0, accent_of(clock), None)?;
            }
        }
        let (width, _) = base_size(clock);
        let date = self.text(
            &format!("{}  {} {}", DAYS[usize::from(now.wDayOfWeek % 7)], now.wDay, MONTHS[usize::from((now.wMonth.max(1) - 1) % 12)]),
            22.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
        )?;
        self.centre(&date, width / 2.0, 184.0, caption, Some(shadow))
    }

    /// A round watch face.
    fn analog(&self, clock: &DeskClock, now: &SYSTEMTIME) -> Result<()> {
        let (face, ink, soft) = if clock.light {
            (color(0.06, 0.06, 0.08, 0.55), color(1.0, 1.0, 1.0, 0.96), color(1.0, 1.0, 1.0, 0.55))
        } else {
            (color(1.0, 1.0, 1.0, 0.78), color(0.07, 0.07, 0.09, 0.96), color(0.07, 0.07, 0.09, 0.5))
        };
        let (cx, cy) = (130.0, 130.0);
        let polar = |turn: f32, radius: f32| {
            let angle = turn * std::f32::consts::TAU;
            at(cx + radius * angle.sin(), cy - radius * angle.cos())
        };
        self.disc(cx, cy, 124.0, face)?;
        for mark in 0..60 {
            let turn = mark as f32 / 60.0;
            if mark % 5 == 0 {
                if mark % 15 != 0 {
                    self.line(polar(turn, 104.0), polar(turn, 115.0), ink, 3.0)?;
                }
            } else {
                self.line(polar(turn, 112.0), polar(turn, 115.0), soft, 1.2)?;
            }
        }
        for (label, turn) in [("12", 0.0), ("3", 0.25), ("6", 0.5), ("9", 0.75)] {
            let number = self.text(label, 22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let point = polar(turn, 103.0);
            self.centre(&number, point.X, point.Y, ink, None)?;
        }
        let date = self.text(
            &format!("{} {}", DAYS[usize::from(now.wDayOfWeek % 7)][..3].to_uppercase(), now.wDay),
            15.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
        )?;
        self.centre(&date, cx, cy + 46.0, soft, None)?;
        let minutes = (f32::from(now.wMinute) + f32::from(now.wSecond) / 60.0) / 60.0;
        let hours = (f32::from(now.wHour % 12) + minutes) / 12.0;
        self.line(polar(hours + 0.5, 12.0), polar(hours, 62.0), ink, 8.0)?;
        self.line(polar(minutes + 0.5, 14.0), polar(minutes, 92.0), ink, 5.0)?;
        let accent = accent_of(clock);
        if clock.seconds {
            let seconds = f32::from(now.wSecond) / 60.0;
            self.line(polar(seconds + 0.5, 22.0), polar(seconds, 100.0), accent, 2.0)?;
        }
        self.disc(cx, cy, 7.0, accent)?;
        self.disc(cx, cy, 2.5, face)
    }

    /// The time inside rings that fill with the hours, minutes and seconds.
    fn rings(&self, clock: &DeskClock, now: &SYSTEMTIME) -> Result<()> {
        let (back, track, ink, soft) = if clock.light {
            (color(0.05, 0.05, 0.07, 0.35), color(1.0, 1.0, 1.0, 0.16), color(1.0, 1.0, 1.0, 0.97), color(1.0, 1.0, 1.0, 0.72))
        } else {
            (color(1.0, 1.0, 1.0, 0.55), color(0.0, 0.0, 0.0, 0.12), color(0.06, 0.06, 0.08, 0.97), color(0.06, 0.06, 0.08, 0.68))
        };
        let (cx, cy) = (130.0, 130.0);
        self.disc(cx, cy, 126.0, back)?;
        let accent = accent_of(clock);
        let minute = f32::from(now.wMinute) / 60.0 + f32::from(now.wSecond) / 3600.0;
        let hour = (f32::from(now.wHour % 12) + minute) / 12.0;
        let mut rings = vec![(117.0, hour, accent, 9.0), (104.0, minute, ink, 6.0)];
        if clock.seconds {
            rings.push((94.0, f32::from(now.wSecond) / 60.0, soft, 3.0));
        }
        for (radius, fraction, fill, width) in rings {
            self.arc(cx, cy, radius, 1.0, track, width)?;
            self.arc(cx, cy, radius, fraction, fill, width)?;
        }
        let (hour_digits, half) = hour_text(now.wHour, clock.hour24);
        let time = self.text(&format!("{hour_digits}:{:02}", now.wMinute), 50.0, DWRITE_FONT_WEIGHT_LIGHT)?;
        self.centre(&time, cx, cy - 4.0, ink, None)?;
        let day = self.text(&DAYS[usize::from(now.wDayOfWeek % 7)].to_uppercase(), 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        self.centre(&day, cx, cy - 42.0, accent, None)?;
        let date = self.text(
            &format!("{} {}", now.wDay, MONTHS[usize::from((now.wMonth.max(1) - 1) % 12)]),
            16.0,
            DWRITE_FONT_WEIGHT_NORMAL,
        )?;
        self.centre(&date, cx, cy + 34.0, soft, None)?;
        if !half.is_empty() {
            let half = self.text(half, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            self.centre(&half, cx, cy + 56.0, soft, None)?;
        }
        Ok(())
    }
}

/// Draws the widget for `now` at `zoom` (DPI scale times the size setting).
pub fn render(clock: &DeskClock, now: &SYSTEMTIME, zoom: f32) -> Result<Canvas> {
    let (width, height) = base_size(clock);
    let mut canvas = Canvas::new((width * zoom).ceil() as i32, (height * zoom).ceil() as i32)?;
    // Alpha 1 keeps the whole box clickable, so it can be dragged by a gap.
    if !clock.locked {
        for pixel in canvas.pixels().as_chunks_mut::<4>().0 {
            *pixel = [0, 0, 0, 1];
        }
    }
    // SAFETY: The factories and target live for the drawing; the DC outlives them.
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        })?;
        target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: canvas.width, bottom: canvas.height })?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            },
            None,
        )?;
        target.BeginDraw();
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target.SetTransform(&windows_numerics::Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: 0.0, M32: 0.0 });
        let painter = Painter { target: &target, factory: &factory, dwrite: &dwrite, round };
        let painted = match clock.style {
            ClockStyle::Digital => painter.digital(clock, now),
            ClockStyle::Tiles => painter.tiles(clock, now),
            ClockStyle::Analog => painter.analog(clock, now),
            ClockStyle::Rings => painter.rings(clock, now),
        };
        target.EndDraw(None, None)?;
        painted?;
    }
    Ok(canvas)
}

#[derive(Default)]
struct State {
    window: Option<HWND>,
    clock: DeskClock,
    /// The time last drawn, so an idle timer tick draws nothing.
    drawn: Option<(u16, u16, u16, u16)>,
    /// The dock's window, told when the widget changes the settings.
    dock: Option<HWND>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Creates, updates or removes the widget to match the settings. Call on the
/// dock's UI thread.
pub fn configure(config: &Config, dock: HWND) {
    if crate::preview_mode() {
        return;
    }
    let clock = config.desk_clock.clone();
    if !clock.enabled {
        remove();
        return;
    }
    let existing = STATE.with_borrow_mut(|state| {
        state.dock = Some(dock);
        if state.clock != clock {
            state.drawn = None;
        }
        state.clock = clock.clone();
        state.window
    });
    // SAFETY: Only asks whether the handle still names a window (Explorer
    // restarting destroys the widget with its desktop owner).
    let window = existing.filter(|&window| unsafe { IsWindow(Some(window)) }.as_bool());
    let window = match window {
        Some(window) => window,
        None => match create() {
            Ok(window) => {
                STATE.with_borrow_mut(|state| {
                    state.window = Some(window);
                    state.drawn = None;
                });
                window
            }
            Err(error) => {
                eprintln!("docklume: desktop clock: {error:#}");
                return;
            }
        },
    };
    let mut style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if clock.locked {
        style |= WS_EX_TRANSPARENT;
    }
    // SAFETY: Our own live window.
    unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, style.0 as isize) };
    draw(window, true);
    // SAFETY: Our own live window.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SetTimer(Some(window), TIMER, 200, None);
    }
}

/// Puts the widget back on a screen after the resolution or monitors change.
pub fn replace() {
    if let Some(window) = STATE.with_borrow(|state| state.window) {
        draw(window, true);
    }
}

pub fn remove() {
    if let Some(window) = STATE.with_borrow_mut(|state| state.window.take()) {
        // SAFETY: Our own window on its thread.
        unsafe {
            let _ = KillTimer(Some(window), TIMER);
            let _ = DestroyWindow(window);
        }
    }
}

fn create() -> Result<HWND> {
    // SAFETY: Static class data; the owner is the desktop window, which keeps
    // the widget visible when "Show desktop" is used.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let desktop = FindWindowW(w!("Progman"), None).ok();
        Ok(CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Docklume clock"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            desktop,
            None,
            Some(instance.into()),
            None,
        )?)
    }
}

/// Saved position if it is still on a screen, else the primary screen's top right.
fn position(clock: &DeskClock, width: i32, height: i32, margin: i32) -> (i32, i32) {
    if let (Some(x), Some(y)) = (clock.x, clock.y) {
        let area = RECT { left: x, top: y, right: x + width, bottom: y + height };
        // SAFETY: Read-only query with a local rectangle.
        if !unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONULL) }.is_invalid() {
            return (x, y);
        }
    }
    // SAFETY: Read-only system query.
    let screen = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    ((screen - width - margin).max(0), margin)
}

fn draw(window: HWND, place: bool) {
    // SAFETY: Returns the time by value.
    let now = unsafe { GetLocalTime() };
    let Some(clock) = STATE.with_borrow_mut(|state| {
        let second = if state.clock.seconds { now.wSecond } else { 0 };
        let key = (now.wDay, now.wHour, now.wMinute, second);
        if !place && state.drawn == Some(key) {
            return None;
        }
        state.drawn = Some(key);
        Some(state.clock.clone())
    }) else {
        return;
    };
    // SAFETY: Read-only system query.
    let dpi = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let zoom = dpi * clock.scale as f32 / 100.0;
    let result = render(&clock, &now, zoom).and_then(|canvas| {
        let at = place.then(|| position(&clock, canvas.width, canvas.height, (MARGIN as f32 * dpi) as i32));
        canvas.present(window, at, (clock.opacity * 255 / 100) as u8)
    });
    if let Err(error) = result {
        eprintln!("docklume: desktop clock: {error:#}");
    }
}

/// Writes a change made on the widget to the settings file and has the dock
/// reload it, which redraws the widget.
fn change(edit: impl FnOnce(&mut DeskClock)) {
    let saved = docklume_config::update(&docklume_config::default_path(), |mut config| {
        edit(&mut config.desk_clock);
        config
    });
    match saved {
        Ok(config) => {
            let Some(dock) = STATE.with_borrow(|state| state.dock) else {
                return;
            };
            // SAFETY: Registers (or finds) a message and posts it with no data.
            unsafe {
                let changed = RegisterWindowMessageW(docklume_shell::dock_link::CONFIG_CHANGED);
                let _ = PostMessageW(Some(dock), changed, WPARAM(0), LPARAM(0));
            }
            drop(config);
        }
        Err(error) => eprintln!("docklume: desktop clock: {error}"),
    }
}

fn open_settings() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe.with_file_name("docklume-settings.exe")).spawn();
    }
}

fn show_menu(window: HWND, anchor: POINT) {
    let clock = STATE.with_borrow(|state| state.clock.clone());
    let styles = [
        (ClockStyle::Digital, "Digital"),
        (ClockStyle::Tiles, "Flip tiles"),
        (ClockStyle::Analog, "Analog"),
        (ClockStyle::Rings, "Rings"),
    ];
    let check = |command: u32, label: &str, checked: bool| menu::MenuItem::Action {
        command,
        label: label.to_owned(),
        checked,
        enabled: true,
    };
    let mut items: Vec<menu::MenuItem> = styles
        .iter()
        .zip(1..)
        .map(|((style, label), command)| check(command, label, clock.style == *style))
        .collect();
    items.extend([
        menu::MenuItem::Separator,
        check(10, "24-hour time", clock.hour24),
        check(11, "Show seconds", clock.seconds),
        check(12, "Light text", clock.light),
        check(13, "Lock position (unlock in Settings)", clock.locked),
        menu::MenuItem::Separator,
        menu::MenuItem::action(14, "Settings\u{2026}"),
        menu::MenuItem::action(15, "Hide clock"),
    ]);
    let Some(command) = menu::show(window, &items, anchor, true, |command| match command {
        14 => Some(menu::icon::SETTINGS),
        15 => Some(menu::icon::HIDE),
        _ => None,
    }) else {
        return;
    };
    match command {
        1..=4 => change(|c| c.style = styles[command as usize - 1].0),
        10 => change(|c| c.hour24 = !c.hour24),
        11 => change(|c| c.seconds = !c.seconds),
        12 => change(|c| c.light = !c.light),
        13 => change(|c| c.locked = !c.locked),
        14 => open_settings(),
        15 => change(|c| c.enabled = false),
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => draw(hwnd, false),
        WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // A double click on a caption would maximize.
        WM_NCLBUTTONDBLCLK => open_settings(),
        WM_NCRBUTTONUP => {
            let point = POINT {
                x: i32::from((l.0 & 0xFFFF) as u16 as i16),
                y: i32::from(((l.0 >> 16) & 0xFFFF) as u16 as i16),
            };
            show_menu(hwnd, point);
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: For this message `l` points to a WINDOWPOS we may edit.
            unsafe {
                let position = &mut *(l.0 as *mut WINDOWPOS);
                if position.flags.0 & SWP_NOZORDER.0 == 0 {
                    position.hwndInsertAfter = HWND_BOTTOM;
                }
            }
        }
        WM_EXITSIZEMOVE => {
            let mut area = RECT::default();
            // SAFETY: Reads our own window's rectangle.
            if unsafe { GetWindowRect(hwnd, &mut area) }.is_ok() {
                change(|c| {
                    c.x = Some(area.left);
                    c.y = Some(area.top);
                });
            }
        }
        // SAFETY: Default handling with the original arguments.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn twelve_hour_clock_shows_twelve_not_zero() {
        assert_eq!(hour_text(0, false), ("12".into(), "AM"));
        assert_eq!(hour_text(12, false), ("12".into(), "PM"));
        assert_eq!(hour_text(13, false), ("01".into(), "PM"));
        assert_eq!(hour_text(0, true), ("00".into(), ""));
    }

    /// Draws every look; with `DOCKLUME_CLOCK_PREVIEW=<folder>` also writes
    /// them as PNG files to check by eye.
    #[test]
    fn every_look_draws_something() {
        let now = SYSTEMTIME { wYear: 2026, wMonth: 12, wDayOfWeek: 5, wDay: 4, wHour: 13, wMinute: 36, wSecond: 42, ..Default::default() };
        let folder = std::env::var("DOCKLUME_CLOCK_PREVIEW").ok();
        for (name, style) in [("digital", ClockStyle::Digital), ("tiles", ClockStyle::Tiles), ("analog", ClockStyle::Analog), ("rings", ClockStyle::Rings)] {
            for light in [true, false] {
                let clock = DeskClock { style, light, locked: true, seconds: name != "tiles" && name != "digital", ..DeskClock::default() };
                let mut canvas = render(&clock, &now, 1.5).unwrap();
                let (width, height) = (canvas.width as u32, canvas.height as u32);
                let pixels = canvas.pixels().to_vec();
                assert!(pixels.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).count() > 500, "{name}");
                if let Some(folder) = &folder {
                    let png = docklume_imaging::encode_png(&docklume_imaging::Bgra { width, height, bgra: pixels }).unwrap();
                    std::fs::write(format!("{folder}/{name}-{}.png", if light { "light" } else { "dark" }), png).unwrap();
                }
            }
        }
    }
}
