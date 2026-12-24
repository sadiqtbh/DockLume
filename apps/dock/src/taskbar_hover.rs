//! Docklume's hover magnification over the Windows taskbar, with the dock off.
//!
//! Windows 11 offers no way to resize its taskbar icons, and this runs no
//! code in Explorer. Instead it reads where the app buttons are through UI
//! Automation and draws larger copies of their icons in a window on top that
//! lets every click through. It rests, polling the pointer, until the pointer
//! is over the taskbar.
//!
//! Custom icons stay on the taskbar while it rests too: the same window paints
//! over just those icons, which also covers Store apps, whose taskbar icons
//! Windows does not let anyone change.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use docklume_config::Config;
use docklume_core::{
    layout::{ItemKind, Layout, Rect, Slot},
    magnify::{Magnifier, magnify_in_place},
};
use docklume_imaging::lanczos_square_premultiplied;
use docklume_shell::{custom_icons, icons::IconImage, icons::load_icon, tracker::normalize_id};
use crate::app::{RANGE_IN_ICONS, animation_speed};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Dwm::DwmFlush,
        Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY},
        Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
                UIA_BoundingRectanglePropertyId,
            },
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            Shell::{IShellItem2, SHCreateItemFromParsingName},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
                GA_ROOT, GWLP_HWNDPARENT, GetAncestor, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
                HWND_TOPMOST, IsWindow, MSG, PM_REMOVE, SetWindowLongPtrW,
                PeekMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, TranslateMessage, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::layered::Canvas;

const CLASS: PCWSTR = w!("Docklume.TaskbarHover");
/// Windows 11 draws taskbar icons this large at 96 DPI.
const REST: f32 = 24.0;
const SMALL_REST: f32 = 16.0;
/// Pointer polling while it is elsewhere, and while animating.
const IDLE: Duration = Duration::from_millis(80);
const FRAME: Duration = Duration::from_millis(15);
/// How long a list of buttons is used while the pointer stays on the taskbar.
/// Also how soon the custom icons follow their buttons when an app opens or
/// closes and the row moves.
const FRESH: Duration = Duration::from_millis(200);
/// And while it is elsewhere, so the list is ready when the pointer arrives.
const STALE: Duration = Duration::from_secs(2);
/// Between checks while custom icons are held over the taskbar, and between
/// fresh copies of the taskbar behind them.
const COVER_TICK: Duration = Duration::from_millis(30);
const COVER_READ: Duration = Duration::from_millis(120);
/// How long after the magnified row goes before the screen is trusted again,
/// and how often the resting taskbar is copied.
const SETTLE: Duration = Duration::from_millis(300);
const RESTING: Duration = Duration::from_millis(250);
/// After a failure: Windows refuses to draw while it is locked, asleep or
/// starting Explorer again, and all of those pass.
const RECOVER: Duration = Duration::from_secs(1);
/// Between tries to measure the icons, until one works.
const REMEASURE: Duration = Duration::from_secs(2);
/// Before asking again for an icon Windows did not give, doubling each time.
/// Right after sign-in its list of apps is not ready.
const RETRY: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(600);
/// Seconds the icons take to grow and to settle back at normal speed.
const GROW: f32 = 0.28;
const SHRINK: f32 = 0.24;
/// The longest step the growth takes in one frame, so a slow frame does not
/// make the icons jump.
const STEP: f32 = 1.0 / 50.0;
/// How far the pointer moves with the button down before it is a drag.
const DRAG: i32 = 5;
const GLIDE: f32 = 45.0;
const SOURCE: u32 = 96;

#[derive(Clone, Default, PartialEq)]
struct Settings {
    zoom: u32,
    /// Whether icons grow under the pointer.
    magnify: bool,
    overrides: BTreeMap<String, String>,
}

struct Running {
    settings: Arc<Mutex<Settings>>,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts, updates or stops the effect to match the settings.
pub fn configure(config: &Config, animations: bool) {
    let magnify = !config.dock_enabled
        && config.windows_taskbar.animation
        && !config.reduced_motion
        && animations;
    let custom = !config.dock_enabled
        && config.windows_taskbar.icons
        && !config.icon_overrides.is_empty();
    if crate::preview_mode() || !(magnify || custom) {
        stop();
        return;
    }
    let settings = Settings {
        zoom: config.windows_taskbar.zoom,
        magnify,
        // Custom icons show in the effect when they are on for the taskbar.
        overrides: if config.windows_taskbar.icons {
            config.icon_overrides.clone()
        } else {
            BTreeMap::new()
        },
    };
    let mut running = locked(&RUNNING);
    if let Some(running) = running.as_ref().filter(|r| !r.thread.is_finished()) {
        *locked(&running.settings) = settings;
        return;
    }
    let settings = Arc::new(Mutex::new(settings));
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (settings, stop) = (Arc::clone(&settings), Arc::clone(&stop));
        thread::spawn(move || run(&settings, &stop))
    };
    *running = Some(Running { settings, stop, thread });
}

pub fn stop() {
    if let Some(running) = locked(&RUNNING).take() {
        running.stop.store(true, Ordering::Release);
        let _ = running.thread.join();
    }
}

#[derive(Clone)]
struct Button {
    /// The button's rectangle on screen.
    area: RECT,
    /// The app's AppUserModelID, from the button's automation id; for Windows'
    /// own buttons, their automation id.
    app: String,
    /// Start, Search and the like: drawn from a picture of the taskbar.
    system: bool,
}

/// Windows' buttons in the same row as the apps. They move with the others,
/// so an enlarged app icon never lands on them.
const SYSTEM_BUTTONS: [&str; 3] = ["StartButton", "SearchButton", "TaskViewButton"];

/// What is read from the screen for one button before the effect covers it.
struct Under {
    /// The running indicator below the icon, which moves with it.
    mark: Vec<u8>,
    /// The icon as the taskbar shows it, for buttons with no picture of their own.
    picture: Vec<u8>,
    /// `picture` enlarged to the largest size, filled on first use.
    large: Vec<u8>,
    /// How the button's background differs from the bare taskbar, one BGR
    /// triple per row: the highlight of the app in use. Empty for none.
    tile: Vec<[i16; 3]>,
}

/// The taskbar as read while the overlay is hidden.
#[derive(Default)]
struct Snapshot {
    /// Side of the taskbar's resting icons, in physical pixels.
    rest: f32,
    /// One-pixel columns of bare taskbar at the edges of the buttons, with
    /// where on screen each was read. The taskbar's colour changes across its
    /// width, so the row is repainted from several of them.
    bare: Vec<(i32, Vec<u8>)>,
    buttons: HashMap<String, Under>,
}

/// Rows at the bottom of the taskbar, in logical pixels, that the icon box
/// stays out of, and the taller band below the icon that is searched for the
/// running indicator.
const MARK_HEIGHT: f32 = 6.0;
const MARK_BAND: f32 = 11.0;
const MARK_WIDTH: f32 = 20.0;

/// One copy of the taskbar, taken while the overlay is hidden. Reading the
/// screen is slow, so it is read once and cut up from memory.
struct Shot {
    area: RECT,
    /// Opaque BGRA, top row first.
    pixels: Vec<u8>,
}

impl Shot {
    fn take(area: RECT) -> Option<Self> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let mut canvas = Canvas::new(width, height).ok()?;
        // SAFETY: The screen DC is released right after the copy.
        unsafe {
            let screen = GetDC(None);
            let copied = BitBlt(canvas.dc, 0, 0, canvas.width, canvas.height, Some(screen), area.left, area.top, SRCCOPY);
            ReleaseDC(None, screen);
            copied.ok()?;
        }
        let area = RECT { right: area.left + canvas.width, bottom: area.top + canvas.height, ..area };
        let mut pixels = canvas.pixels().to_vec();
        pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        Some(Self { area, pixels })
    }

    /// The part at `(x, y)` on screen; `None` unless all of it was copied.
    fn crop(&self, x: i32, y: i32, width: i32, height: i32) -> Option<Vec<u8>> {
        let area = &self.area;
        if x < area.left || y < area.top || x + width > area.right || y + height > area.bottom || width <= 0 || height <= 0 {
            return None;
        }
        let stride = (area.right - area.left) * 4;
        let mut part = Vec::with_capacity((width * height * 4) as usize);
        for row in y - area.top..y - area.top + height {
            let start = (row * stride + (x - area.left) * 4) as usize;
            part.extend_from_slice(self.pixels.get(start..start + (width * 4) as usize)?);
        }
        Some(part)
    }
}

/// Reads the app buttons of the taskbar through UI Automation.
fn read_buttons(automation: &IUIAutomation, taskbar: HWND) -> windows::core::Result<Vec<Button>> {
    // SAFETY: UI Automation interfaces used on the thread that created them.
    unsafe {
        let root = automation.ElementFromHandle(taskbar)?;
        let all = automation.CreateTrueCondition()?;
        // Both properties come back with the list, in one trip to Explorer
        // instead of two for every element.
        let wanted = automation.CreateCacheRequest()?;
        wanted.AddProperty(UIA_AutomationIdPropertyId)?;
        wanted.AddProperty(UIA_BoundingRectanglePropertyId)?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &all, &wanted)?;
        let mut buttons = Vec::new();
        for index in 0..found.Length()? {
            let Ok(element) = found.GetElement(index) else {
                continue;
            };
            let Ok(id) = element.CachedAutomationId() else {
                continue;
            };
            let id = id.to_string();
            let (app, system) = match id.strip_prefix("Appid: ") {
                Some(app) => (app.to_owned(), false),
                None if SYSTEM_BUTTONS.contains(&id.as_str()) => (id, true),
                None => continue,
            };
            // A button that is just closing must not lose all the others.
            let Ok(area) = element.CachedBoundingRectangle() else {
                continue;
            };
            if area.right > area.left && area.bottom > area.top {
                buttons.push(Button { area, app, system });
            }
        }
        buttons.sort_by_key(|button| button.area.left);
        Ok(buttons)
    }
}

/// The ids a custom icon may have been saved under for this taskbar button, and
/// whether Windows knew the app; if not, some may be missing for now.
fn candidates(app: &str) -> (Vec<String>, bool) {
    let mut known = false;
    let parsing = format!("shell:AppsFolder\\{app}");
    let mut ids = vec![parsing.clone()];
    if app.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        ids.push(format!(
            "{}\\explorer.exe",
            std::env::var("WINDIR").unwrap_or_default()
        ));
    }
    // SAFETY: The returned string is copied, then freed with the COM allocator.
    unsafe {
        if let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(parsing.as_str()), None)
        {
            known = true;
            if let Ok(target) = item.GetString(&PKEY_Link_TargetParsingPath) {
                if let Ok(path) = target.to_string() {
                    ids.push(normalize_id(&path));
                }
                CoTaskMemFree(Some(target.0.cast()));
            }
        }
    }
    if Path::new(app).is_absolute() {
        ids.push(normalize_id(app));
    }
    (ids, known)
}

/// Paints over one icon: `column`, a single column of the bare button beside
/// it, is stretched across the box at `(x, y)`, `side` pixels wide.
fn patch(target: &mut [u8], width: i32, height: i32, column: &[u8], at: (i32, i32), side: i32) {
    for (row, colour) in (at.1..).zip(column.chunks_exact(4)) {
        for x in at.0.max(0)..(at.0 + side).min(width) {
            if row < 0 || row >= height {
                continue;
            }
            let to = ((row * width + x) * 4) as usize;
            if let Some(pixel) = target.get_mut(to..to + 4) {
                pixel.copy_from_slice(colour);
            }
        }
    }
}

/// The app's picture, and whether it is final: not while Windows does not know
/// the app yet or the chosen picture could not be read.
fn app_icon(app: &str, overrides: &BTreeMap<String, String>) -> (Option<IconImage>, bool) {
    let (ids, known) = candidates(app);
    let chosen = overrides
        .iter()
        .find(|(key, _)| ids.iter().any(|id| id.eq_ignore_ascii_case(key)))
        .map(|(_, file)| custom_icons::load(Path::new(file), SOURCE).ok());
    let readable = !matches!(chosen, Some(None));
    let icon = chosen
        .flatten()
        .or_else(|| ids.iter().find_map(|id| load_icon(id, SOURCE).ok()));
    let is_final = known && readable && icon.is_some();
    (icon, is_final)
}

/// Draws the premultiplied BGRA square `source` over `target`, `side` pixels
/// wide with its top left at `(x, y)`. Positions and sizes are not rounded to
/// whole pixels, so a slow movement glides instead of stepping.
fn draw(target: &mut [u8], width: i32, height: i32, source: &[u8], source_side: i32, x: f32, y: f32, side: f32) {
    if side <= 0.0 || source_side <= 0 || source.len() < (source_side * source_side * 4) as usize {
        return;
    }
    let step = source_side as f32 / side;
    // Outside the picture is clear, which also smooths its edges.
    let pixel = |column: i32, row: i32, channel: usize| {
        if column < 0 || row < 0 || column >= source_side || row >= source_side {
            0.0
        } else {
            f32::from(source[((row * source_side + column) * 4) as usize + channel])
        }
    };
    for ty in (y.floor() as i32).max(0)..((y + side).ceil() as i32).min(height) {
        for tx in (x.floor() as i32).max(0)..((x + side).ceil() as i32).min(width) {
            let mut sum = [0.0f32; 4];
            // Four samples per pixel keep shrunk pictures from shimmering.
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let u = (tx as f32 + dx - x) * step - 0.5;
                let v = (ty as f32 + dy - y) * step - 0.5;
                let (column, row) = (u.floor(), v.floor());
                let (fx, fy) = (u - column, v - row);
                let (column, row) = (column as i32, row as i32);
                for (channel, total) in sum.iter_mut().enumerate() {
                    let top = pixel(column, row, channel) * (1.0 - fx) + pixel(column + 1, row, channel) * fx;
                    let under = pixel(column, row + 1, channel) * (1.0 - fx) + pixel(column + 1, row + 1, channel) * fx;
                    *total += top * (1.0 - fy) + under * fy;
                }
            }
            let to = ((ty * width + tx) * 4) as usize;
            let Some(t) = target.get_mut(to..to + 4) else {
                continue;
            };
            let keep = 1.0 - sum[3] / 4.0 / 255.0;
            for (value, total) in t.iter_mut().zip(sum) {
                *value = (total / 4.0 + f32::from(*value) * keep + 0.5).min(255.0) as u8;
            }
        }
    }
}

#[derive(Default)]
struct Icons {
    /// By app; `None` when Windows has no picture for it.
    loaded: HashMap<String, Option<IconImage>>,
    sized: HashMap<(String, u32), Vec<u8>>,
    /// Whether the person chose a picture for an app.
    custom: HashMap<String, bool>,
    /// Apps to ask Windows about again.
    misses: HashMap<String, Miss>,
}

/// An answer that may only be missing for now.
struct Miss {
    wait: Duration,
    /// `None` while it is being asked again.
    due: Option<Instant>,
}

impl Icons {
    fn load(&mut self, app: &str, overrides: &BTreeMap<String, String>) {
        if !self.loaded.contains_key(app) {
            let (icon, is_final) = app_icon(app, overrides);
            self.loaded.insert(app.to_owned(), icon);
            if !is_final {
                self.missed(app, Instant::now());
            }
        }
    }

    fn source(&mut self, app: &str, overrides: &BTreeMap<String, String>) -> Option<&IconImage> {
        self.load(app, overrides);
        self.loaded.get(app)?.as_ref()
    }

    fn missed(&mut self, app: &str, now: Instant) {
        let miss = self
            .misses
            .entry(app.to_owned())
            .or_insert(Miss { wait: RETRY / 2, due: None });
        if miss.due.is_none() {
            miss.wait = (miss.wait * 2).min(RETRY_MAX);
            miss.due = Some(now + miss.wait);
        }
    }

    /// Forgets one app whose retry is due, so that it is read again on use.
    fn retry(&mut self, now: Instant) {
        let due = self
            .misses
            .iter_mut()
            .find(|(_, miss)| miss.due.is_some_and(|due| due <= now));
        if let Some((app, miss)) = due {
            miss.due = None;
            self.loaded.remove(app);
            self.custom.remove(app);
            self.sized.retain(|(sized, _), _| sized != app);
        }
    }

    /// The app's picture resampled once to `side`, the largest it is drawn at.
    fn at(&mut self, app: &str, side: u32, overrides: &BTreeMap<String, String>) -> Option<&[u8]> {
        self.load(app, overrides);
        let source = self.loaded.get(app)?.as_ref()?;
        Some(
            self.sized
                .entry((app.to_owned(), side))
                .or_insert_with(|| {
                    lanczos_square_premultiplied(source.width, source.height, &source.bgra, side).bgra
                }),
        )
    }

    fn clear(&mut self) {
        self.loaded.clear();
        self.sized.clear();
        self.custom.clear();
        self.misses.clear();
    }

    fn is_custom(&mut self, app: &str, overrides: &BTreeMap<String, String>) -> bool {
        if let Some(&custom) = self.custom.get(app) {
            return custom;
        }
        let (ids, known) = candidates(app);
        let custom = overrides.keys().any(|key| ids.iter().any(|id| id.eq_ignore_ascii_case(key)));
        self.custom.insert(app.to_owned(), custom);
        if !known && !custom && !overrides.is_empty() {
            self.missed(app, Instant::now());
        }
        custom
    }
}

/// Paints bare taskbar from `from` to `to`, blending between the columns read
/// at the buttons' edges (ordered left to right, in canvas coordinates), so it
/// matches the real taskbar all along. `top` is the taskbar's top edge.
fn backdrop(target: &mut [u8], width: i32, height: i32, columns: &[(i32, &[u8])], from: i32, to: i32, top: i32) {
    let columns: Vec<_> = columns.iter().filter(|(_, c)| !c.is_empty()).collect();
    let (Some(first), Some(last)) = (columns.first(), columns.last()) else {
        return;
    };
    let mut next = 0;
    for x in from.max(0)..to.min(width) {
        while next < columns.len() && columns[next].0 <= x {
            next += 1;
        }
        let left = if next == 0 { first } else { columns[next - 1] };
        let right = if next == columns.len() { last } else { columns[next] };
        let span = (right.0 - left.0).max(1);
        let t = (x - left.0).clamp(0, span);
        let rows = (left.1.len().min(right.1.len()) / 4) as i32;
        for row in 0..rows.min(height - top) {
            let at = (row * 4) as usize;
            let pixel = (((top + row) * width + x) * 4) as usize;
            if let Some(pixel) = target.get_mut(pixel..pixel + 4) {
                for channel in 0..4 {
                    let mixed = i32::from(left.1[at + channel]) * (span - t) + i32::from(right.1[at + channel]) * t;
                    pixel[channel] = ((mixed + span / 2) / span) as u8;
                }
            }
        }
    }
}

/// Copies the pixels of a `size` picture that are not clear into `target`,
/// with its top left at `(x, y)`.
fn paste(target: &mut [u8], width: i32, height: i32, source: &[u8], size: (i32, i32), at: (i32, i32)) {
    for row in 0..size.1 {
        for column in 0..size.0 {
            let (tx, ty) = (at.0 + column, at.1 + row);
            if tx < 0 || ty < 0 || tx >= width || ty >= height {
                continue;
            }
            let from = ((row * size.0 + column) * 4) as usize;
            let to = ((ty * width + tx) * 4) as usize;
            let (Some(s), Some(t)) = (source.get(from..from + 4), target.get_mut(to..to + 4)) else {
                continue;
            };
            if s[3] != 0 {
                t.copy_from_slice(s);
            }
        }
    }
}

/// Where the icon of one button is on screen, in physical pixels.
#[derive(Clone, Copy)]
struct Parts {
    centre: i32,
    /// Side of the resting icon, and its top edge.
    icon: i32,
    top: i32,
}

impl Parts {
    fn new(area: &RECT, rest: f32) -> Self {
        let icon = rest.round() as i32;
        Self {
            centre: (area.left + area.right) / 2,
            icon,
            top: (area.top + area.bottom) / 2 - icon / 2,
        }
    }
}

/// The longer side of what `inked` marks in a `side` by `side` square.
fn extent(side: i32, inked: impl Fn(i32, i32) -> bool) -> Option<i32> {
    let (mut left, mut top, mut right, mut bottom) = (side, side, -1, -1);
    for y in 0..side {
        for x in 0..side {
            if inked(x, y) {
                (left, top) = (left.min(x), top.min(y));
                (right, bottom) = (right.max(x), bottom.max(y));
            }
        }
    }
    (right >= left).then(|| (right - left + 1).max(bottom - top + 1))
}

/// The icon box the taskbar draws into, measured from the screen: how far each
/// app's icon reaches there, compared with how far it reaches in its own
/// picture. Windows' size differs with its settings, so it is not assumed.
/// `skip` marks the buttons under an icon of ours, which would measure itself.
fn measure(
    shot: &Shot,
    buttons: &[Button],
    bar: &RECT,
    dpi: f32,
    icons: &mut Icons,
    overrides: &BTreeMap<String, String>,
    skip: impl Fn(usize) -> bool,
) -> Option<f32> {
    let bar_height = bar.bottom - bar.top;
    let side = bar_height - 2 * (MARK_HEIGHT * dpi).round() as i32;
    let mut boxes: Vec<f32> = buttons
        .iter()
        .enumerate()
        .filter(|(index, button)| !button.system && !skip(*index))
        .filter_map(|(_, button)| {
            let centre = (button.area.left + button.area.right) / 2;
            let top = (button.area.top + button.area.bottom) / 2 - side / 2;
            let seen = shot.crop(centre - side / 2, top, side, side)?;
            // Bare taskbar, in the same rows, just outside the first button.
            let edge = buttons.first()?.area.left - (4.0 * dpi).round() as i32;
            let bare = shot.crop(edge.max(bar.left), top, 1, side)?;
            let shown = extent(side, |x, y| {
                let (at, row) = (((y * side + x) * 4) as usize, (y * 4) as usize);
                (0..3).any(|c| seen[at + c].abs_diff(bare[row + c]) > 24)
            })?;
            let image = icons.source(&button.app, overrides)?;
            let width = image.width as i32;
            let own = extent(width, |x, y| image.bgra[((y * width + x) * 4 + 3) as usize] > 96)?;
            Some(shown as f32 * width as f32 / own as f32)
        })
        .collect();
    boxes.sort_by(f32::total_cmp);
    let middle = *boxes.get(boxes.len() / 2)?;
    Some(middle.round().clamp((16.0 * dpi).round(), side as f32))
}

/// The taskbar's icon size, kept until the taskbar changes size or scale. A
/// guess stands in only until it can be measured.
#[derive(Default)]
struct IconSize {
    /// The taskbar height and DPI it is for.
    bar: (i32, i32),
    side: f32,
    measured: bool,
    tried: Option<Instant>,
}

impl IconSize {
    fn update(&mut self, bar: (i32, i32), now: Instant, guess: f32, measure: impl FnOnce() -> Option<f32>) {
        if self.bar != bar || self.side <= 0.0 {
            *self = Self { bar, side: guess, ..Self::default() };
        }
        if self.measured || self.tried.is_some_and(|at| now.duration_since(at) < REMEASURE) {
            return;
        }
        self.tried = Some(now);
        if let Some(side) = measure() {
            self.side = side;
            self.measured = true;
        }
    }
}

/// How a column inside a button differs from the bare column at its edge;
/// empty unless enough rows differ to be a highlight.
fn highlight(inside: &[u8], edge: &[u8]) -> Vec<[i16; 3]> {
    let delta: Vec<[i16; 3]> = inside
        .chunks_exact(4)
        .zip(edge.chunks_exact(4))
        .map(|(a, b)| std::array::from_fn(|c| i16::from(a[c]) - i16::from(b[c])))
        .collect();
    let marked = delta.iter().filter(|d| d.iter().any(|v| v.abs() > 4)).count();
    if marked * 3 > delta.len() { delta } else { Vec::new() }
}

/// The part of the taskbar copied for the running indicator: it must reach
/// above the indicator without taking in any of the icon.
fn mark_size(bar_height: i32, rest: f32, dpi: f32) -> (i32, i32) {
    let below = (bar_height - rest.round() as i32) / 2 - 1;
    ((MARK_WIDTH * dpi).round() as i32, ((MARK_BAND * dpi).round() as i32).min(below.max(0)))
}

/// Leaves only the indicator in `band`: pixels like the button's background in
/// the same row (`beside`) become clear.
fn indicator(mut band: Vec<u8>, beside: &[u8], width: i32) -> Vec<u8> {
    for (row, background) in band.chunks_exact_mut((width.max(1) * 4) as usize).zip(beside.chunks_exact(4)) {
        for pixel in row.chunks_exact_mut(4) {
            if (0..3).all(|c| pixel[c].abs_diff(background[c]) <= 10) {
                pixel[3] = 0;
            }
        }
    }
    band
}

/// Reads one copy of the taskbar. `buttons` must be ordered left to right.
fn snapshot(shot: &Shot, buttons: &[Button], bar: &RECT, rest: f32, dpi: f32) -> Snapshot {
    let (Some(first), Some(last)) = (buttons.first(), buttons.last()) else {
        return Snapshot::default();
    };
    let inset = (4.0 * dpi).round() as i32;
    let bar_height = bar.bottom - bar.top;
    let mark = mark_size(bar_height, rest, dpi);
    let column = |x: i32| smooth(shot.crop(x.clamp(bar.left, bar.right - 1), bar.top, 1, bar_height).unwrap_or_default());
    let mut edges = vec![first.area.left - inset];
    edges.extend(buttons.iter().skip(1).map(|button| button.area.left));
    edges.push(last.area.right + inset);
    let bare = edges.into_iter().map(|x| (x, column(x))).collect();
    let found = buttons
        .iter()
        .map(|button| {
            let parts = Parts::new(&button.area, rest);
            let inside = column(parts.centre - parts.icon / 2 - (3.0 * dpi).round() as i32);
            let under = Under {
                mark: indicator(
                    shot.crop(parts.centre - mark.0 / 2, bar.bottom - mark.1, mark.0, mark.1).unwrap_or_default(),
                    &inside[inside.len().saturating_sub(mark.1 as usize * 4)..],
                    mark.0,
                ),
                large: Vec::new(),
                picture: shot.crop(parts.centre - parts.icon / 2, parts.top, parts.icon, parts.icon).unwrap_or_default(),
                tile: if button.system { Vec::new() } else { highlight(&inside, &column(button.area.left)) },
            };
            (button.app.clone(), under)
        })
        .collect();
    Snapshot { rest, bare, buttons: found }
}

/// Lays a highlight over the bare taskbar, `half` wide on each side of
/// `centre`, with rounded corners. `top` is the taskbar's top edge.
fn tile(target: &mut [u8], width: i32, height: i32, delta: &[[i16; 3]], centre: i32, half: i32, radius: i32, top: i32) {
    let marked = |d: &[i16; 3]| d.iter().any(|v| v.abs() > 4);
    let (Some(first), Some(last)) = (delta.iter().position(marked), delta.iter().rposition(marked)) else {
        return;
    };
    for row in first..=last {
        let y = top + row as i32;
        if y < 0 || y >= height {
            continue;
        }
        let near = ((row - first).min(last - row)) as i32;
        let inset = if near < radius {
            let up = (radius - near) as f32;
            radius - ((radius * radius) as f32 - up * up).max(0.0).sqrt() as i32
        } else {
            0
        };
        for x in (centre - half + inset).max(0)..(centre + half - inset).min(width) {
            let at = ((y * width + x) * 4) as usize;
            if let Some(pixel) = target.get_mut(at..at + 3) {
                for (value, change) in pixel.iter_mut().zip(delta[row]) {
                    *value = (i16::from(*value) + change).clamp(0, 255) as u8;
                }
            }
        }
    }
}

/// The buttons as a dock, its left edge at the first button: the same magnifier
/// as Docklume's own dock then spreads and grows them. Also returns the usual
/// distance between two buttons. `buttons` must be ordered left to right.
fn row(buttons: &[Button], rest: f32) -> Option<(Layout, f32, f32)> {
    let origin = buttons.first()?.area.left as f32;
    let mut widths: Vec<i32> = buttons.iter().map(|b| b.area.right - b.area.left).collect();
    widths.sort_unstable();
    let pitch = widths[widths.len() / 2] as f32;
    let slots = buttons
        .iter()
        .map(|button| Slot {
            kind: ItemKind::Icon,
            rect: Rect {
                x: (button.area.left + button.area.right) as f32 / 2.0 - origin - rest / 2.0,
                y: 0.0,
                width: rest,
                height: rest,
            },
        })
        .collect();
    let width = buttons.last()?.area.right as f32 - origin;
    Some((Layout { width, height: rest, slots }, origin, pitch))
}

/// Moves the growth toward full while `growing`, else back to nothing.
fn advance(progress: f32, growing: bool, seconds: f32) -> f32 {
    let change = if growing { seconds / GROW } else { -seconds / SHRINK };
    (progress + change).clamp(0.0, 1.0)
}

/// Starts and ends gently.
fn ease(progress: f32) -> f32 {
    progress * progress * (3.0 - 2.0 * progress)
}

/// `from` turning into `to`: all `to` when `amount` is 1.
fn blend(from: &[u8], to: &[u8], amount: f32) -> Vec<u8> {
    let part = (amount.clamp(0.0, 1.0) * 256.0) as u32;
    from.iter()
        .zip(to)
        .map(|(&a, &b)| ((u32::from(a) * (256 - part) + u32::from(b) * part) >> 8) as u8)
        .collect()
}

/// Evens out the grain down a column of taskbar pixels, so that stretching it
/// sideways does not leave streaks. The top rows hold the edge line and stay.
fn smooth(column: Vec<u8>) -> Vec<u8> {
    const EDGE: usize = 3;
    let rows = column.len() / 4;
    let mut even = column.clone();
    for row in EDGE..rows {
        let (from, to) = (row.saturating_sub(2).max(EDGE), (row + 3).min(rows));
        for channel in 0..4 {
            let sum: u32 = (from..to).map(|r| u32::from(column[r * 4 + channel])).sum();
            even[row * 4 + channel] = ((sum + (to - from) as u32 / 2) / (to - from) as u32) as u8;
        }
    }
    even
}

/// Moves `from` toward `to`, covering most of the way in about 50 ms at any
/// frame rate.
fn follow(from: f32, to: f32, seconds: f32) -> f32 {
    from + (to - from) * (1.0 - (-seconds * GLIDE).exp())
}

/// Makes the taskbar the overlay's owner. Windows lifts the taskbar above
/// every topmost window while Start, Search or a flyout is open, and only a
/// window it owns goes up with it; without this the real icons show through.
fn stay_above(overlay: HWND, taskbar: HWND) {
    // SAFETY: Our own window; the owner is a live window handle.
    unsafe {
        if GetWindowLongPtrW(overlay, GWLP_HWNDPARENT) != taskbar.0 as isize {
            SetWindowLongPtrW(overlay, GWLP_HWNDPARENT, taskbar.0 as isize);
        }
    }
}

/// Whether the taskbar itself is what is on screen at this button.
fn uncovered(taskbar: HWND, area: &RECT) -> bool {
    let centre = POINT { x: (area.left + area.right) / 2, y: (area.top + area.bottom) / 2 };
    // SAFETY: Read-only queries.
    unsafe { GetAncestor(WindowFromPoint(centre), GA_ROOT) == taskbar }
}

/// The taskbar copied while the pointer was elsewhere: no hover highlight and
/// nothing of ours that would be read back.
struct Resting {
    shot: Shot,
    areas: Vec<RECT>,
    at: Instant,
}

impl Resting {
    fn fits(&self, buttons: &[Button]) -> bool {
        self.areas.len() == buttons.len() && self.areas.iter().zip(buttons).all(|(a, b)| *a == b.area)
    }
}

fn contains(area: &RECT, point: POINT) -> bool {
    point.x >= area.left && point.x < area.right && point.y >= area.top && point.y < area.bottom
}

fn down(key: u16) -> bool {
    // SAFETY: Read-only key state query.
    unsafe { GetAsyncKeyState(i32::from(key)) as u16 & 0x8000 != 0 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Default handling with the original arguments.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn create_overlay() -> windows::core::Result<HWND> {
    // SAFETY: Static class data, window owned by this thread.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Docklume taskbar animation"),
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
    }
}

/// The overlay window, closed however the animation ends.
struct Overlay(HWND);

impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: Our own window, on the thread that made it.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// The thread that reads the buttons, ended however the animation ends.
struct Watcher {
    done: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Runs until `stop`, starting over after a failure: one frame Windows refused
/// used to end it and take the custom icons off the taskbar for good.
fn run(settings: &Mutex<Settings>, stop: &AtomicBool) {
    // SAFETY: Initialized and released on this thread.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    while !stop.load(Ordering::Acquire) {
        let Err(error) = animate(settings, stop) else {
            break;
        };
        eprintln!("docklume: taskbar animation: {error:#}");
        pause(RECOVER, stop);
    }
    if com.is_ok() {
        // SAFETY: Balances the call above; `animate` has released its interfaces.
        unsafe { CoUninitialize() };
    }
}

/// Sleeps for `time`, or less if `stop` is set meanwhile.
fn pause(time: Duration, stop: &AtomicBool) {
    let until = Instant::now() + time;
    while Instant::now() < until && !stop.load(Ordering::Acquire) {
        thread::sleep(IDLE);
    }
}

/// The taskbar draws 16 px icons when its small size is on (a 32 px bar),
/// and 24 px ones otherwise (48 px).
fn rest_size(bar_height: f32) -> f32 {
    if bar_height < 40.0 { SMALL_REST } else { REST }
}

/// Keeps the list of buttons current from its own thread: UI Automation takes
/// long enough that reading it between frames stalled the movement.
fn watch(buttons: &Mutex<Vec<Button>>, over: &AtomicBool, stop: &AtomicBool) {
    // SAFETY: Initialized and released on this thread.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.is_err() {
        return;
    }
    while !stop.load(Ordering::Acquire) {
        // SAFETY: Creates an in-process COM object on this thread.
        let automation: windows::core::Result<IUIAutomation> =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) };
        let Ok(automation) = automation else {
            pause(RECOVER, stop);
            continue;
        };
        let mut read_at: Option<Instant> = None;
        while !stop.load(Ordering::Acquire) {
            let wait = if over.load(Ordering::Acquire) { FRESH } else { STALE };
            if read_at.is_none_or(|at| at.elapsed() >= wait) {
                // SAFETY: Read-only query.
                if let Ok(taskbar) = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
                    && let Ok(fresh) = read_buttons(&automation, taskbar)
                    && !fresh.is_empty()
                {
                    *locked(buttons) = fresh;
                }
                read_at = Some(Instant::now());
            }
            thread::sleep(IDLE);
        }
    }
    // SAFETY: Balances the call above, after the interfaces are gone.
    unsafe { CoUninitialize() };
}

fn animate(settings: &Mutex<Settings>, stop: &AtomicBool) -> anyhow::Result<()> {
    let mut window = Overlay(create_overlay()?);
    let read = Arc::new(Mutex::new(Vec::new()));
    let watching = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let _watcher = Watcher {
        done: Arc::clone(&done),
        thread: Some({
            let (read, watching) = (Arc::clone(&read), Arc::clone(&watching));
            thread::spawn(move || watch(&read, &watching, &done))
        }),
    };
    let mut icons = Icons::default();
    let mut current = Settings::default();
    let mut buttons: Vec<Button> = Vec::new();
    let mut canvas: Option<Canvas> = None;
    // Where the left button went down, to tell a drag from a click.
    let mut press: Option<POINT> = None;
    // How far the growth has got, from 0 to 1; `ease` shapes it.
    let mut progress = 0.0f32;
    let mut pointer_x = 0;
    // Where the magnification is centred; it follows the pointer smoothly.
    let mut glide = 0.0f32;
    let mut shown = false;
    // Which of the two pictures the window holds: the magnified row, or only
    // the custom icons at rest.
    let mut magnifying = false;
    let mut cover_read: Option<Instant> = None;
    let mut size = IconSize::default();
    let mut resting: Option<Resting> = None;
    let mut settle = Instant::now();
    let mut held: Vec<u8> = Vec::new();
    let mut seen = Snapshot::default();
    let mut suppressed = false;
    let mut last = Instant::now();
    while !stop.load(Ordering::Acquire) {
        // SAFETY: Pumps this thread's own messages.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let latest = locked(settings).clone();
        if latest != current {
            if latest.overrides != current.overrides {
                icons.clear();
            } else if latest.zoom != current.zoom {
                // Pictures of a size that is no longer drawn.
                icons.sized.clear();
            }
            cover_read = None;
            held.clear();
            current = latest;
        }

        // A restarted Explorer takes the window with it.
        // SAFETY: Read-only query.
        if !unsafe { IsWindow(Some(window.0)) }.as_bool() {
            window = Overlay(create_overlay()?);
            shown = false;
            magnifying = false;
            cover_read = None;
            held.clear();
        }
        let overlay = window.0;
        let mut cursor = POINT::default();
        let mut bar = RECT::default();
        // SAFETY: Read-only queries into locals.
        let taskbar = unsafe {
            let _ = GetCursorPos(&mut cursor);
            FindWindowW(w!("Shell_TrayWnd"), None)
                .ok()
                .filter(|&hwnd| GetWindowRect(hwnd, &mut bar).is_ok())
        };
        if let Some(taskbar) = taskbar {
            stay_above(overlay, taskbar);
        }
        // Only while the taskbar itself is under the pointer: not while it is
        // hidden, or covered by a full-screen app, a menu or a flyout.
        let over = taskbar.is_some_and(|taskbar| {
            // SAFETY: Read-only queries.
            contains(&bar, cursor)
                && unsafe { GetAncestor(WindowFromPoint(cursor), GA_ROOT) } == taskbar
        });
        // A right click or a drag opens something the effect must not cover.
        if over && down(VK_RBUTTON.0) {
            suppressed = true;
        } else if !over && !down(VK_RBUTTON.0) && !down(VK_LBUTTON.0) {
            suppressed = false;
        }
        // A click while magnified moves the highlight to the app now in use.
        let clicked = press.filter(|&from| {
            magnifying && !down(VK_LBUTTON.0) && (cursor.x - from.x).abs().max((cursor.y - from.y).abs()) <= DRAG
        });
        // Dragging an icon to a new place must show the real taskbar.
        if !down(VK_LBUTTON.0) {
            press = None;
        } else if press.is_none() && over {
            press = Some(cursor);
        }
        let dragging = press.is_some_and(|from| (cursor.x - from.x).abs().max((cursor.y - from.y).abs()) > DRAG);

        buttons.clone_from(&locked(&read));
        if !magnifying {
            icons.retry(Instant::now());
        }
        let custom: Vec<usize> = (0..buttons.len())
            .filter(|&i| !buttons[i].system && icons.is_custom(&buttons[i].app, &current.overrides))
            .collect();
        if let Some(button) = clicked.and_then(|at| buttons.iter().find(|b| !b.system && contains(&b.area, at))) {
            let mine = seen.buttons.get_mut(&button.app).map(|under| std::mem::take(&mut under.tile));
            if mine.is_some_and(|tile| tile.is_empty()) {
                let moved = seen.buttons.values_mut().find(|under| !under.tile.is_empty()).map(|under| std::mem::take(&mut under.tile));
                if let (Some(tile), Some(under)) = (moved, seen.buttons.get_mut(&button.app)) {
                    under.tile = tile;
                }
            }
        }
        // Held icons must follow the taskbar's buttons closely.
        watching.store(over || !custom.is_empty(), Ordering::Release);

        if !over && !magnifying {
            // One app a turn, so the first hover does not wait for every picture.
            if let Some(button) = buttons.iter().find(|b| !b.system && !icons.loaded.contains_key(&b.app)) {
                icons.source(&button.app, &current.overrides);
            }
        }

        let near = current.magnify
            && over
            && !suppressed
            && !dragging
            && buttons.iter().any(|button| {
                let width = button.area.right - button.area.left;
                cursor.x > button.area.left - width && cursor.x < button.area.right + width
            });
        if near {
            pointer_x = cursor.x;
        }
        // Keep a clean copy of the taskbar ready for the next time.
        if current.magnify
            && !over
            && !magnifying
            && !buttons.is_empty()
            && Instant::now() >= settle
            && resting.as_ref().is_none_or(|r| r.at.elapsed() >= RESTING || !r.fits(&buttons))
            && let Some(taskbar) = taskbar
            && buttons.iter().all(|button| uncovered(taskbar, &button.area))
            && let Some(shot) = Shot::take(bar)
        {
            let areas = buttons.iter().map(|button| button.area).collect();
            resting = Some(Resting { shot, areas, at: Instant::now() });
        }
        let elapsed = last.elapsed().as_secs_f32().min(0.05);
        last = Instant::now();
        // The first step is one frame, however long the loop slept before it.
        let step = elapsed.min(if magnifying { STEP } else { 1.0 / 60.0 }) * animation_speed();
        progress = advance(progress, near, step);
        if suppressed || dragging {
            progress = 0.0;
        }

        if (!near && progress <= 0.0) || buttons.is_empty() {
            progress = 0.0;
            if magnifying {
                magnifying = false;
                // The screen still shows the magnified row for a moment.
                settle = Instant::now() + SETTLE;
                cover_read = None;
            }
            // The buttons whose taskbar is really on screen there: not hidden,
            // and not under a full-screen app, a menu or a flyout.
            let open: Vec<usize> = match taskbar {
                Some(taskbar) if !dragging => custom
                    .iter()
                    .copied()
                    .filter(|&i| uncovered(taskbar, &buttons[i].area))
                    .collect(),
                _ => Vec::new(),
            };
            let Some(taskbar) = taskbar.filter(|_| !open.is_empty()) else {
                if shown {
                    // SAFETY: Our own window.
                    unsafe {
                        let _ = ShowWindow(overlay, SW_HIDE);
                    }
                    shown = false;
                }
                cover_read = None;
                held.clear();
                // Short, so the movement starts as soon as the pointer arrives.
                thread::sleep(if over { FRAME } else { IDLE });
                continue;
            };
            if cover_read.is_none_or(|at| at.elapsed() >= COVER_READ) {
                // SAFETY: Read-only query.
                let dpi = unsafe { GetDpiForWindow(taskbar) }.max(96) as f32 / 96.0;
                let live;
                let shot = match resting.as_ref().filter(|r| Instant::now() < settle && r.fits(&buttons)) {
                    Some(resting) => &resting.shot,
                    None => {
                        let Some(shot) = Shot::take(bar) else {
                            thread::sleep(IDLE);
                            continue;
                        };
                        live = shot;
                        &live
                    }
                };
                // Measured once, so the icons are one size at rest and magnified.
                let bar_height = bar.bottom - bar.top;
                let guess = rest_size(bar_height as f32 / dpi) * dpi;
                size.update((bar_height, (dpi * 96.0) as i32), Instant::now(), guess, || {
                    let ours = |index: usize| shown && custom.contains(&index);
                    measure(shot, &buttons, &bar, dpi, &mut icons, &current.overrides, ours)
                });
                let (width, height) = (bar.right - bar.left, bar.bottom - bar.top);
                if canvas.as_ref().is_none_or(|c| (c.width, c.height) != (width.min(4096), height)) {
                    canvas = Some(Canvas::new(width, height)?);
                    held.clear();
                }
                let Some(canvas) = canvas.as_mut() else {
                    continue;
                };
                let (canvas_width, canvas_height) = (canvas.width, canvas.height);
                canvas.pixels().fill(0);
                for &index in &open {
                    let button = &buttons[index];
                    let part = Parts::new(&button.area, size.side);
                    let gap = (3.0 * dpi).round() as i32;
                    let left = part.centre - part.icon / 2;
                    let Some(column) = shot.crop(left - gap, part.top - 1, 1, part.icon + 2) else {
                        continue;
                    };
                    let at = (left - 1 - bar.left, part.top - 1 - bar.top);
                    patch(canvas.pixels(), canvas_width, canvas_height, &column, at, part.icon + 2);
                    if let Some(pixels) = icons.at(&button.app, part.icon as u32, &current.overrides) {
                        let (x, y) = ((left - bar.left) as f32, (part.top - bar.top) as f32);
                        draw(canvas.pixels(), canvas_width, canvas_height, pixels, part.icon, x, y, part.icon as f32);
                    }
                }
                if !shown || held != canvas.pixels() {
                    canvas.present(overlay, Some((bar.left, bar.top)), 255)?;
                    held = canvas.pixels().to_vec();
                }
                cover_read = Some(Instant::now());
            }
            // SAFETY: Our own window. The taskbar raises itself when used.
            unsafe {
                if !shown {
                    let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
                    shown = true;
                }
                let _ = SetWindowPos(overlay, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            thread::sleep(if over { FRAME } else { COVER_TICK });
            continue;
        }

        let Some(taskbar) = taskbar else {
            progress = 0.0;
            continue;
        };
        // SAFETY: Read-only query.
        let dpi = unsafe { GetDpiForWindow(taskbar) }.max(96) as f32 / 96.0;
        glide = if magnifying {
            follow(glide, pointer_x as f32, elapsed)
        } else {
            pointer_x as f32
        };
        if !magnifying {
            let live;
            let shot = match resting.as_ref().filter(|r| r.fits(&buttons)) {
                Some(resting) => &resting.shot,
                None => {
                    let Some(shot) = Shot::take(bar) else {
                        thread::sleep(IDLE);
                        continue;
                    };
                    live = shot;
                    &live
                }
            };
            let bar_height = bar.bottom - bar.top;
            let guess = rest_size(bar_height as f32 / dpi) * dpi;
            size.update((bar_height, (dpi * 96.0) as i32), Instant::now(), guess, || {
                let ours = |index: usize| shown && custom.contains(&index);
                measure(shot, &buttons, &bar, dpi, &mut icons, &current.overrides, ours)
            });
            seen = snapshot(shot, &buttons, &bar, size.side, dpi);
        }
        let rest = seen.rest;
        let zoom = current.zoom as f32 / 100.0;
        let rise = (rest * (zoom - 1.0)).ceil() as i32 + 4;
        let (width, height) = (bar.right - bar.left, bar.bottom - bar.top + rise);
        if canvas.as_ref().is_none_or(|c| (c.width, c.height) != (width.min(4096), height)) {
            canvas = Some(Canvas::new(width, height)?);
        }
        let Some(canvas) = canvas.as_mut() else {
            continue;
        };
        canvas.pixels().fill(0);
        let Some((layout, origin, pitch)) = row(&buttons, rest) else {
            thread::sleep(IDLE);
            continue;
        };
        let magnifier = Magnifier {
            range: RANGE_IN_ICONS * pitch,
            max_scale: zoom,
        };
        let amount = ease(progress);
        let state = magnify_in_place(&layout, glide - origin, amount, &magnifier);
        // The real icon fades into the sharp picture as it starts to grow, so
        // nothing changes look in one frame.
        let sharpness = (amount * 2.5).min(1.0);
        let (canvas_width, canvas_height) = (canvas.width, canvas.height);
        let largest = (rest * zoom).ceil() as u32;
        // The whole row is drawn again on bare taskbar, so none of the real
        // icons can show through between the moving ones.
        let room = (magnifier.max_growth() / 2.0).ceil() as i32 + 2;
        let from = origin.round() as i32 - bar.left - room;
        let to = (origin + layout.width).round() as i32 - bar.left + room;
        let columns: Vec<(i32, &[u8])> = seen.bare.iter().map(|(x, c)| (x - bar.left, c.as_slice())).collect();
        backdrop(canvas.pixels(), canvas_width, canvas_height, &columns, from, to, rise);
        // Highlights lie under all the icons and travel with their own.
        for (button, rect) in buttons.iter().zip(&state.rects) {
            if let Some(under) = seen.buttons.get(&button.app) {
                let centre = (origin + rect.x + rect.width / 2.0).round() as i32 - bar.left;
                let half = (button.area.right - button.area.left) / 2 - (2.0 * dpi).round() as i32;
                let radius = (4.0 * dpi).round() as i32;
                tile(canvas.pixels(), canvas_width, canvas_height, &under.tile, centre, half, radius, rise);
            }
        }
        let mark = mark_size(bar.bottom - bar.top, rest, dpi);
        // The nearest is drawn last, so it is on top.
        let mut order: Vec<usize> = (0..buttons.len()).collect();
        order.sort_by(|&a, &b| state.rects[a].width.total_cmp(&state.rects[b].width));
        for index in order {
            let rect = &state.rects[index];
            let button = &buttons[index];
            let part = Parts::new(&button.area, rest);
            let under = seen.buttons.get_mut(&button.app);
            let centre_x = origin + rect.x + rect.width / 2.0 - bar.left as f32;
            // Grows upwards from where the real icon's bottom is.
            let bottom = (part.top + part.icon - bar.top + rise) as f32;
            if let Some(under) = under.as_ref() {
                let left = centre_x.round() as i32 - mark.0 / 2;
                paste(canvas.pixels(), canvas_width, canvas_height, &under.mark, mark, (left, height - mark.1));
            }
            let own = if button.system {
                None
            } else {
                icons.at(&button.app, largest, &current.overrides).map(|pixels| (pixels, ()))
            };
            // The icon as the taskbar shows it, enlarged once for this hover.
            let real = under.filter(|under| !under.picture.is_empty()).map(|under| {
                if under.large.is_empty() {
                    let side = part.icon as u32;
                    under.large = lanczos_square_premultiplied(side, side, &under.picture, largest).bgra;
                }
                under.large.as_slice()
            });
            let blended;
            let picture = match (real, own) {
                (Some(real), Some((own, _))) if sharpness < 1.0 => {
                    blended = blend(real, own, sharpness);
                    Some(blended.as_slice())
                }
                (_, Some((own, _))) => Some(own),
                (real, None) => real,
            };
            if let Some(pixels) = picture {
                let side = rect.width;
                draw(canvas.pixels(), canvas_width, canvas_height, pixels, largest as i32, centre_x - side / 2.0, bottom - side, side);
            }
        }
        canvas.present(overlay, Some((bar.left, bar.top - rise)), 255)?;
        magnifying = true;
        cover_read = None;
        held.clear();
        // The taskbar is topmost too and raises itself while it is hovered, so
        // the overlay is raised again on every frame, not only when first shown.
        // SAFETY: Our own window.
        unsafe {
            if !shown {
                let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
                shown = true;
            }
            let _ = SetWindowPos(overlay, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        // One frame for each refresh of the screen.
        // SAFETY: Only waits for the compositor.
        if unsafe { DwmFlush() }.is_err() {
            thread::sleep(FRAME);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_should_keep_buttons_where_the_taskbar_has_them() {
        let button = |left: i32| Button {
            area: RECT { left, top: 0, right: left + 44, bottom: 48 },
            app: left.to_string(),
            system: false,
        };
        let (layout, origin, pitch) = row(&[button(100), button(144), button(188)], 24.0).unwrap();
        assert_eq!((origin, pitch, layout.width), (100.0, 44.0, 132.0));
        assert_eq!(layout.slots[1].rect.x, 54.0);
    }

    #[test]
    fn draw_should_clip_composite_and_move_by_part_of_a_pixel() {
        let source = [0, 0, 255, 255].repeat(4);
        let mut target = vec![0u8; 3 * 3 * 4];
        draw(&mut target, 3, 3, &source, 2, 2.0, 2.0, 2.0);
        assert!(target[32 + 2] > 0);
        assert!(target[..32].iter().all(|&byte| byte == 0));
        let (mut left, mut right) = (vec![0u8; 6 * 6 * 4], vec![0u8; 6 * 6 * 4]);
        draw(&mut left, 6, 6, &source, 2, 1.0, 1.0, 2.0);
        draw(&mut right, 6, 6, &source, 2, 1.4, 1.0, 2.0);
        assert_ne!(left, right);
    }

    #[test]
    fn crop_should_cut_the_asked_part_or_nothing() {
        let shot = Shot {
            area: RECT { left: 10, top: 20, right: 12, bottom: 22 },
            pixels: (0..16).collect(),
        };
        assert_eq!(shot.crop(11, 21, 1, 1), Some(vec![12, 13, 14, 15]));
        assert_eq!(shot.crop(11, 21, 2, 1), None);
    }

    #[test]
    fn follow_approaches_the_pointer_the_same_at_any_frame_rate() {
        let once = follow(0.0, 100.0, 0.032);
        let twice = follow(follow(0.0, 100.0, 0.016), 100.0, 0.016);
        assert!((once - twice).abs() < 1e-3 && once > 50.0 && once < 100.0);
    }

    #[test]
    fn patch_should_stretch_one_column_across_the_icon() {
        let mut target = vec![0u8; 4 * 3 * 4];
        patch(&mut target, 4, 3, &[1, 2, 3, 255, 4, 5, 6, 255], (1, 1), 2);
        assert!(target[..16].iter().all(|&byte| byte == 0));
        assert_eq!(&target[16..32], &[0, 0, 0, 0, 1, 2, 3, 255, 1, 2, 3, 255, 0, 0, 0, 0]);
        assert_eq!(&target[36..44], &[4, 5, 6, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn indicator_keeps_only_what_differs_from_its_row() {
        let band = [[50u8, 50, 50, 255], [200, 0, 0, 255]].concat();
        let kept = indicator(band, &[52, 52, 52, 255], 2);
        assert_eq!((kept[3], kept[7]), (0, 255));
        assert_eq!(mark_size(65, 30.0, 1.25), (25, 14));
        assert_eq!(mark_size(40, 20.0, 1.25).1, 9);
    }

    #[test]
    fn growth_starts_gently_never_jumps_and_ends_where_it_should() {
        let mut progress = 0.0;
        let mut shown = Vec::new();
        for _ in 0..30 {
            progress = advance(progress, true, 1.0 / 60.0);
            shown.push(ease(progress));
        }
        assert!(shown[0] < 0.02);
        assert!(shown.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.1));
        assert_eq!(shown.last(), Some(&1.0));
        assert_eq!(advance(0.05, false, 1.0), 0.0);
    }

    #[test]
    fn blend_turns_one_picture_into_the_other() {
        assert_eq!(blend(&[0, 100], &[200, 100], 0.0), [0, 100]);
        assert_eq!(blend(&[0, 100], &[200, 100], 0.5), [100, 100]);
        assert_eq!(blend(&[0, 100], &[200, 100], 1.0), [200, 100]);
    }

    #[test]
    fn smooth_keeps_the_edge_rows_and_evens_the_rest() {
        let column: Vec<u8> = [9, 9, 9, 10, 20, 10, 20, 10].iter().flat_map(|&v| [v; 4]).collect();
        let even = smooth(column);
        assert_eq!((even[0], even[8]), (9, 9));
        assert_eq!(even[20], 14);
    }

    #[test]
    fn extent_is_the_longer_side_of_what_is_marked() {
        assert_eq!(extent(10, |x, y| (2..8).contains(&x) && (4..6).contains(&y)), Some(6));
        assert_eq!(extent(10, |_, _| false), None);
    }

    #[test]
    fn backdrop_blends_between_every_column_below_the_top_edge() {
        let mut target = vec![0u8; 5 * 2 * 4];
        let (a, b, c) = ([0u8, 0, 0, 255], [40u8, 40, 40, 255], [20u8, 20, 20, 255]);
        backdrop(&mut target, 5, 2, &[(0, &a[..]), (2, &b[..]), (4, &c[..])], 0, 5, 1);
        assert!(target[..20].iter().all(|&byte| byte == 0));
        let reds: Vec<u8> = target[20..].chunks_exact(4).map(|pixel| pixel[2]).collect();
        assert_eq!(reds, [0, 20, 40, 30, 20]);
    }

    #[test]
    fn an_app_windows_does_not_know_yet_should_be_asked_for_again() {
        let mut icons = Icons::default();
        let start = Instant::now();
        icons.custom.insert("App".into(), false);
        icons.loaded.insert("App".into(), None);
        icons.missed("App", start);
        // Both lookups of one try count as one miss.
        icons.missed("App", start);
        assert_eq!(icons.misses["App"].wait, RETRY);
        icons.retry(start + RETRY / 2);
        assert!(icons.loaded.contains_key("App"));
        icons.retry(start + RETRY);
        assert!(!icons.loaded.contains_key("App") && !icons.custom.contains_key("App"));
        icons.missed("App", start + RETRY);
        assert_eq!(icons.misses["App"].wait, RETRY * 2);
    }

    #[test]
    fn a_guessed_icon_size_should_give_way_to_a_measured_one() {
        let mut size = IconSize::default();
        let start = Instant::now();
        size.update((48, 96), start, 24.0, || None);
        assert_eq!(size.side, 24.0);
        // Not on every frame.
        size.update((48, 96), start, 24.0, || panic!("too soon"));
        size.update((48, 96), start + REMEASURE, 24.0, || Some(28.0));
        size.update((48, 96), start + REMEASURE * 9, 24.0, || panic!("already measured"));
        assert_eq!(size.side, 28.0);
        // Another scale starts over, even with a bar of the same height.
        size.update((48, 144), start, 36.0, || None);
        assert_eq!(size.side, 36.0);
    }

    #[test]
    fn highlight_is_found_and_painted_only_where_the_button_differs() {
        let edge = [100u8, 100, 100, 255].repeat(6);
        assert!(highlight(&edge, &edge).is_empty());
        let mut inside = edge.clone();
        for pixel in inside[4..20].chunks_exact_mut(4) {
            pixel[..3].iter_mut().for_each(|byte| *byte += 20);
        }
        let mut target = vec![100u8; 4 * 6 * 4];
        tile(&mut target, 4, 6, &highlight(&inside, &edge), 2, 1, 0, 0);
        assert_eq!((target[0], target[4 * 4 + 4], target[4 * 4], target[4 * 4 + 12]), (100, 120, 100, 100));
    }
}
