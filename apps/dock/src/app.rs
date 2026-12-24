//! Dock windows and lifecycle.
//!
//! There are two windows:
//! - the **visual** window draws everything and passes through clicks; it is
//!   larger than the dock to fit the shadow, magnified icons, and labels;
//! - the invisible **input** window covers only the area where the dock receives
//!   mouse input. It expands while the cursor is over the dock (hysteresis).
//!
//! While the dock is running, the Windows taskbar is hidden and the dock is
//! registered as an AppBar, reserving a strip along the bottom of the screen.

use std::{
    cell::RefCell,
    collections::HashMap,
    env,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    thread,
    time::Instant,
};

use anyhow::{Context, Result};
use docklume_config::Config;
use docklume_core::{
    bounce,
    layout::{ItemKind, Layout, Metrics, layout},
    magnify::{Magnifier, magnify},
    roster::Roster,
    spring::Spring,
};
use docklume_shell::{
    appbar::{ABN_FULLSCREENAPP, AppBar, Edge, Reservation},
    custom_icons, files,
    icon_cache::{IconCache, source_size},
    icons::IconImage,
    launcher,
    names::display_name,
    pins::{app_exists, link_target, taskbar_pins, taskbar_pins_if_readable, unpin_from_taskbar},
    power,
    status::{self, AudioWatch, Network, NetworkWatch},
    system::{
        animations_enabled, battery, primary_monitor, set_window_transitions,
        transparency_enabled, uses_light_theme,
    },
    taskbar,
    tracker::{self, TrackedWindow, WindowTracker, normalize_id},
};
use windows::{
    UI::Composition::{CompositionSurfaceBrush, Desktop::DesktopWindowTarget},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn},
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmFlush, DwmSetWindowAttribute},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Console::{CTRL_C_EVENT, SetConsoleCtrlHandler},
            LibraryLoader::GetModuleHandleW,
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
                IDropTarget, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop,
            },
            WinRT::Composition::ICompositorDesktopInterop,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent, VK_CONTROL, VK_SHIFT,
            },
            WindowsAndMessaging::{
                
                CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_SYSTEM_FOREGROUND, GetClassNameW, GetWindowRect,
                EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
                FindWindowW, GetCursorPos, GetMessageW, GetSystemMetrics, HWND_TOPMOST, IDC_ARROW,
                KillTimer, LoadCursorW, MSG, OBJID_WINDOW, PM_REMOVE, PeekMessageW, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW,
                SM_CXDRAG, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer, SetWindowPos,
                WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
                WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT,
                WM_RBUTTONUP,
                WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_POPUP,
            },
        },
    },
    core::{BOOL, Interface, PCWSTR, w},
};

use crate::{
    drop::DropTarget,
    flight::{Flight, Snapshot},
    gfx::{Gfx, Ink, LabelBrush},
    menu::{self, MenuItem},
    menubar::MenuBar,
    scene::{Drag, Frame, Scene, SceneInput, SlotContent, Theme},
    strings::{self, text},
    thumbnails::Thumbnails,
    tray,
};

/// These constants are not named in the `windows` crate.
const WM_MOUSELEAVE: u32 = 0x02A3;
const HSHELL_WINDOWACTIVATED: usize = 4;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
const HSHELL_FLASH: usize = 0x8006;
/// A window's title or icon changed.
const HSHELL_REDRAW: usize = 6;
/// `wParam` of WM_SETTINGCHANGE when the work area changes. The dock's own
/// reservation causes this, so handling it would create a loop.
const SPI_SETWORKAREA: usize = 0x002F;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
/// Sent when the charger is plugged in or out, and when energy saver turns
/// on or off.
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;

const WINDOW_CLASS: PCWSTR = docklume_shell::dock_link::DOCK_WINDOW_CLASS;

/// This process's window class: the main dock's or the side dock's.
fn own_class() -> PCWSTR {
    if crate::side_mode() {
        docklume_shell::dock_link::SIDE_WINDOW_CLASS
    } else {
        WINDOW_CLASS
    }
}
const APPBAR_CALLBACK: u32 = WM_APP + 1;
const TASKBAR_TAKEN: u32 = WM_APP + 2;
/// Posted (not sent) when mouse capture is lost, so it is handled outside the
/// call that released it.
const DRAG_CANCELLED: u32 = WM_APP + 5;
/// Runs a file drop after OLE's `Drop` returns, so the drag source is not
/// blocked while files are copied or an app starts.
const DROP_RUN: u32 = WM_APP + 6;
/// Posted when apps are pinned to or unpinned from the Windows taskbar.
const PINS_CHANGED: u32 = WM_APP + 7;
/// The network or the volume changed (see `App::read_tray`).
const TRAY_NETWORK: u32 = WM_APP + 8;
const TRAY_VOLUME: u32 = WM_APP + 9;
/// The window previews showed or hid (see `crate::previews`).
const PREVIEWS_CHANGED: u32 = WM_APP + 10;
/// Volume change of one scroll notch on the tray's volume, as Windows' own tray.
const WHEEL_VOLUME_STEP: f32 = 0.02;

/// Icon size used where only the app's name is needed (the name is cached with it).
const NAME_LOOKUP_SIZE: u32 = 256;
/// Magnification range, in icons on either side of the cursor.
pub(crate) const RANGE_IN_ICONS: f32 = 3.0;
/// Speed of magnification entry and exit (about 200 ms).
pub(crate) const HOVER_OMEGA: f32 = 28.0;
/// Bounce height as a fraction of the icon size.
const BOUNCE_HEIGHT: f32 = 0.5;
/// Rounded up to a landing, or the icon would drop from mid-air.
const LAUNCH_BOUNCE_LIMIT: f32 = 10.0;
const ATTENTION_HOPS: f32 = 3.0;

// Dimensions are in logical pixels and are multiplied by the display scale.
// The gap between the dock and the screen edge (and between the dock and
// maximized windows) is `Config::edge_gap`; it was a fixed 8 px up to 0.2.2.
const SHADOW_ROOM: f32 = 44.0;
const LABEL_ROOM: f32 = 60.0;
/// Room above a horizontal dock for a bouncing icon. A bounce lifts an icon by
/// half its size, and the largest icons (128) lift 64, past the label room,
/// which cut the top off the icon at the peak of the hop.
const BOUNCE_ROOM: f32 = 128.0 * BOUNCE_HEIGHT + 6.0;
/// Hysteresis distances: the effect starts at the first distance and ends at the second.
const ENTER_HALO: f32 = 5.0;
const LEAVE_HALO: f32 = 15.0;

/// Windows sends settings changes in bursts; coalesce them into one recomposition.
const REFRESH_TIMER: usize = 1;
const REFRESH_DELAY_MS: u32 = 120;
/// Window notifications also arrive in bursts when an app opens.
const SYNC_TIMER: usize = 2;
const SYNC_DELAY_MS: u32 = 40;
/// Minimized windows whose snapshot is kept to fly them back out of the dock.
/// Each costs a quarter of the window's pixels; older ones restore without
/// the genie.
const MAX_SNAPSHOTS: usize = 4;
/// After Explorer restarts or the system resumes, the new taskbar needs time
/// to apply its initial state before it can be taken over again.
const TASKBAR_TIMER: usize = 3;
const TASKBAR_DELAY_MS: u32 = 600;
const TRIM_TIMER: usize = 4;
const TRIM_DELAY_MS: u32 = 3000;
const HIDE_TIMER: usize = 6;
const HIDE_DELAY_MS: u32 = 300;
/// Explorer writes a pin change in a few steps; read it once they settle.
const PINS_TIMER: usize = 7;
const PINS_DELAY_MS: u32 = 400;
/// Retries reserving the dock's strip while the taskbar still holds the edge.
const APPBAR_TIMER: usize = 8;
const APPBAR_DELAY_MS: u32 = 500;

/// Looks again, a few times after the start and after a display change, at
/// what depends on Explorer: at sign-in the dock can be up before the taskbar.
const CHECK_TIMER: usize = 9;
const CHECK_DELAYS_MS: [u32; 5] = [2000, 3000, 5000, 10_000, 45_000];
/// A Store app the shell does not know is only taken for uninstalled once the
/// dock has run this long.
const STORE_READY: std::time::Duration = std::time::Duration::from_secs(60);

/// Side dock fade speed (about 150 ms).
const FADE_OMEGA: f32 = 40.0;
/// Coalesces the burst of foreground changes of a window switch (side dock).
const SIDE_TIMER: usize = 21;
/// Refreshes the copy of the window in front, for the genie when it closes.
const CLOSE_SHOT_TIMER: usize = 22;
const CLOSE_SHOT_MS: u32 = 2000;
/// A window that comes to the front is copied once it has settled.
const CLOSE_SHOT_SOON_TIMER: usize = 23;
const CLOSE_SHOT_SOON_MS: u32 = 450;
/// Windows whose recent copy the dock keeps, most recent last.
const MAX_CLOSE_SHOTS: usize = 6;
/// A window of an app opened from the dock waits outside the screen this long
/// to draw itself before it flies out of the dock icon.
const PARK_TIMER: usize = 24;
const PARK_MS: u32 = 160;
/// Puts a parked window back however its flight went.
const PARK_SAFETY_TIMER: usize = 25;
const PARK_SAFETY_MS: u32 = 2500;
/// Re-reads the tray's Wi-Fi strength and battery level.
const TRAY_TIMER: usize = 26;
const TRAY_REFRESH_MS: u32 = 5000;
/// How long after a dock click a new window of that app counts as its opening.
const LAUNCH_WINDOW: std::time::Duration = std::time::Duration::from_secs(20);
const SIDE_DELAY_MS: u32 = 120;
const CMD_MOVE_DOCK: u32 = 13;

/// The picture beside each dock menu command.
fn menu_icon(command: u32) -> Option<menu::Icon> {
    use menu::icon;
    Some(match command {
        CMD_OPEN => icon::OPEN,
        CMD_TOGGLE_PIN => icon::PIN,
        CMD_REVEAL => icon::FOLDER,
        CMD_QUIT_APP | CMD_CLOSE_WINDOW => icon::CLOSE,
        CMD_QUIT_DOCK => icon::POWER,
        CMD_TOGGLE_HIDING => icon::HIDE,
        CMD_SETTINGS => icon::SETTINGS,
        CMD_IMPORT_PINS => icon::PLUS,
        CMD_RUN_AS_ADMIN => icon::SHIELD,
        CMD_SHOW_DESKTOP => icon::SCREEN,
        CMD_MOVE_DOCK => icon::MOVE,
        CMD_END_TASK => icon::TASK,
        CMD_WEBSITE => icon::INFO,
        CMD_FEEDBACK => icon::MESSAGE,
        _ if command >= CMD_RECENT => icon::HISTORY,
        _ if command >= CMD_WINDOW => icon::WINDOWS,
        _ => return None,
    })
}
/// Auto-hide slide speed (about 250 ms).
const SLIDE_OMEGA: f32 = 24.0;
/// Settings › Dock › "Animation speed", in percent (100 = the macOS feel).
static ANIMATION_SPEED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// The longest time one frame moves the springs, so a stalled frame does not
/// skip the rest of the animation.
const MAX_FRAME: f32 = 0.05;

/// How much faster (> 1) or slower (< 1) than normal the animations run.
pub(crate) fn animation_speed() -> f32 {
    ANIMATION_SPEED.load(Ordering::Relaxed).clamp(50, 200) as f32 / 100.0
}
/// Screen-edge strip that reveals a hidden dock, in physical pixels.
const REVEAL_STRIP: i32 = 2;
/// An icon released this far above the magnified dock, in icon heights, leaves it.
const REMOVE_DISTANCE: f32 = 0.8;

const START_ID: &str = "docklume:start";
const WINDOW_ID_PREFIX: &str = "docklume:window:";
const WINDOW_TITLE_CHARS: usize = 40;
/// Fraction of a thumbnail slot covered by the app badge (see `scene`).
const BADGE_CORNER: f32 = crate::scene::BADGE_SIZE * crate::scene::BADGE_INSIDE;
const CMD_CLOSE_WINDOW: u32 = 8;
const CMD_SETTINGS: u32 = 9;

/// Context menu commands. Window commands start at `CMD_WINDOW`.
const CMD_OPEN: u32 = 1;
const CMD_TOGGLE_PIN: u32 = 2;
const CMD_REVEAL: u32 = 3;
const CMD_QUIT_APP: u32 = 4;
const CMD_QUIT_DOCK: u32 = 6;
const CMD_TOGGLE_HIDING: u32 = 7;
const CMD_IMPORT_PINS: u32 = 10;
const CMD_RUN_AS_ADMIN: u32 = 11;
const CMD_SHOW_DESKTOP: u32 = 12;
const CMD_END_TASK: u32 = 14;
const CMD_WEBSITE: u32 = 15;
const CMD_FEEDBACK: u32 = 16;
const CMD_WINDOW: u32 = 100;
/// The app's recent documents start here.
const CMD_RECENT: u32 = 200;
/// How many recent documents the app menu lists, as on the Windows taskbar.
const MENU_RECENT: u32 = 8;
const MENU_WINDOWS: usize = 12;
const MENU_TITLE_CHARS: usize = 60;

static SHELL_HOOK: OnceLock<u32> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
/// Broadcast by the settings app after it saves the configuration.
static CONFIG_CHANGED: OnceLock<u32> = OnceLock::new();
/// Posted by the island when its notification banner is clicked
/// (`wParam` = the notification's id).
static NOTE_OPEN: OnceLock<u32> = OnceLock::new();
/// Posted by the island when a size is picked in its right-click menu
/// (`wParam` = the size in percent).
static ISLAND_SIZE: OnceLock<u32> = OnceLock::new();
/// An option switched in the island's own menu: which one, and whether it is on.
static ISLAND_OPTION: OnceLock<u32> = OnceLock::new();
/// Dock visual window, used to close it from the Ctrl+C handler running on
/// another thread.
static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);
static DROP_WINDOW: AtomicIsize = AtomicIsize::new(0);
static MINIMIZE_HOOK: AtomicIsize = AtomicIsize::new(0);
static CLOAK_HOOK: AtomicIsize = AtomicIsize::new(0);
/// Side dock only: foreground changes, to show it only on the desktop.
static FOREGROUND_HOOK: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, PartialEq)]
struct Entry {
    kind: ItemKind,
    id: Option<String>,
    role: Role,
    running: bool,
    /// The app has notifications not seen yet (or, for the tray's bell,
    /// any): its icon glows (see `scene`).
    flash: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    App,
    Start,
    /// A minimized window, shown as a live thumbnail.
    Window,
    Folder,
    /// An item of the system tray section (see `tray`).
    Tray,
}

fn window_id(hwnd: isize) -> String {
    format!("{WINDOW_ID_PREFIX}{hwnd}")
}

fn window_of(id: &str) -> Option<isize> {
    id.strip_prefix(WINDOW_ID_PREFIX)?.parse().ok()
}

/// Work deferred until the app state is released. These calls may open a modal
/// loop (a menu, shell error dialog, or recycle bin confirmation) that dispatches
/// messages back to the dock.
enum Outside {
    Open(String),
    OpenStart,
    Activate(Vec<isize>),
    Minimize(Vec<isize>),
    Reveal(String),
    OpenWith(String, Vec<String>),
    Transfer {
        folder: String,
        files: Vec<String>,
        copy: bool,
    },
    Menu(MenuRequest),
    QuitDock,
    OpenSettings,
    OpenAsAdmin(String),
    /// Unpin from the Windows taskbar too (see `pins::unpin_from_taskbar`).
    UnpinFromTaskbar(String),
    ShowDesktop,
    /// A tray item's action, and whether the dock's theme is light.
    Tray(TrayAction, bool),
}

/// What clicking a tray item asks Windows for.
enum TrayAction {
    /// The hidden icons, next to the "^" icon at `anchor`.
    Overflow {
        anchor: (i32, i32),
        side: launcher::FlyoutSide,
    },
    /// The dock's own network and sound panels, above the icon at `anchor`.
    Network {
        wireless: bool,
        anchor: (i32, i32),
        side: launcher::FlyoutSide,
    },
    Volume {
        anchor: (i32, i32),
        side: launcher::FlyoutSide,
    },
    /// The dock's Quick Settings panel.
    Quick {
        anchor: (i32, i32),
        side: launcher::FlyoutSide,
    },
    /// The dock's list of recent notifications.
    Notifications {
        anchor: (i32, i32),
        side: launcher::FlyoutSide,
    },
}

struct MenuRequest {
    target: MenuTarget,
    items: Vec<MenuItem>,
    anchor: POINT,
    dark: bool,
}

enum MenuTarget {
    Entry {
        id: String,
        role: Role,
        windows: Vec<isize>,
        recent: Vec<docklume_shell::tasks::Recent>,
    },
    Dock,
}

struct Asset {
    icon: Option<CompositionSurfaceBrush>,
    label: Option<LabelBrush>,
}

struct Press {
    id: String,
    at: POINT,
}

struct Dragging {
    id: String,
    point: POINT,
    removing: bool,
}

/// What dropping the dragged files at a given place would do.
enum DropAction {
    Nothing,
    OpenWith(String),
    Transfer { folder: String, copy: bool },
    Pin { id: String, before: Option<String> },
}

impl DropAction {
    fn effect(&self) -> DROPEFFECT {
        match self {
            Self::Nothing => DROPEFFECT_NONE,
            Self::OpenWith(_) => DROPEFFECT_COPY,
            Self::Transfer { copy, .. } => {
                if *copy {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_MOVE
                }
            }
            Self::Pin { .. } => DROPEFFECT_LINK,
        }
    }
}

/// A window just opened from the dock, moved outside the screen while it is
/// copied and flown out of the dock icon (see `App::park`).
struct Parked {
    hwnd: isize,
    /// Its window rectangle before it was moved.
    home: RECT,
    /// The part of it that shows (without the invisible resize borders).
    frame: RECT,
    app_id: String,
}

struct Bounce {
    start: Instant,
    /// Seconds after `start` when bouncing ends. `None` means until the app opens a window.
    until: Option<f32>,
}

/// State that determines the scene; recomposition is unnecessary if it is unchanged.
#[derive(PartialEq)]
struct StageKey {
    appearance: docklume_config::Appearance,
    position: docklume_config::DockPosition,
    screen: RECT,
    scale: f32,
    light: bool,
    glass: bool,
    auto_hide: bool,
    icon_size: u32,
    max_scale: f32,
    indicators: bool,
    edge_gap: u32,
    dock_padding: u32,
    full_bar: bool,
    style: docklume_config::DockStyle,
    entries: Vec<Entry>,
}

struct Stage {
    key: StageKey,
    /// Colour of the bar behind the dock.
    bar_color: (u8, u8, u8, u8),
    window_zone: RECT,
    scene: Scene,
    layout: Layout,
    magnifier: Magnifier,
    icon: f32,
    gap: f32,
    scale: f32,
    dock_origin: POINT,
    /// Position of the resting dock inside the visual window.
    origin: (f32, f32),
    rest_zone: RECT,
    hover_zone: RECT,
    /// Thin strip at the screen edge that reveals the dock when auto-hide is on.
    edge_zone: RECT,
    /// How far the dock slides down to hide completely.
    slide_distance: f32,
    /// The strip reserved along the screen edge, in physical pixels.
    strip: i32,
}

impl Stage {
    fn local(&self, p: POINT) -> (f32, f32) {
        self.key.position.inverse(
            (p.x - self.dock_origin.x) as f32,
            (p.y - self.dock_origin.y) as f32,
            self.layout.height,
        )
    }
    /// Screen rectangles of the resting icons (not separators).
    fn icon_rects(&self) -> Vec<RECT> {
        self.layout
            .slots
            .iter()
            .filter(|slot| slot.kind == ItemKind::Icon)
            .map(|slot| {
                let a = self.screen_point(slot.rect.x, slot.rect.y);
                let b = self.screen_point(slot.rect.x + slot.rect.width, slot.rect.y + slot.rect.height);
                RECT {
                    left: a.x.min(b.x),
                    top: a.y.min(b.y),
                    right: a.x.max(b.x),
                    bottom: a.y.max(b.y),
                }
            })
            .collect()
    }
    fn screen_point(&self, x: f32, y: f32) -> POINT {
        let (x, y) = self.key.position.point(x, y, self.layout.height);
        POINT {
            x: self.dock_origin.x + x.round() as i32,
            y: self.dock_origin.y + y.round() as i32,
        }
    }
}

struct App {
    visual: HWND,
    input: HWND,
    gfx: Gfx,
    target: DesktopWindowTarget,
    appbar: Option<AppBar>,
    backbar: Option<crate::backbar::BackBar>,
    /// Covers the band the hidden Windows taskbar still holds on another edge.
    taskbar_bar: Option<crate::backbar::BackBar>,
    fullscreen: bool,
    roster: Roster,
    tracker: WindowTracker,
    windows: Vec<TrackedWindow>,
    /// Where each window was last seen on screen while not maximized, for
    /// the genie of snapped windows (see `tracker::rect_before_minimize`).
    last_rects: HashMap<isize, RECT>,
    /// A recent copy of the windows that were in front, to fly a window into
    /// the dock when it closes (by then nothing of it can be copied).
    close_shots: Arc<Mutex<Vec<(isize, Snapshot)>>>,
    /// A copy is being taken on a worker.
    shooting: Arc<AtomicBool>,
    /// What the last copy was of: window, place, and the input count then.
    shot_of: Option<(isize, RECT, u32)>,
    shot_timer: bool,
    /// Apps opened from the dock and when, until their first window shows.
    launches: Vec<(String, Instant)>,
    parked: Option<Parked>,
    entries: Vec<Entry>,
    icons: IconCache,
    /// Hears pins and unpins on the Windows taskbar.
    pin_watch: Option<docklume_shell::watch::RegistryWatch>,
    assets: HashMap<String, Asset>,
    /// Scale, theme and icon pixel size the cached assets were drawn for.
    assets_for: (f32, bool, u32),
    /// Whether the dock's surface is light (see `Theme::surface_light`).
    ink_light: bool,
    remove_label: Option<LabelBrush>,
    config: Config,
    /// 0 = shown, 1 = hidden (auto-hide).
    slide: Spring,
    press: Option<Press>,
    drag: Option<Dragging>,
    /// Files being dragged over the dock from another app.
    incoming: Vec<String>,
    pending_drop: Option<Outside>,
    bounces: HashMap<String, Bounce>,
    /// Minimized windows, in the order they were minimized.
    minimized: Vec<isize>,
    thumbnails: Thumbnails,
    /// Genie animations in progress.
    flights: Vec<Flight>,
    /// What the windows minimized with the genie looked like, oldest first.
    snapshots: Vec<(isize, Snapshot)>,
    menubar: Option<MenuBar>,
    /// Display names already looked up, by app id.
    names: HashMap<String, String>,
    /// Windows whose system transitions are turned off (see `calm_windows`).
    calmed: Vec<isize>,
    /// Windows already minimized when the dock starts get no animation.
    started: bool,
    stage: Option<Stage>,
    hovering: bool,
    hovered: Option<usize>,
    /// Horizontal cursor position relative to the resting dock.
    cursor: f32,
    /// 0 = resting, 1 = full magnification.
    amount: Spring,
    last_frame: Instant,
    /// When the dock started, and how many shell checks have run since.
    born: Instant,
    checks: usize,
    /// Side dock only: hidden because an app window is in use.
    side_hidden: bool,
    /// Side dock only: opacity, 1 shown, 0 hidden (a short fade).
    fade: Spring,
    /// What the system tray section shows.
    tray: tray::State,
    /// The tray icon whose name stays hidden after a click, until the pointer
    /// leaves it.
    tray_label_off: Option<usize>,
    /// The app whose window previews are showing or about to show.
    preview_for: Option<String>,
    /// Hear network and volume changes while their tray items are on.
    network_watch: Option<NetworkWatch>,
    audio_watch: Option<AudioWatch>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn explorer_id() -> String {
    normalize_id(&format!(
        "{}\\explorer.exe",
        env::var("WINDIR").unwrap_or_default()
    ))
}

/// Saved settings or, on first launch, the defaults with the apps pinned to
/// the Windows taskbar.
fn load_config() -> Config {
    let path = docklume_config::default_path();
    if crate::side_mode() {
        return side_view(docklume_config::load(&path).ok().flatten().unwrap_or_default());
    }
    match docklume_config::load(&path) {
        Ok(Some(config)) => config,
        Ok(None) => {
            let pins = taskbar_pins();
            let config = Config {
                pinned: pins.clone(),
                taskbar_pins: Some(pins),
                ..Config::default()
            };
            if let Err(error) = docklume_config::save(&path, &config) {
                eprintln!("docklume: {error}");
            }
            config
        }
        Err(error) => {
            // Do not overwrite it; the user may want to repair the file.
            eprintln!("docklume: {error}; se usan los valores por defecto");
            Config::default()
        }
    }
}

/// The settings as the side dock uses them: its own edge, pins and choices,
/// the main dock's where it follows it, and nothing but pinned apps.
fn side_view(config: Config) -> Config {
    let side = config.second_dock.clone();
    // "Follow main dock theme" off: the side dock wears its own look.
    let mut view = if side.follow_main {
        let mut view = config.clone();
        if side.own_size {
            view.style.icon_gap = side.style.icon_gap;
            view.icon_size = side.icon_size;
            view.dock_padding = side.dock_padding;
        }
        view
    } else {
        Config {
            theme: side.theme.clone(),
            appearance: side.appearance,
            style: side.style.clone(),
            icon_size: side.icon_size,
            dock_padding: side.dock_padding,
            ..config.clone()
        }
    };
    view.magnification = side.magnification.unwrap_or(config.magnification);
    // Its own magnified size, or the main dock's ratio applied to its icons.
    view.magnified_size = side.magnified_size.unwrap_or_else(|| {
        ((view.icon_size as f32 * config.magnified_size as f32 / config.icon_size.max(1) as f32).round() as u32)
            .clamp(view.icon_size, docklume_config::MAX_MAGNIFIED_SIZE.max(view.icon_size))
    });
    view.magnified_size = view.magnified_size.max(view.icon_size);
    view.edge_gap = side.edge_gap.unwrap_or(config.edge_gap);
    view.show_indicators = side.show_indicators.unwrap_or(config.show_indicators);
    view.animation_speed = side.animation_speed.unwrap_or(config.animation_speed);
    view.bounce_on_open = side.bounce_on_open.unwrap_or(config.bounce_on_open);
    // Beside the Windows taskbar, a side dock with nothing chosen for it yet
    // shows the dock's apps, so it is never an empty sliver.
    let pinned = if mirrors_main(&config) {
        config.pinned.clone()
    } else {
        side.pinned.clone()
    };
    Config {
        position: side.edge(config.position, config.dock_enabled),
        pinned,
        recent: Vec::new(),
        show_recents: false,
        show_minimized: false,
        auto_hide: side.auto_hide,
        genie: false,
        menu_bar: false,
        ..view
    }
}

/// Whether the side dock is showing the main dock's apps (see `side_view`).
fn mirrors_main(config: &Config) -> bool {
    !config.dock_enabled && config.second_dock.pinned.is_empty()
}

/// The Explorer is always pinned, like Finder. The side dock has only its own pins.
fn roster_from(config: &Config) -> Roster {
    if crate::side_mode() {
        return Roster::new(config.pinned.clone(), Vec::new());
    }
    let explorer = explorer_id();
    let mut pinned = config.pinned.clone();
    pinned.retain(|id| *id != explorer);
    pinned.insert(0, explorer);
    Roster::new(pinned, config.recent.clone())
}

fn save_settings(roster: &Roster, config: &Config) {
    if crate::side_mode() {
        let pins = roster.pinned().to_vec();
        if let Err(error) = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            // Showing the dock's apps: they stay the dock's, not the side's.
            if mirrors_main(&disk) {
                return disk;
            }
            disk.second_dock.pinned = pins;
            disk.pinned.retain(|id| !disk.second_dock.pinned.contains(id));
            disk
        }) {
            eprintln!("Docklume: could not save side dock pins: {error}");
        }
        return;
    }
    if let Err(error) = docklume_config::update(&docklume_config::default_path(), |disk| Config {
        pinned: roster.pinned().to_vec(),
        recent: roster.recent().to_vec(),
        taskbar_pins: config.taskbar_pins.clone(),
        ..disk
    }) {
        eprintln!("Docklume: could not save pins: {error}");
    }
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(max - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

fn place(hwnd: HWND, zone: &RECT, visible: bool) -> Result<()> {
    let show = if visible {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    // SAFETY: `hwnd` is one of our live windows.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            zone.left,
            zone.top,
            zone.right - zone.left,
            zone.bottom - zone.top,
            SWP_NOACTIVATE | show,
        )?;
    }
    Ok(())
}

/// Limits where `hwnd` (placed at `zone`) takes the mouse to `rects` (screen
/// coordinates), or removes the limit when `rects` is `None`.
fn set_input_region(hwnd: HWND, zone: &RECT, rects: Option<Vec<RECT>>) -> Result<()> {
    // SAFETY: Regions are created here; one handed to SetWindowRgn belongs to
    // the system afterwards, every other one is deleted before returning.
    unsafe {
        let Some(rects) = rects.filter(|rects| !rects.is_empty()) else {
            SetWindowRgn(hwnd, None, false);
            return Ok(());
        };
        let region = CreateRectRgn(0, 0, 0, 0);
        for rect in rects {
            let part = CreateRectRgn(
                rect.left - zone.left,
                rect.top - zone.top,
                rect.right - zone.left,
                rect.bottom - zone.top,
            );
            CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd, Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
    Ok(())
}

/// `icon` as a `side`-pixel square, resampled with Lanczos-3 in premultiplied
/// alpha when its size differs, so the compositor draws it 1:1.
fn fit_icon(icon: &IconImage, side: u32) -> IconImage {
    if icon.width == side && icon.height == side {
        return icon.clone();
    }
    let fitted =
        docklume_imaging::lanczos_square_premultiplied(icon.width, icon.height, &icon.bgra, side);
    IconImage {
        width: fitted.width,
        height: fitted.height,
        bgra: fitted.bgra,
    }
}

pub fn request_quit() {
    // SAFETY: Searches for the window and posts a message with no associated data.
    unsafe {
        if let Ok(hwnd) = FindWindowW(own_class(), None) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn on_console_ctrl(event: u32) -> BOOL {
    let hwnd = MAIN_WINDOW.load(Ordering::Relaxed);
    if event == CTRL_C_EVENT && hwnd != 0 {
        // SAFETY: Only a message is sent; if the window no longer exists, the call has no effect.
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return true.into();
    }
    false.into()
}

impl App {
    /// List of items: apps, recents, minimized windows and tray, separated
    /// into sections as in macOS.
    fn current_entries(&self) -> Vec<Entry> {
        let separator = || Entry {
            kind: ItemKind::Separator,
            id: None,
            role: Role::Folder,
            running: false,
            flash: false,
        };
        let icon = |id: &str, role: Role, running: bool| Entry {
            kind: ItemKind::Icon,
            id: Some(id.to_owned()),
            role,
            running,
            // Only the notification bell glows, briefly, when one arrives.
            flash: role == Role::Tray
                && tray::kind(id) == Some(tray::Kind::Notifications)
                && crate::notecenter::bell_flashes(),
        };

        let mut entries: Vec<Entry> = self
            .roster
            .apps()
            .iter()
            .map(|app| icon(&app.id, Role::App, app.running))
            .collect();
        if crate::side_mode() {
            // Pinned apps only: an app running from the main dock's list
            // stays there.
            entries.retain(|entry| {
                entry
                    .id
                    .as_ref()
                    .is_some_and(|id| self.roster.is_pinned(id))
            });
            return entries;
        }
        // Settings → Dock → "Show the Start button" can leave it out.
        if self.config.show_start {
            entries.insert(0, icon(START_ID, Role::Start, false));
        }
        if self.config.show_recents && !self.roster.recent().is_empty() {
            entries.push(separator());
            entries.extend(
                self.roster
                    .recent()
                    .iter()
                    .map(|id| icon(id, Role::App, false)),
            );
        }
        // Unless "show minimized windows" is on, minimized windows hide in
        // their app's icon instead of getting a thumbnail here.
        if self.config.show_minimized && !self.minimized.is_empty() {
            entries.push(separator());
            entries.extend(
                self.minimized
                    .iter()
                    .map(|&hwnd| icon(&window_id(hwnd), Role::Window, false)),
            );
        }
        // The system tray closes the dock, after a divider.
        let tray_ids = tray::ids(&self.config.system_tray, &self.tray);
        if !tray_ids.is_empty() {
            entries.push(separator());
            entries.extend(tray_ids.iter().map(|id| icon(id, Role::Tray, false)));
        }

        entries
    }

    /// `wanted` is the pixel side icons are drawn at: their magnified size.
    fn prepare_assets(&mut self, wanted: u32, scale: f32, light: bool) {
        if self.assets_for != (scale, light, wanted) {
            self.assets.clear();
            self.remove_label = None;
            self.assets_for = (scale, light, wanted);
        }
        if self.remove_label.is_none() {
            self.remove_label = self.gfx.label_brush(text().remove, scale, light).ok();
        }
        for id in self.entries.iter().filter_map(|entry| entry.id.as_ref()) {
            if self.assets.contains_key(id) {
                continue;
            }
            if let Some(hwnd) = window_of(id) {
                let title = shorten(&tracker::title(hwnd), WINDOW_TITLE_CHARS);
                let label = self.gfx.label_brush(&title, scale, light).ok();
                self.assets.insert(id.clone(), Asset { icon: None, label });
                continue;
            }
            if let Some((art, name)) = tray::describe(id) {
                let ink = if self.ink_light { Ink::Dark } else { Ink::Light };
                let icon = self
                    .gfx
                    .tray_brush(wanted, art, ink)
                    .inspect_err(|error| eprintln!("docklume: tray icon `{id}`: {error:#}"))
                    .ok();
                let label = self.gfx.label_brush(&name, scale, light).ok();
                self.assets.insert(id.clone(), Asset { icon, label });
                continue;
            }
            if id == START_ID {
                let icon = match self.custom_icon(id, wanted) {
                    Some(image) => self.gfx.icon_brush(&image, image.width).ok(),
                    None => self.gfx.start_brush(wanted).ok(),
                };
                let label = self.gfx.label_brush(text().start, scale, light).ok();
                self.assets.insert(id.clone(), Asset { icon, label });
                continue;
            }
            // A custom icon picked in Settings wins over the shell's.
            let custom = self.custom_icon(id, wanted);
            // A missing icon should not prevent the rest of the dock from rendering.
            // Ask the shell for the smallest standard size at least as big as
            // drawn, so the icon is only ever scaled down.
            let source = source_size(wanted);
            let visual = self
                .icons
                .get(id, source)
                .inspect_err(|error| eprintln!("docklume: {error}"))
                .ok();
            let icon = custom
                .or_else(|| visual.as_ref().map(|visual| fit_icon(&visual.icon, wanted)))
                .and_then(|image| {
                    self.gfx
                        .icon_brush(&image, image.width)
                        .inspect_err(|error| eprintln!("docklume: icon of `{id}`: {error:#}"))
                        .ok()
                });
            let name = visual.map_or_else(|| display_name(id), |visual| visual.name);
            let label = self
                .gfx
                .label_brush(&name, scale, light)
                .inspect_err(|error| eprintln!("docklume: label of `{id}`: {error:#}"))
                .ok();
            self.assets.insert(id.clone(), Asset { icon, label });
        }
        let entries = &self.entries;
        self.assets
            .retain(|id, _| entries.iter().any(|entry| entry.id.as_ref() == Some(id)));
    }

    /// The custom icon for `id` at `side` pixels, if one is set and loads.
    fn custom_icon(&self, id: &str, side: u32) -> Option<IconImage> {
        // App ids are paths or shell names; Windows treats them without regard
        // to case, so a key saved with other casing still applies.
        let file = self.config.icon_overrides.get(id).or_else(|| {
            self.config
                .icon_overrides
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
                .map(|(_, file)| file)
        })?;
        custom_icons::load(std::path::Path::new(file), side)
            .inspect_err(|error| eprintln!("docklume: custom icon of `{id}`: {error}"))
            .ok()
    }

    /// Recalculates sizes, positions, and scene for the current state. Does
    /// nothing if the scene inputs are unchanged, since many Windows notifications
    /// do not affect the dock.
    fn refresh(&mut self) -> Result<()> {
        if let Some(bar) = &mut self.menubar {
            bar.refresh(&self.gfx)?;
        }
        let monitor = primary_monitor().context("no se pudo consultar el monitor principal")?;
        let key = StageKey {
            appearance: self.config.appearance,
            position: self.config.position,
            screen: monitor.screen,
            scale: monitor.scale,
            light: uses_light_theme(),
            // A backdrop brush made while Windows had transparency off stays
            // black after it comes back, so this rebuilds the dock both ways.
            glass: transparency_enabled(),
            auto_hide: self.config.auto_hide,
            icon_size: self.config.icon_size,
            max_scale: self.config.max_scale(),
            indicators: self.config.show_indicators,
            edge_gap: self.config.edge_gap,
            dock_padding: self.config.dock_padding,
            full_bar: self.config.full_bar,
            style: self.config.style.clone(),
            entries: self.current_entries(),
        };
        if self.stage.as_ref().is_some_and(|stage| stage.key == key) {
            return Ok(());
        }

        let scale = monitor.scale;
                let metrics = Metrics {
            icon: key.icon_size as f32,
            padding: key.dock_padding as f32,
            gap: key.style.icon_gap as f32,
            ..Metrics::DEFAULT
        }
        .scaled(scale);
        // Fit the entire visual envelope, including magnification and labels.
        let span = if key.position.vertical() {
            monitor.screen.bottom - monitor.screen.top
        } else {
            monitor.screen.right - monitor.screen.left
        } as f32;
        let cross = if key.position.vertical() {
            monitor.screen.right - monitor.screen.left
        } else {
            monitor.screen.bottom - monitor.screen.top
        } as f32;
        let kinds: Vec<ItemKind> = key.entries.iter().map(|entry| entry.kind).collect();
        let (metrics, max_scale) = docklume_core::layout::fit_metrics(
            &kinds,
            metrics,
            key.max_scale,
            span,
            cross,
            scale,
        );
        let theme = Theme::configured(key.light, key.glass, key.appearance, &key.style);
        let px = |logical: f32| (logical * scale).round();
        let edge_gap = px(key.edge_gap as f32);

        self.entries = key.entries.clone();
        if self.ink_light != theme.surface_light {
            // The tray's line art is drawn in the ink the surface needs.
            self.ink_light = theme.surface_light;
            self.assets.clear();
        }
        self.prepare_assets(
            (metrics.icon * max_scale).round() as u32,
            scale,
            theme.light,
        );

        let kinds: Vec<ItemKind> = self.entries.iter().map(|entry| entry.kind).collect();
        let mut dock = layout(&kinds, &metrics);
        dock.width = dock.width.round();
        dock.height = dock.height.round();
        let magnifier = Magnifier {
            range: RANGE_IN_ICONS * (metrics.icon + metrics.gap),
            max_scale,
        };

        let side_growth = (magnifier.max_growth() / 2.0).ceil();
        let rise = (metrics.icon * (max_scale - 1.0)).ceil();

        // Position relative to the full monitor rectangle (rcMonitor), never the
        // work area: the work area excludes the dock's own strip and, until its
        // auto-hide applies, the Windows taskbar's. `edge_gap` is the only
        // space left between the dock and the edge (0 = flush).
        let screen = monitor.screen;
        let screen_width = (screen.right - screen.left) as f32;
        let screen_height = (screen.bottom - screen.top) as f32;
        let position = self.config.position;
        use docklume_config::DockPosition;
        let (dock_x, dock_y) = match position {
            DockPosition::Bottom => (
                screen.left as f32 + ((screen_width - dock.width) / 2.0).round(),
                // The side dock sits above the Windows taskbar, not on it.
                (if crate::side_mode() { monitor.work_bottom.min(screen.bottom) } else { screen.bottom }) as f32
                    - edge_gap
                    - dock.height,
            ),
            DockPosition::Top => (
                screen.left as f32 + ((screen_width - dock.width) / 2.0).round(),
                screen.top as f32 + edge_gap,
            ),
            DockPosition::Left => (
                screen.left as f32 + edge_gap,
                screen.top as f32 + ((screen_height - dock.width) / 2.0).round(),
            ),
            DockPosition::Right => (
                screen.right as f32 - edge_gap - dock.height,
                screen.top as f32 + ((screen_height - dock.width) / 2.0).round(),
            ),
        };
        // A hidden dock leaves the whole screen to maximized windows.
        let strip = reserved_strip(dock.height, edge_gap, self.config.auto_hide);
        let zone = |left: f32, top: f32, right: f32, bottom: f32| {
            let (x, y, w, h) = position.rect(
                -left,
                -top,
                dock.width + left + right,
                dock.height + top + bottom,
                dock.height,
            );
            RECT {
                left: (dock_x + x).floor() as i32,
                top: (dock_y + y).floor() as i32,
                right: (dock_x + x + w).ceil() as i32,
                bottom: (dock_y + y + h).ceil() as i32,
            }
        };

        let room = px(SHADOW_ROOM);
        let (room_x, room_top) = (
            room + side_growth,
            rise + px(if self.config.position.vertical() {
                260.0
            } else {
                LABEL_ROOM.max(BOUNCE_ROOM)
            }),
        );
        let window_zone = zone(room_x, room_top, room_x, room);
        let physical_origin = (
            dock_x - window_zone.left as f32,
            dock_y - window_zone.top as f32,
        );
        let contents: Vec<SlotContent<'_>> = self
            .entries
            .iter()
            .map(|entry| {
                let asset = entry.id.as_ref().and_then(|id| self.assets.get(id));
                let badge = entry
                    .id
                    .as_deref()
                    .and_then(window_of)
                    .and_then(|hwnd| self.windows.iter().find(|window| window.hwnd == hwnd))
                    .and_then(|window| self.assets.get(&window.app_id))
                    .and_then(|asset| asset.icon.as_ref());
                SlotContent {
                    icon: asset.and_then(|asset| asset.icon.as_ref()),
                    label: asset.and_then(|asset| asset.label.as_ref()),
                    running: entry.running && self.config.show_indicators,
                    badge,
                    flash: entry.flash,
                }
            })
            .collect();
        let scene = Scene::build(
            &self.gfx,
            &SceneInput {
                layout: &dock,
                contents: &contents,
                theme,
                scale,
                origin: physical_origin,
                position,
                remove_label: self.remove_label.as_ref(),
                steady_glow: self.config.reduced_motion,
            },
        )?;
        self.target.SetRoot(&scene.root)?;

        let (enter, leave) = (px(ENTER_HALO), px(LEAVE_HALO));
        let stage = Stage {
            key,
            bar_color: theme.bar_rgba(),
            window_zone,
            scene,
            magnifier,
            icon: metrics.icon,
            gap: metrics.gap,
            scale,
            origin: physical_origin,
            dock_origin: POINT {
                x: dock_x as i32,
                y: dock_y as i32,
            },
            rest_zone: zone(enter, enter, enter, enter),
            hover_zone: zone(
                side_growth + leave,
                rise + leave,
                side_growth + leave,
                leave,
            ),
            edge_zone: match position {
                DockPosition::Bottom => RECT {
                    left: screen.left,
                    top: screen.bottom - REVEAL_STRIP,
                    right: screen.right,
                    bottom: screen.bottom,
                },
                DockPosition::Top => RECT {
                    left: screen.left,
                    top: screen.top,
                    right: screen.right,
                    bottom: screen.top + REVEAL_STRIP,
                },
                DockPosition::Left => RECT {
                    left: screen.left,
                    top: screen.top,
                    right: screen.left + REVEAL_STRIP,
                    bottom: screen.bottom,
                },
                DockPosition::Right => RECT {
                    left: screen.right - REVEAL_STRIP,
                    top: screen.top,
                    right: screen.right,
                    bottom: screen.bottom,
                },
            },
            slide_distance: dock.height + edge_gap + room,
            strip,
            layout: dock,
        };
        self.stage = Some(stage);
        self.place_windows()?;
        self.schedule_trim();
        self.render()?;
        // Last: reserving space is a synchronous call to Explorer (40-60 ms
        // measured), and the dock is already on screen meanwhile.
        self.reserve_space();
        Ok(())
    }

    /// Reserves the dock's strip along its edge. While the Windows taskbar
    /// still holds the edge, retries on a timer instead of stacking the strip
    /// on top of the taskbar's (the gap above the dock seen up to 0.2.2).
    fn reserve_space(&mut self) {
        if self.island_only() {
            return;
        }
        let Some(stage) = &self.stage else {
            return;
        };
        let (screen, strip) = (stage.key.screen, stage.strip);
        use docklume_config::DockPosition;
        let edge = match stage.key.position {
            DockPosition::Bottom => Edge::Bottom,
            DockPosition::Top => Edge::Top,
            DockPosition::Left => Edge::Left,
            DockPosition::Right => Edge::Right,
        };
        if let Some(appbar) = &mut self.appbar
            && appbar.reserve(edge, screen, strip) == Reservation::Retry
        {
            // SAFETY: `self.input` is our live window; re-setting a timer resets it.
            unsafe { SetTimer(Some(self.input), APPBAR_TIMER, APPBAR_DELAY_MS, None) };
        }
    }

    /// After the work area changes (the taskbar's auto-hide took effect, or
    /// another bar left), checks whether the strip can now sit flush.
    fn recheck_space(&mut self) {
        if self.appbar.as_ref().is_some_and(|appbar| !appbar.granted()) {
            // SAFETY: Same as above.
            unsafe { SetTimer(Some(self.input), APPBAR_TIMER, APPBAR_DELAY_MS, None) };
        }
    }

    fn place_windows(&self) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let visible = !self.fullscreen && !self.island_only();
        if let Some(bar) = &self.backbar {
            let screen = stage.key.screen;
            let strip = stage.strip;
            // The bar covers everything between the windows and the screen
            // edge: at least the dock's own strip, and more if something else
            // (another bar, the taskbar before it hides) still holds space
            // there, so the wallpaper never shows in that band.
            let work = primary_monitor().filter(|monitor| monitor.screen == screen);
            let depth = |edge_depth: Option<i32>| {
                let span = if stage.key.position.vertical() {
                    screen.right - screen.left
                } else {
                    screen.bottom - screen.top
                };
                edge_depth.unwrap_or(strip).clamp(strip, (span / 3).max(strip))
            };
            use docklume_config::DockPosition;
            let area = match stage.key.position {
                DockPosition::Bottom => RECT {
                    top: screen.bottom - depth(work.map(|m| screen.bottom - m.work_bottom)),
                    ..screen
                },
                DockPosition::Top => RECT {
                    bottom: screen.top + depth(work.map(|m| m.work_top - screen.top)),
                    ..screen
                },
                DockPosition::Left => RECT {
                    right: screen.left + depth(work.map(|m| m.work_left - screen.left)),
                    ..screen
                },
                DockPosition::Right => RECT {
                    left: screen.right - depth(work.map(|m| screen.right - m.work_right)),
                    ..screen
                },
            };
            let on = visible && self.config.full_bar && !self.config.auto_hide && strip > 0;
            bar.sync(area, stage.bar_color, on, self.visual);
        }
        if let Some(bar) = &self.taskbar_bar {
            // Windows builds that let the taskbar sit on any edge ignore the
            // request to auto-hide it, so the invisible taskbar keeps its
            // band of the work area (say, along the top) and the wallpaper
            // shows there. Cover that band with the same bar.
            use docklume_config::DockPosition;
            use docklume_shell::taskbar::Side;
            let screen = stage.key.screen;
            let band = primary_monitor()
                .filter(|monitor| monitor.screen == screen)
                .zip(taskbar::primary_rect())
                .and_then(|(monitor, tray)| {
                    let work = RECT {
                        left: monitor.work_left,
                        top: monitor.work_top,
                        right: monitor.work_right,
                        bottom: monitor.work_bottom,
                    };
                    taskbar::held_band(screen, work, tray)
                })
                .filter(|(side, _)| {
                    // The dock's own edge is the first bar's business.
                    !matches!(
                        (side, stage.key.position),
                        (Side::Top, DockPosition::Top)
                            | (Side::Bottom, DockPosition::Bottom)
                            | (Side::Left, DockPosition::Left)
                            | (Side::Right, DockPosition::Right)
                    )
                });
            let on = visible && self.config.full_bar && !self.config.auto_hide && band.is_some();
            let area = band.map(|(_, area)| area).unwrap_or_default();
            bar.sync(area, stage.bar_color, on, self.visual);
        }
        // The side dock fades out, then hides; it takes no input meanwhile.
        let shown = visible && !(self.side_hidden && self.fade.is_settled());
        place(self.visual, &stage.window_zone, shown)?;
        let visible = visible && !self.side_hidden;
        // Preserve the expanded input area if the cursor is already over the
        // dock (for example, after launching an app with a dock click).
        let input_zone = if self.hovering || self.drag.is_some() {
            &stage.hover_zone
        } else if self.config.auto_hide {
            &stage.edge_zone
        } else {
            &stage.rest_zone
        };
        place(self.input, input_zone, visible)?;
        // Click-through: at rest, only the icons take clicks; the padding and
        // the gaps between icons pass them to the window underneath. Once the
        // pointer is over an icon the whole hover area is live again, so
        // magnification does not flicker between icons.
        let through = self.config.click_through
            && !self.hovering
            && self.drag.is_none()
            && !self.config.auto_hide;
        set_input_region(self.input, input_zone, through.then(|| stage.icon_rects()))
    }

    fn schedule_trim(&self) {
        // SAFETY: `self.input` is this live window, and this call runs on its UI thread.
        unsafe { SetTimer(Some(self.input), TRIM_TIMER, TRIM_DELAY_MS, None) };
    }

    fn trim_if_idle(&self) {
        if !self.hovering && !self.is_animating() {
            power::trim_memory();
        }
    }

    fn render(&mut self) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let state = magnify(
            &stage.layout,
            self.cursor,
            self.amount.value,
            &stage.magnifier,
        );
        self.hovered = self
            .hovering
            .then(|| state.icon_at(&stage.layout, self.cursor, stage.gap))
            .flatten();
        if self.tray_label_off != self.hovered {
            self.tray_label_off = None;
        }

        let now = Instant::now();
        let lifts: Vec<f32> = self
            .entries
            .iter()
            .map(|entry| {
                entry
                    .id
                    .as_ref()
                    .and_then(|id| self.bounces.get(id))
                    .map_or(0.0, |bounce| {
                        let elapsed = now.duration_since(bounce.start).as_secs_f32();
                        bounce::lift(elapsed, stage.icon * BOUNCE_HEIGHT)
                    })
            })
            .collect();

        let drag = self.drag.as_ref().and_then(|drag| {
            Some(Drag {
                index: self
                    .entries
                    .iter()
                    .position(|entry| entry.id.as_deref() == Some(drag.id.as_str()))?,
                center: stage.local(drag.point),
                removing: drag.removing,
            })
        });
        if drag.is_some() {
            self.hovered = None;
        }
        let at_rest = self.amount.value == 0.0
            && self.bounces.is_empty()
            && self.slide.is_settled()
            && drag.is_none();
        let slide = self.slide.value * stage.slide_distance;
        if crate::side_mode() {
            stage.scene.root.SetOpacity(self.fade.value.clamp(0.0, 1.0))?;
        }
        stage.scene.apply(&Frame {
            state: &state,
            hovered: if (self.tray_label_off.is_some() && self.tray_label_off == self.hovered)
                || (self.preview_for.is_some() && crate::previews::is_open())
            {
                // The previews show the app's name, so its label steps aside.
                None
            } else {
                self.hovered
            },
            lifts: &lifts,
            drag,
            slide,
            snap: at_rest,
        })?;

        let visible = !self.fullscreen;
        for (entry, rect) in self.entries.iter().zip(&state.rects) {
            if let Some(hwnd) = entry.id.as_deref().and_then(window_of) {
                let (x, y, w, h) = stage.key.position.rect(
                    rect.x,
                    rect.y + slide,
                    rect.width,
                    rect.height,
                    stage.layout.height,
                );
                let slot = (stage.origin.0 + x, stage.origin.1 + y, w, h);
                let has_badge = self
                    .windows
                    .iter()
                    .find(|window| window.hwnd == hwnd)
                    .and_then(|window| self.assets.get(&window.app_id))
                    .is_some_and(|asset| asset.icon.is_some());
                let corner = if has_badge { BADGE_CORNER } else { 0.0 };
                let opacity = match self.flights.iter().find(|flight| flight.hwnd == hwnd) {
                    _ if !visible => 0,
                    Some(flight) => flight.landing_opacity(now),
                    None => 255,
                };
                self.thumbnails.place(hwnd, slot, corner, opacity);
            }
        }
        Ok(())
    }

    /// Screen rectangle, at rest and with the window's aspect ratio, where a
    /// minimized window lives in the dock: its app's icon, or its own
    /// thumbnail slot with "show minimized windows". The genie flies into it
    /// and back out of it.
    fn minimized_slot(&self, hwnd: isize, aspect: f32) -> Option<RECT> {
        let id = if !self.config.show_minimized {
            self.windows
                .iter()
                .find(|window| window.hwnd == hwnd)?
                .app_id
                .clone()
        } else {
            window_id(hwnd)
        };
        self.icon_slot(&id, aspect)
    }

    /// Screen rectangle, at rest and with aspect ratio `aspect`, inside the
    /// dock icon `id`.
    fn icon_slot(&self, id: &str, aspect: f32) -> Option<RECT> {
        let stage = self.stage.as_ref()?;
        let index = self
            .entries
            .iter()
            .position(|entry| entry.id.as_deref() == Some(id))?;
        let rect = stage.layout.slots.get(index)?.rect;
        let (width, height) = if aspect >= 1.0 {
            (rect.width, rect.width / aspect)
        } else {
            (rect.height * aspect, rect.height)
        };
        let center = stage.screen_point(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let left = center.x as f32 - width / 2.0;
        let top = center.y as f32 - height / 2.0;
        Some(RECT {
            left: left as i32,
            top: top as i32,
            right: (left + width) as i32,
            bottom: (top + height) as i32,
        })
    }

    /// A window starts minimizing: put it in the dock right away and fly it there.
    fn on_minimize_start(&mut self, hwnd: isize) -> Result<()> {
        if self.fullscreen
            || self.minimized.contains(&hwnd)
            || !self.windows.iter().any(|window| window.hwnd == hwnd)
        {
            return Ok(());
        }
        // The window has already vanished (its system transition is off):
        // the stand-in goes up before anything else, or the desktop shows.
        self.show_stand_ins(&[hwnd]);
        self.minimized.push(hwnd);
        self.sync_thumbnails();
        self.refresh()?;
        self.aim_flights();
        Ok(())
    }

    /// The dock is switched off and only the Dynamic Island shows: no dock
    /// windows, no reserved space, and the Windows taskbar stays as it is.
    fn island_only(&self) -> bool {
        !crate::preview_mode() && !self.config.dock_enabled
    }

    /// Applies the dock being switched off or on while running. Off, the
    /// Windows taskbar, window animations and screen space go back; on, the
    /// dock takes them over again.
    fn apply_dock_visibility(&mut self) -> Result<()> {
        if !self.island_only() {
            return self.retake_taskbar();
        }
        self.restore_transitions();
        self.snapshots.clear();
        self.flights.clear();
        self.launches.clear();
        self.unpark();
        crate::previews::dismiss();
        self.preview_for = None;
        crate::macpanel::close();
        self.hovering = false;
        self.hovered = None;
        self.drag = None;
        self.press = None;
        self.amount = Spring::at(0.0, HOVER_OMEGA);
        self.hide_at_once();
        // Dropping the registration frees the reserved strip.
        self.appbar = None;
        taskbar::give_back();
        self.place_windows()
    }

    /// Live thumbnails exist only for minimized windows shown in the dock:
    /// none while they hide in their app's icon, so DWM draws nothing extra.
    fn sync_thumbnails(&mut self) {
        let shown: &[isize] = if self.config.show_minimized && !self.island_only() {
            &self.minimized
        } else {
            &[]
        };
        self.thumbnails.sync(shown);
    }

    /// Turns off the system's transitions for every tracked window. Windows
    /// starts its own minimize animation before the dock hears about the
    /// minimize, and it cannot be cancelled afterwards, so it has to be off in
    /// advance for the genie to be the only animation. The cost: those windows
    /// also lose the system's maximize and close animations while the dock runs.
    fn calm_windows(&mut self) {
        if crate::preview_mode()
            || self.island_only()
            || !self.config.genie
            || self.config.reduced_motion
            || self.config.position != docklume_config::DockPosition::Bottom
            || !animations_enabled()
        {
            return;
        }
        let windows = &self.windows;
        self.calmed
            .retain(|hwnd| windows.iter().any(|window| window.hwnd == *hwnd));
        for window in windows {
            if !self.calmed.contains(&window.hwnd) {
                set_window_transitions(window.hwnd, false);
                self.calmed.push(window.hwnd);
            }
        }
    }

    fn restore_transitions(&mut self) {
        for hwnd in self.calmed.drain(..) {
            set_window_transitions(hwnd, true);
        }
    }

    /// Brings windows to the front. A minimized one flies out of the dock if
    /// it flew in; otherwise it gets its system transitions back first, so it
    /// returns with the system's restore animation (the next `sync` turns
    /// them off again).
    fn activating(&mut self, windows: Vec<isize>) -> Option<Outside> {
        if self.start_restore_flight(&windows) {
            // `tick` restores the window when the genie reaches full size.
            return None;
        }
        for hwnd in &windows {
            if self.minimized.contains(hwnd) {
                set_window_transitions(*hwnd, true);
                self.calmed.retain(|calmed| calmed != hwnd);
            }
        }
        Some(Outside::Activate(windows))
    }

    /// Flies out of the dock the window that activating `windows` would
    /// restore. `false` if the genie does not apply and the caller must
    /// restore it directly.
    fn start_restore_flight(&mut self, windows: &[isize]) -> bool {
        if crate::preview_mode()
            || self.island_only()
            || !self.config.genie
            || self.config.reduced_motion
            || self.config.position != docklume_config::DockPosition::Bottom
            || !animations_enabled()
            || !self.flights.is_empty()
        {
            return false;
        }
        // Activation restores a window only when all of them are minimized,
        // and then only the first.
        let Some(&hwnd) = windows.first() else {
            return false;
        };
        if !windows.iter().all(|window| self.minimized.contains(window)) {
            return false;
        }
        let Some(position) = self.snapshots.iter().position(|(owner, _)| *owner == hwnd) else {
            return false;
        };
        let Some(screen) = primary_monitor().map(|monitor| monitor.screen) else {
            return false;
        };
        let flight = self.snapshots.get(position).and_then(|(_, snapshot)| {
            let slot = self.minimized_slot(hwnd, snapshot.aspect())?;
            Flight::restore(&self.gfx, hwnd, snapshot, slot, screen)
        });
        let Some(flight) = flight else {
            return false;
        };
        if !self.config.show_minimized {
            flight.tuck_under(self.visual);
        }
        self.snapshots.remove(position);
        self.flights.push(flight);
        self.last_frame = Instant::now();
        true
    }

    /// The genie can run: it is on, the dock is at the bottom, and neither
    /// Docklume nor Windows asks for less motion.
    fn genie_allowed(&self) -> bool {
        !crate::preview_mode()
            && !crate::side_mode()
            && !self.island_only()
            && self.config.genie
            && !self.config.reduced_motion
            && self.config.position == docklume_config::DockPosition::Bottom
            && animations_enabled()
    }

    /// Takes a copy of the window in front, on a worker, if it has changed
    /// since the last one: another window, another place, or input since.
    /// The copy stays in memory only, at half size, and only for open
    /// windows; closing them drops it.
    fn take_close_shot(&mut self) {
        if !self.genie_allowed() || self.fullscreen || self.shooting.load(Ordering::Acquire) {
            return;
        }
        let front = tracker::foreground_window();
        if !self
            .windows
            .iter()
            .any(|window| window.hwnd == front && !window.minimized)
        {
            return;
        }
        let Some(frame) = tracker::visible_frame(front) else {
            return;
        };
        let Some(screen) = primary_monitor().map(|monitor| monitor.screen) else {
            return;
        };
        let input = last_input();
        if self.shot_of == Some((front, frame, input)) {
            return;
        }
        self.shot_of = Some((front, frame, input));
        let shots = Arc::clone(&self.close_shots);
        let shooting = Arc::clone(&self.shooting);
        shooting.store(true, Ordering::Release);
        thread::spawn(move || {
            if let Some(snapshot) = Snapshot::capture(frame, screen)
                && let Ok(mut shots) = shots.lock()
            {
                shots.retain(|(hwnd, _)| *hwnd != front);
                shots.push((front, snapshot));
                if shots.len() > MAX_CLOSE_SHOTS {
                    shots.remove(0);
                }
            }
            shooting.store(false, Ordering::Release);
        });
    }

    /// Windows that have just closed fly into their app's icon from their
    /// last copy. One at a time, like minimizing; the others just go.
    /// Runs before the dock is laid out again, while a closing app that is
    /// not kept in the dock still has its icon.
    fn start_close_flights(&mut self, closed: &[(isize, String)]) {
        let shots: Vec<(isize, Snapshot)> = match self.close_shots.lock() {
            Ok(mut shots) => {
                let (gone, kept) = std::mem::take(&mut *shots)
                    .into_iter()
                    .partition(|(hwnd, _)| closed.iter().any(|(closed, _)| closed == hwnd));
                *shots = kept;
                gone
            }
            Err(_) => return,
        };
        if !self.started || self.fullscreen || !self.genie_allowed() || !self.flights.is_empty() {
            return;
        }
        let Some(screen) = primary_monitor().map(|monitor| monitor.screen) else {
            return;
        };
        for (hwnd, app_id) in closed {
            let Some((_, snapshot)) = shots.iter().find(|(shot, _)| shot == hwnd) else {
                continue;
            };
            let Some(slot) = self.icon_slot(app_id, snapshot.aspect()) else {
                continue;
            };
            if let Some(flight) = Flight::close(&self.gfx, *hwnd, snapshot, slot, screen) {
                flight.tuck_under(self.visual);
                self.flights.push(flight);
                self.last_frame = Instant::now();
                break;
            }
        }
    }

    fn start_flights(&mut self, windows: &[isize]) {
        self.show_stand_ins(windows);
        self.aim_flights();
    }

    /// Gives each new minimize flight its slot, now that the dock shows it.
    fn aim_flights(&mut self) {
        let slots: Vec<(usize, Option<RECT>)> = self
            .flights
            .iter()
            .enumerate()
            .filter(|(_, flight)| flight.needs_aim())
            .map(|(index, flight)| (index, self.minimized_slot(flight.hwnd, flight.aspect())))
            .collect();
        for (index, slot) in slots {
            if let (Some(slot), Some(flight)) = (slot, self.flights.get_mut(index)) {
                flight.aim(&self.gfx, slot);
                if !self.config.show_minimized {
                    flight.tuck_under(self.visual);
                }
            }
        }
    }

    fn show_stand_ins(&mut self, windows: &[isize]) {
        // Respect "Animation effects" being turned off in Windows settings.
        // One genie at a time: minimizing everything at once (Win+D) would
        // otherwise take a screen snapshot per window.
        if crate::preview_mode()
            || self.island_only()
            || !self.config.genie
            || self.config.reduced_motion
            || self.config.position != docklume_config::DockPosition::Bottom
            || !animations_enabled()
            || !self.flights.is_empty()
        {
            return;
        }
        let Some(screen) = primary_monitor().map(|monitor| monitor.screen) else {
            return;
        };
        for &hwnd in windows {
            let last_seen = self.last_rects.get(&hwnd).copied();
            let Some((from, frame)) = tracker::rect_before_minimize(hwnd, last_seen) else {
                continue;
            };
            if let Some(flight) = Flight::start(&self.gfx, hwnd, from, frame, screen) {
                self.flights.push(flight);
                self.last_frame = Instant::now();
            }
        }
    }

    fn on_mouse_move(&mut self) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let mut point = POINT::default();
        // SAFETY: `point` remains alive for the duration of the call.
        unsafe { GetCursorPos(&mut point)? };

        let local = stage.local(point);
        if self.update_drag(point) {
            self.cursor = local.0;
            return self.drag_to(point);
        }
        let Some(stage) = &self.stage else {
            return Ok(());
        };

        // Keep the active-area boundary aligned with the icons as they grow.
        let rise = stage.icon * (stage.magnifier.max_scale - 1.0) * self.amount.value;
        let ceiling = -rise - LEAVE_HALO * stage.scale;
        if self.hovering && stage.local(point).1 < ceiling {
            return self.on_mouse_leave();
        }

        self.cursor = stage.local(point).0;
        if !self.hovering {
            self.hovering = true;
            self.amount.target = 1.0;
            self.slide.target = 0.0;
            self.last_frame = Instant::now();
            // SAFETY: Timer on our own window; killing a timer that is not set is harmless.
            unsafe {
                let _ = KillTimer(Some(self.input), HIDE_TIMER);
            }
            self.place_windows()?;
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.input,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is a valid structure with its size initialized.
            unsafe { TrackMouseEvent(&mut track)? };
        }
        self.render()?;
        self.update_previews();
        Ok(())
    }

    fn on_mouse_leave(&mut self) -> Result<()> {
        if !self.hovering || self.drag.is_some() {
            return Ok(());
        }
        self.hovering = false;
        self.amount.target = 0.0;
        self.last_frame = Instant::now();
        if self.config.auto_hide {
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), HIDE_TIMER, HIDE_DELAY_MS, None) };
        }
        self.place_windows()?;
        self.render()?;
        self.update_previews();
        Ok(())
    }

    /// Shows the previews of the hovered app's windows, after a delay, or
    /// puts them away when the pointer is no longer on such an app.
    fn update_previews(&mut self) {
        let hovered_app = (self.hovering && self.drag.is_none())
            .then(|| self.hovered.and_then(|index| self.entries.get(index)))
            .flatten()
            .filter(|entry| entry.role == Role::App)
            .and_then(|entry| entry.id.clone());
        // Hover previews follow the pointer; previews opened by a click
        // (with hover previews off) stay while the pointer is on that app.
        let target = if self.config.window_previews {
            hovered_app
        } else {
            hovered_app.filter(|id| self.preview_for.as_ref() == Some(id))
        };
        if target == self.preview_for {
            return;
        }
        self.preview_for = target.clone();
        let Some(id) = target else {
            crate::previews::unhover();
            return;
        };
        match self.preview_request(&id) {
            Some(request) => crate::previews::hover(request),
            None => crate::previews::unhover(),
        }
    }

    /// What the previews of `id`'s windows need, anchored on the hovered icon.
    fn preview_request(&self, id: &str) -> Option<crate::previews::Request> {
        let windows = self.windows_of(id);
        let (anchor, side) = self.preview_anchor()?;
        let mut zone = RECT::default();
        // SAFETY: Reads our own window's rectangle.
        unsafe {
            let _ = GetWindowRect(self.input, &mut zone);
        }
        Some(crate::previews::Request {
            windows,
            anchor,
            side,
            zone,
            light: self.assets_for.1,
            owner: self.visual,
            notify: PREVIEWS_CHANGED,
        })
    }

    /// Whether a click on this entry shows its windows side by side.
    fn click_picks_window(&self, entry: &Entry) -> bool {
        self.config.click_shows_windows
            && entry.role == Role::App
            && entry.id.as_deref().is_some_and(|id| self.windows_of(id).len() >= 2)
    }

    /// The middle of the hovered icon's outer edge at full magnification.
    fn preview_anchor(&self) -> Option<((i32, i32), launcher::FlyoutSide)> {
        use docklume_config::DockPosition;
        let stage = self.stage.as_ref()?;
        let state = magnify(&stage.layout, self.cursor, self.amount.value, &stage.magnifier);
        let rect = state.rects.get(self.hovered?)?;
        let grown = if self.config.magnification { stage.magnifier.max_scale } else { 1.0 };
        let top = rect.y + rect.height - stage.icon * grown;
        let point = stage.screen_point(rect.x + rect.width / 2.0, top.min(rect.y));
        let side = match self.config.position {
            DockPosition::Bottom => launcher::FlyoutSide::Above,
            DockPosition::Top => launcher::FlyoutSide::Below,
            DockPosition::Left => launcher::FlyoutSide::RightOf,
            DockPosition::Right => launcher::FlyoutSide::LeftOf,
        };
        Some(((point.x, point.y), side))
    }

    fn hide_if_unused(&mut self) -> Result<()> {
        if !self.config.auto_hide || self.hovering || self.drag.is_some() {
            return Ok(());
        }
        self.slide.target = 1.0;
        self.last_frame = Instant::now();
        self.place_windows()
    }

    /// Only running or pinned apps can be dragged; the Explorer, Start,
    /// and recent apps stay in place.
    fn is_draggable(&self, entry: &Entry) -> bool {
        entry.role == Role::App
            && entry.id.as_ref().is_some_and(|id| {
                *id != explorer_id() && (self.roster.is_pinned(id) || self.roster.is_running(id))
            })
    }

    fn on_press(&mut self) -> Result<()> {
        // A click on the dock puts the previews away, as on the taskbar,
        // unless it is on an app whose windows the click is about to show.
        let picking = self
            .hovered
            .and_then(|index| self.entries.get(index))
            .is_some_and(|entry| self.click_picks_window(entry));
        if !picking {
            crate::previews::dismiss();
            self.preview_for = None;
        }
        let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
            return Ok(());
        };
        if !self.is_draggable(entry) {
            return Ok(());
        }
        let mut at = POINT::default();
        // SAFETY: `at` lives for the call; capture keeps mouse input while dragging
        // outside the input window.
        unsafe {
            GetCursorPos(&mut at)?;
            SetCapture(self.input);
        }
        self.press = entry.id.clone().map(|id| Press { id, at });
        Ok(())
    }

    /// Starts a drag once the cursor moves past the system drag threshold.
    /// Returns `true` while a drag is in progress.
    fn update_drag(&mut self, point: POINT) -> bool {
        if self.drag.is_none()
            && let Some(press) = &self.press
        {
            // SAFETY: Read-only query.
            let threshold = unsafe { GetSystemMetrics(SM_CXDRAG) }.max(1);
            if (point.x - press.at.x).abs() > threshold || (point.y - press.at.y).abs() > threshold
            {
                self.drag = Some(Dragging {
                    id: press.id.clone(),
                    point,
                    removing: false,
                });
            }
        }
        self.drag.is_some()
    }

    /// Moves the dragged icon and reorders the pinned apps live, as in macOS.
    fn drag_to(&mut self, point: POINT) -> Result<()> {
        let (Some(stage), Some(drag)) = (&self.stage, &mut self.drag) else {
            return Ok(());
        };
        drag.point = point;
        let id = drag.id.clone();
        let pinned = self.roster.is_pinned(&id);
        let top = -stage.icon * (stage.magnifier.max_scale - 1.0 + REMOVE_DISTANCE);
        drag.removing = pinned && stage.local(point).1 < top;
        if drag.removing {
            return self.render();
        }

        let state = magnify(
            &stage.layout,
            self.cursor,
            self.amount.value,
            &stage.magnifier,
        );
        let explorer = explorer_id();
        let mut before: Option<String> = None;
        let mut pinned_end = f32::MIN;
        for (entry, rect) in self.entries.iter().zip(&state.rects) {
            let Some(other) = entry.id.as_ref() else {
                continue;
            };
            if entry.role != Role::App
                || *other == id
                || *other == explorer
                || !self.roster.is_pinned(other)
            {
                continue;
            }
            pinned_end = rect.x + rect.width;
            if before.is_none() && rect.x + rect.width / 2.0 > self.cursor {
                before = Some(other.clone());
            }
        }
        // An unpinned app is pinned only when dropped among the pinned ones.
        if !pinned && before.is_none() && self.cursor > pinned_end + stage.gap {
            return self.render();
        }

        let list = self.roster.pinned();
        let current = list
            .iter()
            .position(|pinned| *pinned == id)
            .map(|index| list.get(index + 1).cloned());
        if current == Some(before.clone()) {
            return self.render();
        }
        self.roster.pin_before(&id, before.as_deref());
        self.refresh()
    }

    /// Hover driven by a drag from another app: OLE takes the mouse, so the
    /// dock gets no WM_MOUSEMOVE meanwhile.
    fn hover_at(&mut self, x: i32, y: i32) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        self.cursor = stage.local(POINT { x, y }).0;
        if !self.hovering {
            self.hovering = true;
            self.amount.target = 1.0;
            self.slide.target = 0.0;
            self.last_frame = Instant::now();
            self.place_windows()?;
        }
        self.render()
    }

    fn drop_action(&self) -> DropAction {
        let Some(stage) = &self.stage else {
            return DropAction::Nothing;
        };
        let state = magnify(
            &stage.layout,
            self.cursor,
            self.amount.value,
            &stage.magnifier,
        );
        let target = state
            .icon_at(&stage.layout, self.cursor, stage.gap)
            .and_then(|index| self.entries.get(index));
        let Some(entry) = target else {
            return self.pin_action(&state);
        };
        let Some(id) = entry.id.clone() else {
            return DropAction::Nothing;
        };
        // Text, links or images dragged from a browser carry no file paths:
        // there is nothing to hand to an app or move.
        if self.incoming.is_empty() {
            return DropAction::Nothing;
        }
        match entry.role {
            // Any app in the dock takes the files, whether it is open or not:
            // classic programs (.exe) and Microsoft Store apps alike.
            Role::App if launcher::accepts_files(&id) => DropAction::OpenWith(id),
            // A minimized window's thumbnail opens the files with its app.
            Role::Window => window_of(&id)
                .and_then(|hwnd| self.windows.iter().find(|window| window.hwnd == hwnd))
                .map(|window| window.app_id.clone())
                .filter(|app| launcher::accepts_files(app))
                .map_or(DropAction::Nothing, DropAction::OpenWith),
            Role::Folder => DropAction::Transfer {
                copy: !self
                    .incoming
                    .iter()
                    .all(|file| files::same_volume(file, &id)),
                folder: id,
            },
            Role::App | Role::Start | Role::Tray => DropAction::Nothing,
        }
    }

    /// A single app or shortcut dropped between icons is pinned there.
    fn pin_action(&self, state: &docklume_core::magnify::Magnified) -> DropAction {
        let [file] = self.incoming.as_slice() else {
            return DropAction::Nothing;
        };
        let lower = file.to_lowercase();
        let target = if lower.ends_with(".lnk") {
            link_target(std::path::Path::new(file))
        } else {
            Some(file.clone())
        };
        let Some(id) = target
            .map(|target| normalize_id(&target))
            .filter(|id| id.ends_with(".exe"))
        else {
            return DropAction::Nothing;
        };
        let explorer = explorer_id();
        let before = self
            .entries
            .iter()
            .zip(&state.rects)
            .find(|(entry, rect)| {
                entry.role == Role::App
                    && entry.id.as_ref().is_some_and(|other| {
                        *other != explorer && *other != id && self.roster.is_pinned(other)
                    })
                    && rect.x + rect.width / 2.0 > self.cursor
            })
            .and_then(|(entry, _)| entry.id.clone());
        DropAction::Pin { id, before }
    }

    fn on_drag_enter(&mut self, incoming: Vec<String>, x: i32, y: i32) -> Result<DROPEFFECT> {
        self.incoming = incoming;
        self.on_drag_over(x, y)
    }

    fn on_drag_over(&mut self, x: i32, y: i32) -> Result<DROPEFFECT> {
        self.hover_at(x, y)?;
        Ok(self.drop_action().effect())
    }

    fn on_drag_leave(&mut self) -> Result<()> {
        self.incoming.clear();
        self.on_mouse_leave()
    }

    fn on_drop(&mut self, x: i32, y: i32) -> Result<DROPEFFECT> {
        self.hover_at(x, y)?;
        let action = self.drop_action();
        let effect = action.effect();
        let files = std::mem::take(&mut self.incoming);
        self.pending_drop = match action {
            DropAction::Nothing => None,
            DropAction::OpenWith(app) => {
                self.launching(app.clone());
                Some(Outside::OpenWith(app, files))
            }
            DropAction::Transfer { folder, copy } => Some(Outside::Transfer {
                folder,
                files,
                copy,
            }),
            DropAction::Pin { id, before } => {
                self.roster.pin_before(&id, before.as_deref());
                save_settings(&self.roster, &self.config);
                self.refresh()?;
                None
            }
        };
        if self.pending_drop.is_some() {
            // SAFETY: Posting a message to our own window.
            unsafe {
                let _ = PostMessageW(Some(self.input), DROP_RUN, WPARAM(0), LPARAM(0));
            }
        }
        // The mouse is still over the dock; the next WM_MOUSEMOVE starts a
        // tracked hover again.
        self.on_mouse_leave()?;
        Ok(effect)
    }

    fn on_release(&mut self) -> Result<Option<Outside>> {
        self.press = None;
        let Some(drag) = self.drag.take() else {
            // SAFETY: Releasing capture we may not hold is harmless.
            unsafe {
                let _ = ReleaseCapture();
            }
            return self.on_click();
        };
        // SAFETY: Same as above.
        unsafe {
            let _ = ReleaseCapture();
        }
        if drag.removing {
            self.roster.unpin(&drag.id);
        }
        save_settings(&self.roster, &self.config);
        self.refresh()?;
        self.leave_if_outside(drag.point)?;
        Ok(None)
    }

    /// Capture can be lost mid-drag (Alt+Tab, a system dialog): keep the order
    /// reached so far.
    fn cancel_drag(&mut self) -> Result<()> {
        self.press = None;
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        save_settings(&self.roster, &self.config);
        self.leave_if_outside(drag.point)?;
        self.render()
    }

    fn leave_if_outside(&mut self, point: POINT) -> Result<()> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let zone = stage.hover_zone;
        let inside = point.x >= zone.left
            && point.x < zone.right
            && point.y >= zone.top
            && point.y < zone.bottom;
        if inside {
            Ok(())
        } else {
            self.on_mouse_leave()
        }
    }

    fn windows_of(&self, id: &str) -> Vec<isize> {
        self.windows
            .iter()
            .filter(|window| window.app_id == id)
            .map(|window| window.hwnd)
            .collect()
    }

    /// On icon click, launches a closed app or brings its windows to the
    /// foreground. Clicking the app that is already in front minimizes it, as
    /// the Windows taskbar does; the next click brings it back.
    fn on_click(&mut self) -> Result<Option<Outside>> {
        let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
            return Ok(None);
        };
        let (Some(id), role) = (entry.id.clone(), entry.role) else {
            return Ok(None);
        };
        let windows = self.windows_of(&id);
        if role == Role::App {
            // Opening the app is seeing its notifications: its glow stops.
            crate::notecenter::seen_app(&id);
        }

        // As on the Windows taskbar: Shift+click opens another window of the
        // app, Ctrl+Shift+click opens it as administrator.
        if role == Role::App {
            // SAFETY: Read-only keyboard state queries.
            let (shift, ctrl) = unsafe {
                (
                    GetKeyState(i32::from(VK_SHIFT.0)) < 0,
                    GetKeyState(i32::from(VK_CONTROL.0)) < 0,
                )
            };
            if shift {
                self.launching(id.clone());
                return Ok(Some(if ctrl {
                    Outside::OpenAsAdmin(id)
                } else {
                    Outside::Open(id)
                }));
            }
        }

        // Two or more windows: show them side by side to pick one, as the
        // Windows taskbar does for a group.
        if role == Role::App && windows.len() >= 2 && self.config.click_shows_windows {
            if let Some(request) = self.preview_request(&id) {
                self.preview_for = Some(id);
                crate::previews::show_now(request);
                return Ok(None);
            }
        }

        Ok(match role {
            Role::App if windows.is_empty() => {
                self.launching(id.clone());
                Some(Outside::Open(id))
            }
            Role::App if windows.contains(&tracker::foreground_window()) => {
                Some(Outside::Minimize(windows))
            }
            Role::App => self.activating(windows),
            Role::Start => Some(Outside::OpenStart),
            Role::Window => window_of(&id).and_then(|hwnd| self.activating(vec![hwnd])),
            Role::Folder => Some(Outside::Open(id)),
            Role::Tray => {
                // The panel opens right above the icon: its name goes away
                // until the pointer leaves the icon.
                self.tray_label_off = self.hovered;
                let _ = self.render();
                self.tray_click(&id)
            }
        })
    }

    /// Middle click on an app opens another window of it, as on the Windows
    /// taskbar.
    fn on_middle_click(&mut self) -> Result<Option<Outside>> {
        let Some(entry) = self.hovered.and_then(|index| self.entries.get(index)) else {
            return Ok(None);
        };
        let (Some(id), Role::App) = (entry.id.clone(), entry.role) else {
            return Ok(None);
        };
        self.launching(id.clone());
        Ok(Some(Outside::Open(id)))
    }

    /// Right-click prepares the menu for the item under the cursor, or the dock
    /// menu when over empty space or a divider.
    fn on_right_click(&mut self) -> Result<Option<Outside>> {
        // The menu replaces the previews; resting on the icon again after
        // it closes brings them back.
        crate::previews::dismiss();
        self.preview_for = None;
        let Some(stage) = &self.stage else {
            return Ok(None);
        };
        let state = magnify(
            &stage.layout,
            self.cursor,
            self.amount.value,
            &stage.magnifier,
        );
        let target_entry = self.hovered.and_then(|index| {
            let entry = self.entries.get(index)?;
            // The tray has no menu of its own: it gets the dock's.
            if entry.role == Role::Tray {
                return None;
            }
            Some((entry.id.clone()?, entry.role, *state.rects.get(index)?))
        });
        let gap = (stage.gap / 2.0).round() as i32;

        let (target, items, anchor) = match target_entry {
            Some((id, role, rect)) => {
                let windows = self.windows_of(&id);
                let anchor = stage.screen_point(rect.x + rect.width / 2.0, rect.y - gap as f32);
                let recent = if role == Role::App { app_recent(&id, &windows) } else { Vec::new() };
                let items = self.entry_menu(&id, role, &windows, &recent);
                (MenuTarget::Entry { id, role, windows, recent }, items, anchor)
            }
            None => {
                let anchor = stage.screen_point(self.cursor, -(gap as f32));
                let hiding = if self.config.auto_hide {
                    text().turn_hiding_off
                } else {
                    text().turn_hiding_on
                };
                let items = vec![
                    MenuItem::action(CMD_TOGGLE_HIDING, hiding),
                    MenuItem::action(CMD_SHOW_DESKTOP, text().show_desktop),
                    MenuItem::action(CMD_IMPORT_PINS, text().import_pins),
                    MenuItem::action(CMD_SETTINGS, text().settings),
                    MenuItem::Separator,
                    MenuItem::action(CMD_WEBSITE, text().website),
                    MenuItem::action(CMD_FEEDBACK, text().send_feedback),
                    MenuItem::Separator,
                    MenuItem::action(CMD_QUIT_DOCK, text().quit_dock),
                ];
                (MenuTarget::Dock, items, anchor)
            }
        };

        // Hide the label while the menu is open, as in macOS.
        self.hovered = None;
        self.hovering = false;
        self.render()?;
        Ok(Some(Outside::Menu(MenuRequest {
            target,
            items,
            anchor,
            dark: !uses_light_theme(),
        })))
    }

    fn entry_menu(
        &self,
        id: &str,
        role: Role,
        windows: &[isize],
        recent: &[docklume_shell::tasks::Recent],
    ) -> Vec<MenuItem> {
        let is_file = !id.starts_with("shell:") && !id.starts_with("::");
        let t = text();
        let mut items = Vec::new();
        match role {
            Role::App => {
                // The app's open windows (Docklume's own), then what the
                // Windows taskbar shows: the recent documents, the app's
                // name to start it again, pinning, closing and End task.
                for (index, &hwnd) in windows.iter().take(MENU_WINDOWS).enumerate() {
                    let title = tracker::title(hwnd);
                    if !title.is_empty() {
                        items.push(MenuItem::action(
                            CMD_WINDOW + index as u32,
                            shorten(&title, MENU_TITLE_CHARS).replace('&', "&&"),
                        ));
                    }
                }
                if !items.is_empty() {
                    items.push(MenuItem::Separator);
                }
                if !recent.is_empty() {
                    items.push(MenuItem::Action {
                        command: 0,
                        label: t.recent.into(),
                        checked: false,
                        enabled: false,
                    });
                    for (index, document) in recent.iter().enumerate() {
                        items.push(MenuItem::action(
                            CMD_RECENT + index as u32,
                            shorten(&document.name, MENU_TITLE_CHARS).replace('&', "&&"),
                        ));
                    }
                    items.push(MenuItem::Separator);
                }
                let name = self
                    .icons
                    .get(id, source_size(32))
                    .map(|visual| visual.name)
                    .unwrap_or_else(|_| display_name(id));
                let open = if name.trim().is_empty() {
                    if windows.is_empty() { t.open.to_owned() } else { t.new_window.to_owned() }
                } else {
                    name.replace('&', "&&")
                };
                items.push(MenuItem::action(CMD_OPEN, open));
                if id != explorer_id() {
                    let pinned = self.roster.is_pinned(id);
                    items.push(MenuItem::action(
                        CMD_TOGGLE_PIN,
                        if pinned { t.unpin_from_dock } else { t.pin_to_dock },
                    ));
                    if crate::side_mode() {
                        items.push(MenuItem::action(CMD_MOVE_DOCK, t.move_to_main_dock));
                    } else if self.config.second_dock.enabled {
                        items.push(MenuItem::action(CMD_MOVE_DOCK, t.move_to_side_dock));
                    }
                }
                if is_file {
                    items.push(MenuItem::action(CMD_RUN_AS_ADMIN, t.run_as_admin));
                    items.push(MenuItem::action(CMD_REVEAL, t.show_in_explorer));
                }
                if !windows.is_empty() {
                    items.push(MenuItem::Separator);
                    items.push(MenuItem::action(
                        CMD_QUIT_APP,
                        if windows.len() == 1 { t.close_one_window } else { t.close_all_windows },
                    ));
                    if docklume_shell::tasks::can_end(windows) {
                        items.push(MenuItem::action(CMD_END_TASK, t.end_task));
                    }
                }
            }
            Role::Start => items.push(MenuItem::action(CMD_OPEN, t.open)),
            Role::Window => {
                items.push(MenuItem::action(CMD_OPEN, t.open));
                items.push(MenuItem::Separator);
                items.push(MenuItem::action(CMD_CLOSE_WINDOW, t.close_window));
            }
            Role::Folder => {
                items.push(MenuItem::action(CMD_OPEN, t.open));
                items.push(MenuItem::action(CMD_REVEAL, t.show_in_explorer));
            }
            Role::Tray => {}
        }
        items
    }

    fn on_command(&mut self, target: MenuTarget, command: u32) -> Result<Option<Outside>> {
        let MenuTarget::Entry {
            id,
            role,
            windows,
            recent,
        } = target
        else {
            return match command {
                CMD_QUIT_DOCK => Ok(Some(Outside::QuitDock)),
                CMD_TOGGLE_HIDING => self.toggle_hiding().map(|()| None),
                CMD_IMPORT_PINS => self.import_taskbar_pins().map(|()| None),
                CMD_SHOW_DESKTOP => Ok(Some(Outside::ShowDesktop)),
                CMD_SETTINGS => Ok(Some(Outside::OpenSettings)),
                CMD_WEBSITE => {
                    if let Err(e) = launcher::open(docklume_shell::links::WEBSITE) {
                        eprintln!("docklume: {e}");
                    }
                    Ok(None)
                }
                CMD_FEEDBACK => {
                    let mail = docklume_shell::links::feedback_mailto(env!("CARGO_PKG_VERSION"));
                    if let Err(e) = launcher::open(&mail) {
                        eprintln!("docklume: {e}");
                    }
                    Ok(None)
                }
                _ => Ok(None),
            };
        };
        Ok(match command {
            CMD_OPEN if role == Role::Start => Some(Outside::OpenStart),
            CMD_OPEN if role == Role::Window => {
                window_of(&id).and_then(|hwnd| self.activating(vec![hwnd]))
            }
            CMD_CLOSE_WINDOW => {
                launcher::close(&window_of(&id).into_iter().collect::<Vec<_>>());
                None
            }
            CMD_OPEN => {
                if role == Role::App {
                    self.launching(id.clone());
                }
                Some(Outside::Open(id))
            }
            CMD_MOVE_DOCK => {
                self.move_to_other_dock(&id)?;
                None
            }
            CMD_TOGGLE_PIN => {
                // Unpinning here also unpins on the Windows taskbar, as there is
                // only one taskbar for the user. Pinning cannot go the other way.
                let on_taskbar = self
                    .config
                    .taskbar_pins
                    .as_ref()
                    .is_some_and(|pins| pins.contains(&id));
                let unpinning = self.roster.is_pinned(&id);
                if unpinning {
                    self.roster.unpin(&id);
                } else {
                    self.roster.pin(&id);
                }
                save_settings(&self.roster, &self.config);
                self.refresh()?;
                (unpinning && on_taskbar).then_some(Outside::UnpinFromTaskbar(id))
            }
            CMD_RUN_AS_ADMIN => Some(Outside::OpenAsAdmin(id)),
            CMD_REVEAL => Some(Outside::Reveal(id)),
            CMD_QUIT_APP => {
                launcher::close(&windows);
                None
            }
            CMD_END_TASK => {
                let ended = docklume_shell::tasks::end_task(&windows);
                if ended == 0 {
                    eprintln!("docklume: End task could not end `{id}`");
                }
                None
            }
            recent_item if (CMD_RECENT..CMD_RECENT + MENU_RECENT).contains(&recent_item) => {
                // Opened by the app it belongs to, as from the taskbar.
                let is_file = !id.starts_with("shell:") && !id.starts_with("::");
                recent.get((recent_item - CMD_RECENT) as usize).map(|document| {
                    if is_file {
                        Outside::OpenWith(id.clone(), vec![document.target.clone()])
                    } else {
                        Outside::Open(document.target.clone())
                    }
                })
            }
            window => {
                let index = window.checked_sub(CMD_WINDOW).map(|index| index as usize);
                index
                    .and_then(|index| windows.get(index))
                    .and_then(|&hwnd| self.activating(vec![hwnd]))
            }
        })
    }

    /// Saves a choice made in the island's own menu, which already shows it.
    fn save_from_island(&mut self, change: impl FnOnce(&mut Config)) -> Result<()> {
        if let Err(error) = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            change(&mut disk);
            disk
        }) {
            eprintln!("Docklume: could not save the island's choice: {error}");
            return Ok(());
        }
        self.reload_config()
    }

    /// Moves a pinned app from this dock to the other one.
    fn move_to_other_dock(&mut self, id: &str) -> Result<()> {
        self.roster.unpin(id);
        let side = crate::side_mode();
        let id = id.to_owned();
        if let Err(error) = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            if side {
                docklume_config::move_to_main_dock(&mut disk, &id);
            } else {
                docklume_config::move_to_side_dock(&mut disk, &id);
            }
            disk
        }) {
            eprintln!("Docklume: could not move the app: {error}");
        }
        if !side {
            self.config.second_dock.pinned.push(id.clone());
        }
        docklume_shell::dock_link::notify_class(if side {
            WINDOW_CLASS
        } else {
            docklume_shell::dock_link::SIDE_WINDOW_CLASS
        });
        self.refresh()
    }

    /// Side dock: follows the settings file, and closes when it is turned off.
    fn reload_side_config(&mut self, saved: Config) -> Result<()> {
        if !saved.second_dock.enabled {
            request_quit();
            return Ok(());
        }
        let config = side_view(saved);
        if config.pinned != self.roster.pinned() {
            self.roster = Roster::new(config.pinned.clone(), Vec::new());
            self.sync_thumbnails();
        }
        if config.icon_overrides != self.config.icon_overrides {
            self.assets_for = (0.0, false, 0);
        }
        if config.language != self.config.language {
            strings::set_language(config.language);
            self.assets_for = (0.0, false, 0);
        }
        if config.auto_hide != self.config.auto_hide {
            self.slide.target = if config.auto_hide { 1.0 } else { 0.0 };
            self.last_frame = Instant::now();
        }
        self.config = config;
        self.stage = None;
        self.sync()?;
        self.refresh()
    }

    /// Main dock: applies pins moved between the docks by Settings or the side dock.
    fn reconcile_side_pins(&mut self, saved: &Config) {
        let side = &saved.second_dock.pinned;
        let mut changed = false;
        for id in self.roster.pinned().to_vec() {
            if side.contains(&id) {
                self.roster.unpin(&id);
                changed = true;
            }
        }
        for id in &saved.pinned {
            if !self.roster.is_pinned(id)
                && self.config.second_dock.pinned.contains(id)
                && !side.contains(id)
            {
                self.roster.pin(id);
                changed = true;
            }
        }
        if changed {
            save_settings(&self.roster, &self.config);
            self.config.pinned = self.roster.pinned().to_vec();
        }
    }

    /// The settings app saved a change: read it and apply what differs.
    fn reload_config(&mut self) -> Result<()> {
        let Ok(Some(saved)) = docklume_config::load(&docklume_config::default_path()) else {
            return Ok(());
        };
        if crate::side_mode() {
            return self.reload_side_config(saved);
        }
        self.reconcile_side_pins(&saved);
        crate::side_dock::configure(&saved);
        crate::taskbar_size::apply(saved.windows_taskbar.height);
        // Pinned and recent apps belong to the dock; the settings app only
        // changes the rest.
        let config = Config {
            pinned: self.config.pinned.clone(),
            recent: self.config.recent.clone(),
            taskbar_pins: self.config.taskbar_pins.clone(),
            ..saved
        };
        if config == self.config {
            crate::notecenter::configure(&config, self.visual.0 as isize);
            crate::native_island::configure(&config);
            return Ok(());
        }
        if config.icon_overrides != self.config.icon_overrides {
            // Redraw every icon with the new custom ones. The stage must be
            // rebuilt too: `refresh` skips work while its key is unchanged,
            // and custom icons are not part of that key, so without this a new
            // or reset icon only showed after the dock restarted.
            self.assets_for = (0.0, false, 0);
            self.stage = None;
        }
        if config.language != self.config.language {
            strings::set_language(config.language);
            // Labels are drawn text: redraw them in the new language.
            self.assets_for = (0.0, false, 0);
            self.stage = None;
        }
        if !config.genie
            || config.reduced_motion
            || config.position != docklume_config::DockPosition::Bottom
        {
            self.restore_transitions();
            self.snapshots.clear();
            self.launches.clear();
            self.unpark();
        }
        if config.auto_hide != self.config.auto_hide {
            self.slide.target = if config.auto_hide { 1.0 } else { 0.0 };
            self.last_frame = Instant::now();
        }
        if config.position != self.config.position {
            self.hovering = false;
            self.hovered = None;
            self.drag = None;
            self.press = None;
            self.amount = Spring::at(0.0, HOVER_OMEGA);
            if config.auto_hide {
                self.slide = Spring::at(1.0, SLIDE_OMEGA);
            }
        }
        if !config.window_previews {
            crate::previews::dismiss();
            self.preview_for = None;
        }
        let dock_switched = config.dock_enabled != self.config.dock_enabled;
        self.config = config;
        if dock_switched {
            self.apply_dock_visibility()?;
        }
        self.configure_tray();
        self.sync_thumbnails();
        self.apply_menu_bar_setting();
        self.update_menu_bar_app()?;
        self.calm_windows();
        self.refresh()
    }

    /// Adds the apps pinned to the Windows taskbar that the dock does not
    /// have yet, in the taskbar's order, after the dock's own pins. Nothing is
    /// removed or reordered: the dock imports them by itself only the first
    /// time it runs, and pins the user removed since then stay removed until
    /// they ask for this.
    /// Brings pins and unpins made on the Windows taskbar to the dock, as if
    /// it were the taskbar: what was pinned there is pinned here, what was
    /// unpinned there is unpinned here. Apps pinned only in the dock stay.
    /// Windows offers no way to do the reverse (pin to the taskbar).
    fn sync_taskbar_pins(&mut self) -> Result<()> {
        if crate::side_mode() {
            return Ok(());
        }
        let pruned = self.prune_missing_pins();
        let Some(current) = taskbar_pins_if_readable() else {
            if pruned {
                save_settings(&self.roster, &self.config);
                return self.refresh();
            }
            return Ok(());
        };
        let Some(previous) = self.config.taskbar_pins.replace(current.clone()) else {
            // First look since this feature: remember, change nothing.
            save_settings(&self.roster, &self.config);
            return Ok(());
        };
        if previous == current {
            if pruned {
                save_settings(&self.roster, &self.config);
                return self.refresh();
            }
            return Ok(());
        }
        for id in current.iter().filter(|id| !previous.contains(id)) {
            self.roster.pin(id);
        }
        for id in previous.iter().filter(|id| !current.contains(id)) {
            self.roster.unpin(id);
        }
        save_settings(&self.roster, &self.config);
        self.refresh()
    }

    /// Unpins apps that were uninstalled, so no broken icon stays behind, as
    /// the Windows taskbar drops them. Returns whether anything changed.
    fn prune_missing_pins(&mut self) -> bool {
        let ready = self.born.elapsed() >= STORE_READY;
        let exists = |id: &str| (!ready && id.starts_with("shell:")) || app_exists(id);
        let missing: Vec<String> = self
            .roster
            .pinned()
            .iter()
            .filter(|id| tracker::is_throwaway(id) || !exists(id))
            .cloned()
            .collect();
        for id in &missing {
            self.roster.unpin(id);
        }
        let forgot = self
            .roster
            .retain_recent(|id| tracker::can_be_recent(id) && exists(id));
        forgot || !missing.is_empty()
    }

    fn import_taskbar_pins(&mut self) -> Result<()> {
        for id in taskbar_pins() {
            self.roster.pin(&id);
        }
        save_settings(&self.roster, &self.config);
        self.refresh()
    }

    fn toggle_hiding(&mut self) -> Result<()> {
        self.config = docklume_config::update(&docklume_config::default_path(), |mut disk| {
            disk.auto_hide = !disk.auto_hide;
            disk
        })?;
        self.slide.target = if self.config.auto_hide { 1.0 } else { 0.0 };
        self.last_frame = Instant::now();
        self.refresh()
    }

    /// `until: None` is the bounce of an app being opened, which the user can
    /// turn off; a request for attention always bounces.
    fn start_bounce(&mut self, id: String, until: Option<f32>) {
        if self.config.reduced_motion
            || !animations_enabled()
            || (until.is_none() && !self.config.bounce_on_open)
        {
            return;
        }
        self.bounces.entry(id).or_insert(Bounce {
            start: Instant::now(),
            until,
        });
        self.last_frame = Instant::now();
    }

    /// An app is being opened from the dock: it bounces, and its first window
    /// flies out of the dock icon.
    fn launching(&mut self, id: String) {
        let now = Instant::now();
        self.launches
            .retain(|(app, at)| *app != id && now.duration_since(*at) < LAUNCH_WINDOW);
        if self.genie_allowed() {
            self.launches.push((id.clone(), now));
        }
        self.start_bounce(id, None);
    }

    /// Moves a window that has just opened from the dock outside the screen,
    /// without the system's animations, so it can be copied and flown out of
    /// the dock icon to where it was; `unpark` puts it back.
    fn park(&mut self, hwnd: isize, app_id: String) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsZoomed, SM_CYVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOSIZE, SWP_NOZORDER,
        };
        if self.parked.is_some() || !self.flights.is_empty() || self.fullscreen || !self.genie_allowed() {
            return;
        }
        let window = HWND(hwnd as *mut _);
        // SAFETY: Read-only queries of a window handle; a stale one fails.
        let (zoomed, mut home) = unsafe {
            let mut home = RECT::default();
            (IsZoomed(window).as_bool(), GetWindowRect(window, &mut home).is_ok().then_some(home))
        };
        let (Some(home), Some(frame)) = (home.take(), tracker::visible_frame(hwnd)) else {
            return;
        };
        let Some(screen) = primary_monitor().map(|monitor| monitor.screen) else {
            return;
        };
        // Only windows on the dock's screen, and not covering it all.
        let inside = frame.left < screen.right && frame.right > screen.left
            && frame.top < screen.bottom && frame.bottom > screen.top;
        if !inside || zoomed && frame.bottom - frame.top >= screen.bottom - screen.top {
            return;
        }
        set_window_transitions(hwnd, false);
        if !self.calmed.contains(&hwnd) {
            self.calmed.push(hwnd);
        }
        // Below every screen, at the same left edge: the nearest monitor (so
        // the DPI) stays the same.
        // SAFETY: Plain metrics queries and a move of a live window.
        let moved = unsafe {
            let below = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) + 64;
            SetWindowPos(window, None, home.left, below, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
                .is_ok()
        };
        if !moved {
            return;
        }
        self.parked = Some(Parked { hwnd, home, frame, app_id });
        // SAFETY: Timers on our own window.
        unsafe {
            SetTimer(Some(self.input), PARK_TIMER, PARK_MS, None);
            SetTimer(Some(self.input), PARK_SAFETY_TIMER, PARK_SAFETY_MS, None);
        }
    }

    /// The parked window has had time to draw: copy it and fly it out of the
    /// dock icon. Anything that fails puts it straight back.
    fn fly_parked(&mut self) {
        let Some(parked) = &self.parked else {
            return;
        };
        let (hwnd, home, frame) = (parked.hwnd, parked.home, parked.frame);
        let flight = (|| {
            if !self.flights.is_empty() || !self.genie_allowed() || tracker::is_gone(hwnd) {
                return None;
            }
            let screen = primary_monitor()?.screen;
            let image = docklume_shell::screen::capture_window(
                hwnd,
                home.right - home.left,
                home.bottom - home.top,
            )?;
            let snapshot = Snapshot::of_window(&image, home, frame, screen)?;
            let slot = self.icon_slot(&parked.app_id, snapshot.aspect())?;
            Flight::restore(&self.gfx, hwnd, &snapshot, slot, screen)
        })();
        match flight {
            Some(flight) => {
                flight.tuck_under(self.visual);
                self.flights.push(flight);
                self.last_frame = Instant::now();
            }
            None => self.unpark(),
        }
    }

    /// Puts a parked window back where it opened.
    fn unpark(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{SWP_NOSIZE, SWP_NOZORDER};
        let Some(parked) = self.parked.take() else {
            return;
        };
        // SAFETY: Moves a window back; a closed one fails harmlessly.
        unsafe {
            let _ = KillTimer(Some(self.input), PARK_TIMER);
            let _ = KillTimer(Some(self.input), PARK_SAFETY_TIMER);
            let _ = SetWindowPos(
                HWND(parked.hwnd as *mut _),
                None,
                parked.home.left,
                parked.home.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn on_attention(&mut self, hwnd: isize) {
        if hwnd == tracker::foreground_window() {
            return;
        }
        if let Some(window) = self.windows.iter().find(|window| window.hwnd == hwnd) {
            self.start_bounce(
                window.app_id.clone(),
                Some(ATTENTION_HOPS * bounce::HOP_SECONDS),
            );
        }
    }

    /// Refreshes open windows and recomposes the dock if anything changed.
    fn sync(&mut self) -> Result<()> {
        let previous = std::mem::replace(&mut self.windows, self.tracker.list());
        // The first window of an app opened from the dock flies out of its icon.
        if self.started && !self.launches.is_empty() {
            let now = Instant::now();
            self.launches.retain(|(_, at)| now.duration_since(*at) < LAUNCH_WINDOW);
            let opened = self.windows.iter().find(|window| {
                !window.minimized
                    && !previous.iter().any(|old| old.hwnd == window.hwnd)
                    && self.launches.iter().any(|(app, _)| *app == window.app_id)
            });
            if let Some(window) = opened {
                let (hwnd, app_id) = (window.hwnd, window.app_id.clone());
                self.launches.retain(|(app, _)| *app != app_id);
                self.park(hwnd, app_id);
            }
        }
        if !self.shot_timer && !crate::side_mode() {
            self.shot_timer = true;
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), CLOSE_SHOT_TIMER, CLOSE_SHOT_MS, None) };
        }
        // Windows that were open and have gone (not to another desktop).
        let closed: Vec<(isize, String)> = previous
            .into_iter()
            .filter(|old| {
                !old.minimized
                    && !self.windows.iter().any(|window| window.hwnd == old.hwnd)
                    && tracker::is_gone(old.hwnd)
            })
            .map(|old| (old.hwnd, old.app_id))
            .collect();
        if !closed.is_empty() {
            self.start_close_flights(&closed);
        }
        let windows = &self.windows;
        self.last_rects
            .retain(|hwnd, _| windows.iter().any(|window| window.hwnd == *hwnd));
        let tracked: Vec<isize> = self.windows.iter().map(|window| window.hwnd).collect();
        for hwnd in tracked {
            self.remember_rect(hwnd);
        }
        self.calm_windows();
        let recent_before = self.roster.recent().to_vec();
        let changed = self
            .roster
            .sync(self.windows.iter().map(|window| window.app_id.as_str()));
        self.roster.retain_recent(tracker::can_be_recent);
        if self.roster.recent() != recent_before.as_slice() {
            save_settings(&self.roster, &self.config);
        }

        // The launching app has opened a window, so finish its current bounce.
        let now = Instant::now();
        for (id, bounce) in &mut self.bounces {
            if bounce.until.is_none() && self.roster.is_running(id) {
                let elapsed = now.duration_since(bounce.start).as_secs_f32();
                bounce.until = Some(bounce::end_of_hop(elapsed));
            }
        }

        let minimized_before = self.minimized.clone();
        let now_minimized: Vec<isize> = self
            .windows
            .iter()
            .filter(|window| window.minimized)
            .map(|window| window.hwnd)
            .collect();
        // A window still flying in was added at minimize start and may not
        // report as minimized yet.
        let flights = &self.flights;
        self.minimized.retain(|hwnd| {
            now_minimized.contains(hwnd) || flights.iter().any(|flight| flight.hwnd == *hwnd)
        });
        for hwnd in now_minimized {
            if !self.minimized.contains(&hwnd) {
                self.minimized.push(hwnd);
            }
        }
        self.sync_thumbnails();
        let minimized = &self.minimized;
        self.snapshots.retain(|(hwnd, _)| minimized.contains(hwnd));

        if changed || self.minimized != minimized_before {
            self.refresh()?;
        }
        let newly_minimized: Vec<isize> = self
            .minimized
            .iter()
            .copied()
            .filter(|hwnd| !minimized_before.contains(hwnd))
            .collect();
        if self.started && !self.fullscreen {
            self.start_flights(&newly_minimized);
        }
        self.started = true;
        // A foreground-window change may mean an app entered or exited full-screen mode.
        self.update_fullscreen()
    }

    fn tick(&mut self) -> Result<Option<Outside>> {
        let now = Instant::now();
        let flying = self.flights.len();
        let gfx = &self.gfx;
        let snapshots = &mut self.snapshots;
        let mut restore = None;
        self.flights.retain_mut(|flight| {
            let going = flight.step(gfx, now);
            if flight.take_restore(!going) {
                restore = Some(flight.hwnd);
            }
            if !going && let Some(snapshot) = flight.take_snapshot_for_restore() {
                if snapshots.len() >= MAX_SNAPSHOTS {
                    snapshots.remove(0);
                }
                snapshots.push((flight.hwnd, snapshot));
            }
            going
        });
        if self.flights.len() != flying {
            // Confirm the windows really are minimized, or restored.
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), SYNC_TIMER, SYNC_DELAY_MS, None) };
        }
        ANIMATION_SPEED.store(self.config.animation_speed, Ordering::Relaxed);
        // Springs advance faster or slower with the Animation speed setting.
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(MAX_FRAME) * animation_speed();
        if self.config.reduced_motion || !animations_enabled() {
            self.amount = Spring::at(self.amount.target, HOVER_OMEGA);
            self.slide = Spring::at(self.slide.target, SLIDE_OMEGA);
        } else {
            self.amount.step(dt);
            self.slide.step(dt);
        }
        let fading = !self.fade.is_settled();
        if self.config.reduced_motion || !animations_enabled() {
            self.fade = Spring::at(self.fade.target, FADE_OMEGA);
        } else {
            self.fade.step(dt);
        }
        if fading && self.fade.is_settled() {
            // Faded out: hide the window; faded in: nothing more to do.
            self.place_windows()?;
        }
        self.last_frame = now;

        self.bounces.retain(|_, bounce| {
            let elapsed = now.duration_since(bounce.start).as_secs_f32();
            let until = bounce.until.unwrap_or_else(|| docklume_core::bounce::end_of_hop(LAUNCH_BOUNCE_LIMIT));
            elapsed < until
        });
        self.render()?;
        if let Some(hwnd) = restore
            && self.parked.as_ref().is_some_and(|parked| parked.hwnd == hwnd)
        {
            // An app opened from the dock: its window goes back in place.
            self.unpark();
            return Ok(None);
        }
        Ok(restore.map(|hwnd| Outside::Activate(vec![hwnd])))
    }

    /// Hides the taskbar and reserves its space again. After Explorer restarts,
    /// both the taskbar and AppBar registrations are new.
    fn retake_taskbar(&mut self) -> Result<()> {
        if !crate::preview_mode() && !self.island_only() {
            taskbar::take_over();
        }
        self.appbar = None;
        self.appbar = if crate::preview_mode() || self.island_only() {
            None
        } else {
            AppBar::register(self.visual, APPBAR_CALLBACK)
        };
        // The menu bar's reservation is gone as well: rebuild it.
        self.menubar = None;
        self.apply_menu_bar_setting();
        self.stage = None;
        self.refresh()
    }

    /// Hides the dock while the foreground window covers the entire screen and
    /// shows it again when it no longer does.
    /// Creates or removes the menu bar to match the settings.
    fn apply_menu_bar_setting(&mut self) {
        self.menubar = None;
        if crate::side_mode() {
            return;
        }
        crate::notecenter::configure(&self.config, self.visual.0 as isize);
        crate::native_island::configure(&self.config);
    }

    /// Shows the name of the app in front, as the macOS menu bar does.
    fn update_menu_bar_app(&mut self) -> Result<()> {
        if self.menubar.is_none() {
            return Ok(());
        }
        let front = tracker::foreground_window();
        let id = self
            .windows
            .iter()
            .find(|window| window.hwnd == front)
            .map_or_else(explorer_id, |window| window.app_id.clone());
        if !self.names.contains_key(&id) {
            let name = self
                .icons
                .get(&id, NAME_LOOKUP_SIZE)
                .map_or_else(|_| display_name(&id), |visual| visual.name);
            self.names.insert(id.clone(), name);
        }
        let name = self.names.get(&id).map_or("", String::as_str);
        match &mut self.menubar {
            Some(bar) => bar.set_app_name(&self.gfx, name),
            None => Ok(()),
        }
    }

    /// Notes where `hwnd` is on screen. A maximized window forgets it: its
    /// rectangle then comes from the work area, and a stale one from before
    /// could be taken after it is un-maximized.
    fn remember_rect(&mut self, hwnd: isize) {
        if self.parked.as_ref().is_some_and(|parked| parked.hwnd == hwnd) {
            return;
        }
        match tracker::screen_rect(hwnd) {
            Some((rect, false)) => {
                self.last_rects.insert(hwnd, rect);
            }
            Some((_, true)) => {
                self.last_rects.remove(&hwnd);
            }
            None => {}
        }
    }

    fn update_fullscreen(&mut self) -> Result<()> {
        if crate::side_mode() {
            return self.update_side_visibility();
        }
        // The window in front is where the user works: note where it is now.
        let front = tracker::foreground_window();
        if self.windows.iter().any(|window| window.hwnd == front) {
            self.remember_rect(front);
            if self.shot_of.is_none_or(|(shot, _, _)| shot != front) && self.genie_allowed() {
                // SAFETY: Timer on our own window.
                unsafe { SetTimer(Some(self.input), CLOSE_SHOT_SOON_TIMER, CLOSE_SHOT_SOON_MS, None) };
            }
        }
        self.update_menu_bar_app()?;
        let Some(monitor) = primary_monitor() else {
            return Ok(());
        };
        let fullscreen = tracker::foreground_is_fullscreen(monitor.screen);
        if fullscreen == self.fullscreen {
            return Ok(());
        }
        self.fullscreen = fullscreen;
        if let Some(bar) = &mut self.menubar {
            bar.set_visible(!fullscreen)?;
        }
        if fullscreen {
            self.hovering = false;
            self.amount = Spring::at(0.0, HOVER_OMEGA);
            self.press = None;
            self.drag = None;
            self.hide_at_once();
        }
        self.place_windows()?;
        // Or the dock would come back as it was last drawn: magnified.
        self.render()
    }

    /// With auto-hide on, puts the dock away without sliding. For when it goes
    /// off screen anyway: the pointer never "leaves" it then, so nothing else
    /// would hide it when it returns.
    fn hide_at_once(&mut self) {
        if self.config.auto_hide {
            self.slide = Spring::at(1.0, SLIDE_OMEGA);
        }
    }

    /// Repairs what the start-up could not do while Explorer was still coming
    /// up; does nothing when all is in place. Schedules its next run.
    fn check_shell(&mut self) -> Result<()> {
        if crate::preview_mode() {
            return Ok(());
        }
        self.checks += 1;
        if let Some(&delay) = CHECK_DELAYS_MS.get(self.checks) {
            // SAFETY: Timer on our own window.
            unsafe { SetTimer(Some(self.input), CHECK_TIMER, delay, None) };
        }
        if !crate::side_mode() {
            crate::taskbar_icons::configure(&self.config);
            crate::taskbar_hover::configure(&self.config, animations_enabled());
            if !self.island_only()
                && taskbar::primary_rect().is_some()
                && (self.appbar.is_none() || taskbar::needs_take_over())
            {
                self.retake_taskbar()?;
            }
        }
        if self.born.elapsed() < STORE_READY {
            return Ok(());
        }
        if crate::side_mode() {
            if self.prune_missing_pins() {
                save_settings(&self.roster, &self.config);
                return self.refresh();
            }
            return Ok(());
        }
        self.sync_taskbar_pins()
    }

    /// Starts the checks over, after a change of displays: a new monitor gets
    /// a taskbar of its own.
    fn recheck_shell(&mut self) {
        self.checks = 0;
        // SAFETY: Timer on our own window.
        unsafe { SetTimer(Some(self.input), CHECK_TIMER, CHECK_DELAYS_MS[0], None) };
    }

    /// Side dock: shown only while the desktop is in front, faded out while
    /// an app window is in use.
    fn update_side_visibility(&mut self) -> Result<()> {
        let front = tracker::foreground_window();
        let own = [self.visual.0 as isize, self.input.0 as isize];
        // Clicking the side dock itself changes nothing.
        if own.contains(&front) || self.drag.is_some() || self.press.is_some() {
            return Ok(());
        }
        let monitor = primary_monitor();
        let show = desktop_in_front(front, &self.windows, monitor.map(|m| m.screen));
        if show != self.side_hidden {
            return Ok(());
        }
        self.side_hidden = !show;
        self.fade.target = if show { 1.0 } else { 0.0 };
        self.last_frame = Instant::now();
        if !show {
            self.hovering = false;
            self.hovered = None;
            self.amount = Spring::at(0.0, HOVER_OMEGA);
        }
        self.place_windows()?;
        self.render()
    }

    fn on_appbar_notice(&mut self, notice: usize) -> Result<()> {
        match notice {
            // Windows notifications may be missing or unreliable, so use them
            // only as a signal to recheck the state.
            ABN_FULLSCREENAPP => self.update_fullscreen(),
            // The dock's own reservation can trigger this. The strip changes
            // only with the screen or dock size, already handled by `refresh`.
            _ => Ok(()),
        }
    }

    /// Starts or stops listening for network and volume changes to match the
    /// tray items that are on, then reads what the tray shows.
    fn configure_tray(&mut self) {
        crate::notecenter::configure(&self.config, self.visual.0 as isize);
        self.configure_extras();
        let tray = self.config.system_tray;
        let listening = !crate::side_mode() && !self.island_only();
        let window = self.visual.0 as isize;
        if listening && tray.network {
            if self.network_watch.is_none() {
                self.network_watch = NetworkWatch::new(window, TRAY_NETWORK);
            }
        } else {
            self.network_watch = None;
        }
        if listening && tray.volume {
            if self.audio_watch.is_none() {
                self.audio_watch = AudioWatch::new(window, TRAY_VOLUME);
            }
        } else {
            self.audio_watch = None;
        }
        // Windows does not report every change of Wi-Fi strength or battery
        // charge, so while either shows, look again every few seconds.
        // SAFETY: Timers on our own window.
        unsafe {
            if listening && (tray.network || tray.battery) {
                SetTimer(Some(self.input), TRAY_TIMER, TRAY_REFRESH_MS, None);
            } else {
                let _ = KillTimer(Some(self.input), TRAY_TIMER);
            }
        }
        self.read_tray();
    }

    /// The desktop clock and the options for the Windows taskbar.
    fn configure_extras(&self) {
        // Also here and not only while the dock moves: the taskbar's animation
        // follows it with the dock off.
        ANIMATION_SPEED.store(self.config.animation_speed, Ordering::Relaxed);
        if crate::side_mode() {
            return;
        }
        crate::deskclock::configure(&self.config, self.visual);
        crate::taskbar_icons::configure(&self.config);
        crate::taskbar_hover::configure(&self.config, animations_enabled());
    }

    /// Reads what the tray shows. Returns whether it changed. Called when
    /// Windows reports a change, and by `TRAY_TIMER` for the live levels.
    fn read_tray(&mut self) -> bool {
        let tray = self.config.system_tray;
        let mut state = tray::State::default();
        if tray.network {
            state.network = Some(status::network());
        }
        if tray.volume {
            // Following the default device is also what keeps the change
            // callback on the current speakers.
            let present = self
                .audio_watch
                .as_mut()
                .and_then(AudioWatch::volume)
                .is_some();
            state.volume = present.then(status::volume_percent).flatten();
        }
        if tray.battery {
            state.battery = battery().map(|battery| (battery.percent, battery.charging));
        }
        state.unread = tray.notifications && crate::notecenter::unread();
        let changed = state != self.tray;
        self.tray = state;
        changed
    }

    /// What a click on the tray item `id` asks Windows for.
    fn tray_click(&self, id: &str) -> Option<Outside> {
        let action = match tray::kind(id)? {
            tray::Kind::Overflow => {
                let (anchor, side) = self.tray_anchor()?;
                TrayAction::Overflow { anchor, side }
            }
            tray::Kind::Network => {
                let (anchor, side) = self.tray_anchor()?;
                TrayAction::Network {
                    wireless: !matches!(self.tray.network, Some(Network::Ethernet)),
                    anchor,
                    side,
                }
            }
            tray::Kind::Volume => {
                let (anchor, side) = self.tray_anchor()?;
                TrayAction::Volume { anchor, side }
            }
            // Quick Settings is where the battery's details are.
            tray::Kind::Quick | tray::Kind::Battery => {
                let (anchor, side) = self.tray_anchor()?;
                TrayAction::Quick { anchor, side }
            }
            tray::Kind::Notifications => {
                let (anchor, side) = self.tray_anchor()?;
                TrayAction::Notifications { anchor, side }
            }
        };
        Some(Outside::Tray(action, self.assets_for.1))
    }

    /// The edge of the hovered icon that faces the screen's centre, and the
    /// side of it a flyout opens on.
    fn tray_anchor(&self) -> Option<((i32, i32), launcher::FlyoutSide)> {
        self.tray_anchor_at(self.hovered?)
    }

    /// The notification list, opened from the bell (a click on an island
    /// banner whose app cannot be opened).
    fn open_notifications(&mut self) -> Result<Option<Outside>> {
        if self.island_only() {
            // No bell to open the list from: show Windows' own.
            return Ok(Some(Outside::Open("ms-actioncenter:".to_owned())));
        }
        let index = self.entries.iter().position(|entry| {
            entry
                .id
                .as_deref()
                .is_some_and(|id| tray::kind(id) == Some(tray::Kind::Notifications))
        });
        Ok(index
            .and_then(|index| self.tray_anchor_at(index))
            .map(|(anchor, side)| Outside::Tray(TrayAction::Notifications { anchor, side }, self.assets_for.1)))
    }

    fn tray_anchor_at(&self, index: usize) -> Option<((i32, i32), launcher::FlyoutSide)> {
        use docklume_config::DockPosition;
        let stage = self.stage.as_ref()?;
        let state = magnify(
            &stage.layout,
            self.cursor,
            self.amount.value,
            &stage.magnifier,
        );
        let rect = state.rects.get(index)?;
        // Local y = 0 is the edge facing the screen's centre on every side.
        let point = stage.screen_point(rect.x + rect.width / 2.0, rect.y);
        let side = match self.config.position {
            DockPosition::Bottom => launcher::FlyoutSide::Above,
            DockPosition::Top => launcher::FlyoutSide::Below,
            DockPosition::Left => launcher::FlyoutSide::RightOf,
            DockPosition::Right => launcher::FlyoutSide::LeftOf,
        };
        Some(((point.x, point.y), side))
    }

    /// Scrolling over the tray's volume changes the volume, as on the
    /// Windows taskbar.
    fn on_wheel(&mut self, delta: i32) -> Result<()> {
        let over_volume = self
            .hovered
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| entry.id.as_deref())
            .is_some_and(|id| tray::kind(id) == Some(tray::Kind::Volume));
        if over_volume && delta != 0 {
            // The change callback then redraws the speaker.
            status::nudge_volume(delta as f32 / 120.0 * WHEEL_VOLUME_STEP)?;
        }
        Ok(())
    }

    fn is_animating(&self) -> bool {
        !self.amount.is_settled()
            || !self.slide.is_settled()
            || !self.fade.is_settled()
            || !self.bounces.is_empty()
            || !self.flights.is_empty()
    }
}

/// Runs `action` on the app and logs failures; a transient failure must not
/// terminate the dock.
fn with_app(what: &str, action: impl FnOnce(&mut App) -> Result<()>) {
    with_app_then(what, |app| action(app).map(|()| None));
}

/// Like `with_app`, but `action` can request work to perform after releasing
/// the app state (see [`Outside`]).
fn with_app_then(what: &str, action: impl FnOnce(&mut App) -> Result<Option<Outside>>) {
    let outside = APP.with(|cell| {
        // Modal calls run outside the borrow, so this should not happen. If it
        // does, discard the message rather than terminating the dock.
        let Ok(mut app) = cell.try_borrow_mut() else {
            eprintln!("docklume: {what}: el dock estaba ocupado; se ignora");
            return None;
        };
        match app.as_mut().map(action) {
            Some(Ok(outside)) => outside,
            Some(Err(error)) => {
                eprintln!("docklume: {what}: {error:#}");
                None
            }
            None => None,
        }
    });
    if let Some(outside) = outside {
        run_outside(outside);
    }
}

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        // A window switch brings several foreground changes: wait for the last.
        // SAFETY: A timer on our own window.
        unsafe {
            SetTimer(Some(main_window()), SIDE_TIMER, SIDE_DELAY_MS, None);
        }
    } else if event == EVENT_SYSTEM_MINIMIZESTART {
        with_app("minimizar", |app| app.on_minimize_start(hwnd.0 as isize));
    } else if event == EVENT_SYSTEM_MINIMIZEEND {
        // Restored from outside the dock (Alt+Tab, the app itself): no shell
        // hook reports it, and a window the dock still thought minimized kept
        // its thumbnail and skipped the genie on its next minimize.
        with_app("restaurar", App::sync);
    } else if event == EVENT_OBJECT_CLOAKED || event == EVENT_OBJECT_UNCLOAKED {
        // Shows the windows of the virtual desktop in front, as the Windows
        // taskbar does. A desktop switch cloaks many windows at once; the
        // timer turns the burst into one re-read.
        // SAFETY: A timer on our own window.
        unsafe {
            SetTimer(Some(main_window()), SYNC_TIMER, SYNC_DELAY_MS, None);
        }
    }
}

/// Like `with_app`, for callers that need a value back (OLE callbacks).
fn with_app_value<T: Default>(what: &str, action: impl FnOnce(&mut App) -> Result<T>) -> T {
    let mut value = T::default();
    with_app(what, |app| {
        value = action(app)?;
        Ok(())
    });
    value
}

pub fn drag_enter(files: Vec<String>, x: i32, y: i32) -> DROPEFFECT {
    with_app_value("arrastre de archivos", |app| app.on_drag_enter(files, x, y))
}

pub fn drag_over(x: i32, y: i32) -> DROPEFFECT {
    with_app_value("arrastre de archivos", |app| app.on_drag_over(x, y))
}

pub fn drag_leave() {
    with_app("arrastre de archivos", App::on_drag_leave);
}

pub fn drop_files(x: i32, y: i32) -> DROPEFFECT {
    with_app_value("soltar archivos", |app| app.on_drop(x, y))
}

/// The recent documents of the app `id`, from its jump list.
fn app_recent(id: &str, windows: &[isize]) -> Vec<docklume_shell::tasks::Recent> {
    let app_id = id
        .strip_prefix("shell:AppsFolder\\")
        .map(str::to_owned)
        .or_else(|| windows.iter().find_map(|&hwnd| docklume_shell::tasks::app_id_of_window(hwnd)));
    app_id.map_or_else(Vec::new, |app_id| docklume_shell::tasks::recent_documents(&app_id, MENU_RECENT))
}

pub(crate) fn main_window() -> HWND {
    HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _)
}

/// Closes a Windows panel left open (the hidden icons) before one of ours opens.
fn close_native_panel() {
    if launcher::open_panel().is_some() {
        crate::panel_close::close();
    }
}

fn run_outside(outside: Outside) {
    let report = |result: Result<(), launcher::LaunchError>| {
        if let Err(error) = result {
            eprintln!("docklume: {error}");
        }
    };
    match outside {
        Outside::Open(id) => report(launcher::open(&id)),
        Outside::OpenStart => launcher::open_start_menu(),
        Outside::Activate(windows) => launcher::activate(&windows),
        Outside::Minimize(windows) => launcher::minimize(&windows),
        Outside::Reveal(path) => report(launcher::reveal(&path)),
        Outside::OpenWith(app, files) => report(launcher::open_with(&app, &files)),
        Outside::Transfer {
            folder,
            files: paths,
            copy,
        } => files::transfer(main_window(), &paths, &folder, copy),
        Outside::QuitDock => request_quit(),
        Outside::OpenAsAdmin(id) => report(launcher::open_as_admin(&id)),
        Outside::ShowDesktop => launcher::show_desktop(),
        Outside::Tray(action, light) => {
            // The dock's own panels come first; Windows' hidden-icons flyout
            // is the one native panel left.
            match action {
                TrayAction::Network {
                    wireless,
                    anchor,
                    side,
                } => {
                    close_native_panel();
                    if !crate::macpanel::toggle(crate::macpanel::Kind::Network, anchor, side, light) {
                        crate::panel_close::watch(light);
                        launcher::open_network(wireless);
                    }
                }
                TrayAction::Volume { anchor, side } => {
                    close_native_panel();
                    if !crate::macpanel::toggle(crate::macpanel::Kind::Sound, anchor, side, light) {
                        crate::panel_close::watch(light);
                        launcher::open_sound();
                    }
                }
                TrayAction::Quick { anchor, side } => {
                    close_native_panel();
                    if !crate::macpanel::toggle(crate::macpanel::Kind::Quick, anchor, side, light) {
                        crate::panel_close::watch(light);
                        launcher::open_quick_settings();
                    }
                }
                TrayAction::Notifications { anchor, side } => {
                    close_native_panel();
                    if !crate::macpanel::toggle(crate::macpanel::Kind::Notifications, anchor, side, light) {
                        let _ = launcher::open("ms-actioncenter:");
                    }
                }
                TrayAction::Overflow { anchor, side } => {
                    if crate::macpanel::is_open() {
                        crate::macpanel::close();
                    }
                    // A panel that is open closes, as on the taskbar.
                    crate::panel_close::watch(light);
                    launcher::open_hidden_icons(anchor, side);
                }
            }
        }
        Outside::UnpinFromTaskbar(id) => {
            // The shell command may load extensions: keep it off the UI thread.
            thread::spawn(move || {
                // SAFETY: COM for this short-lived thread only.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let _ = unpin_from_taskbar(&id);
            });
        }
        Outside::OpenSettings => {
            // The settings app is installed next to the dock.
            let settings = env::current_exe()
                .ok()
                .map(|exe| exe.with_file_name("docklume-settings.exe"));
            match settings {
                Some(path) if path.exists() => report(launcher::open(&path.to_string_lossy())),
                _ => eprintln!("docklume: no se encontró docklume-settings.exe junto al dock"),
            }
        }
        Outside::Menu(request) => {
            crate::previews::dismiss();
            let owner = HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _);
            let chosen = menu::show(owner, &request.items, request.anchor, request.dark, menu_icon);
            if let Some(command) = chosen {
                with_app_then("orden del menú", |app| {
                    app.on_command(request.target, command)
                });
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => with_app("movimiento del ratón", App::on_mouse_move),
        WM_MOUSELEAVE => with_app("salida del ratón", App::on_mouse_leave),
        WM_LBUTTONDOWN => with_app("pulsación", App::on_press),
        WM_LBUTTONUP => with_app_then("clic", App::on_release),
        WM_MBUTTONUP => with_app_then("clic central", App::on_middle_click),
        WM_MOUSEWHEEL => {
            // The high word of wParam is the wheel delta, a signed 16-bit value.
            let delta = i32::from((w.0 >> 16) as u16 as i16);
            with_app("rueda", |app| app.on_wheel(delta));
        }
        PREVIEWS_CHANGED => with_app("vistas previas", App::render),
        crate::notecenter::CHANGED => {
            with_app("notificaciones", |app| {
                // Also when only which icons glow changed: `refresh` does
                // nothing when the dock is already as it should be.
                app.read_tray();
                app.refresh()
            });
            crate::macpanel::notes_changed();
        }
        _ if ISLAND_SIZE.get() == Some(&msg) => {
            with_app("tamaño de la isla", |app| {
                app.save_from_island(|disk| disk.island_scale = w.0 as u32)
            });
        }
        _ if ISLAND_OPTION.get() == Some(&msg) => {
            // The numbers of `SharedOption` in the island.
            let on = l.0 != 0;
            with_app("opción de la isla", |app| {
                app.save_from_island(|disk| match w.0 {
                    1 => disk.island_expand_hover = on,
                    2 => disk.island_performance = on,
                    _ => {}
                })
            });
        }
        _ if NOTE_OPEN.get() == Some(&msg) => {
            // A click on the island's banner: open the app, or else the list.
            if !crate::notecenter::open(w.0 as u32) {
                with_app_then("notificación", App::open_notifications);
            }
        }
        TRAY_NETWORK | TRAY_VOLUME => {
            with_app("bandeja del sistema", |app| {
                app.read_tray();
                app.refresh()
            });
            if msg == TRAY_NETWORK {
                crate::macpanel::network_changed();
            } else {
                crate::macpanel::audio_changed();
            }
            crate::macpanel::quick_changed();
        }
        WM_CAPTURECHANGED => {
            // SAFETY: Posting a message to our own window.
            unsafe {
                let _ = PostMessageW(Some(hwnd), DRAG_CANCELLED, WPARAM(0), LPARAM(0));
            }
        }
        DRAG_CANCELLED => with_app("arrastre", App::cancel_drag),
        DROP_RUN => with_app_then("soltar archivos", |app| Ok(app.pending_drop.take())),
        WM_RBUTTONUP => with_app_then("menú", App::on_right_click),
        // The dock's own reservation also causes this, so it only re-checks a
        // reservation still waiting for the edge (which changes nothing once
        // it is granted), never recomposes.
        WM_SETTINGCHANGE if w.0 == SPI_SETWORKAREA => with_app("work area", |app| {
            app.recheck_space();
            // The bar follows the real work area.
            app.place_windows()
        }),
        WM_TIMER if w.0 == APPBAR_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("space reservation", |app| {
                app.reserve_space();
                Ok(())
            });
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
            // Docklume: the taskbar height can change live (TaskbarSize on
            // 26H2), which moves the work area. A bottom Side Dock follows it.
            if crate::side_mode() {
                with_app("taskbar height", |app| {
                    app.recheck_space();
                    app.place_windows()
                });
            }
            if msg == WM_DISPLAYCHANGE || msg == WM_DPICHANGED {
                crate::deskclock::replace();
                with_app("display change", |app| {
                    app.recheck_shell();
                    Ok(())
                });
            }
            // SAFETY: `hwnd` is our window; scheduling the same timer resets it.
            unsafe { SetTimer(Some(hwnd), REFRESH_TIMER, REFRESH_DELAY_MS, None) };
        }
        WM_TIMER if w.0 == TRAY_TIMER => with_app("bandeja del sistema", |app| {
            if app.read_tray() {
                app.refresh()?;
            }
            Ok(())
        }),
        WM_POWERBROADCAST if w.0 == PBT_APMPOWERSTATUSCHANGE => {
            // The charger shows in the tray at once.
            with_app("batería", |app| {
                app.read_tray();
                Ok(())
            });
            // SAFETY: `hwnd` is our window; scheduling the same timer resets it.
            unsafe { SetTimer(Some(hwnd), REFRESH_TIMER, REFRESH_DELAY_MS, None) };
        }
        PINS_CHANGED => {
            with_app("apps fijadas", |app| {
                if let Some(watch) = &mut app.pin_watch {
                    watch.arm();
                }
                Ok(())
            });
            // SAFETY: `hwnd` is our window; scheduling the same timer resets it.
            unsafe { SetTimer(Some(hwnd), PINS_TIMER, PINS_DELAY_MS, None) };
        }
        WM_TIMER if w.0 == PINS_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("apps fijadas", App::sync_taskbar_pins);
            // A newly pinned app gets its custom taskbar icon too.
            with_app("taskbar icons", |app| {
                crate::taskbar_icons::configure(&app.config);
                Ok(())
            });
        }
        WM_TIMER if w.0 == CHECK_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("shell check", App::check_shell);
        }
        WM_TIMER if w.0 == HIDE_TIMER => {
            // SAFETY: Same as above.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("ocultación", App::hide_if_unused);
        }
        WM_TIMER if w.0 == TRIM_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("recorte de memoria", |app| {
                app.trim_if_idle();
                Ok(())
            });
        }
        WM_TIMER if w.0 == CLOSE_SHOT_TIMER || w.0 == CLOSE_SHOT_SOON_TIMER => {
            if w.0 == CLOSE_SHOT_SOON_TIMER {
                // SAFETY: `hwnd` is this live window on its owning UI thread.
                unsafe {
                    let _ = KillTimer(Some(hwnd), w.0);
                }
            }
            with_app("copia de la ventana", |app| {
                app.take_close_shot();
                Ok(())
            });
        }
        WM_TIMER if w.0 == PARK_TIMER || w.0 == PARK_SAFETY_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("apertura", |app| {
                if w.0 == PARK_TIMER {
                    app.fly_parked();
                } else {
                    app.unpark();
                }
                Ok(())
            });
        }
        WM_TIMER if w.0 == SIDE_TIMER => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            with_app("dock lateral", App::update_side_visibility);
        }
        WM_TIMER if [REFRESH_TIMER, SYNC_TIMER, TASKBAR_TIMER].contains(&w.0) => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), w.0);
            }
            match w.0 {
                REFRESH_TIMER => with_app("recomposición del dock", App::refresh),
                SYNC_TIMER => with_app("lectura de ventanas", App::sync),
                _ => with_app("ocultar la barra de Windows", App::retake_taskbar),
            }
        }
        APPBAR_CALLBACK => with_app("aviso de AppBar", |app| app.on_appbar_notice(w.0)),
        // Once the taskbar is set to auto-hide, the dock strip moves to the
        // screen edge, so reserve and reposition it again.
        TASKBAR_TAKEN => with_app("reserva de espacio", |app| {
            app.stage = None;
            app.refresh()
        }),
        WM_POWERBROADCAST if w.0 == PBT_APMRESUMEAUTOMATIC => {
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe { SetTimer(Some(hwnd), TASKBAR_TIMER, TASKBAR_DELAY_MS, None) };
        }
        _ if CONFIG_CHANGED.get() == Some(&msg) => with_app("ajustes", App::reload_config),
        _ if TASKBAR_CREATED.get() == Some(&msg) => {
            with_app("taskbar", |app| {
                app.configure_extras();
                Ok(())
            });
            // SAFETY: `hwnd` is this live window on its owning UI thread.
            unsafe { SetTimer(Some(hwnd), TASKBAR_TIMER, TASKBAR_DELAY_MS, None) };
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if SHELL_HOOK.get() == Some(&msg) => match w.0 {
            // Changing the foreground window does not change the app list; it
            // can only enter or exit full-screen mode.
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => {
                with_app("ventana activa", App::update_fullscreen);
            }
            // Terminals and browsers retitle their windows many times a minute.
            // The dock shows no titles, so only a window it does not list yet
            // (an app that declares its identity late) needs a new look.
            HSHELL_REDRAW if is_tracked(l.0) => {}
            code => {
                if code == HSHELL_FLASH {
                    with_app("aviso de atención", |app| {
                        app.on_attention(l.0);
                        Ok(())
                    });
                }
                // SAFETY: `hwnd` is this live window on its owning UI thread.
                unsafe { SetTimer(Some(hwnd), SYNC_TIMER, SYNC_DELAY_MS, None) };
            }
        },
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

/// Physical pixels reserved along the dock's edge: the gap below the dock and
/// the dock itself, so maximized windows end exactly at the dock's top. (0.2.2
/// added the gap a second time above the dock, which left a band of desktop
/// between maximized windows and the dock.) Both inputs are already whole
/// physical pixels at the monitor's scale, so the reservation matches the
/// drawn dock at every scale. A hidden dock reserves nothing.
fn reserved_strip(dock_height: f32, edge_gap: f32, auto_hide: bool) -> i32 {
    if auto_hide {
        0
    } else {
        (dock_height.round() + edge_gap.round()) as i32
    }
}

/// Class name of a window, empty if it has none or is gone.
fn class_of(hwnd: isize) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: Writes at most the buffer's length into it.
    let length = unsafe { GetClassNameW(HWND(hwnd as *mut _), &mut buffer) };
    String::from_utf16_lossy(&buffer[..usize::try_from(length).unwrap_or(0)])
}

/// `true` while the desktop is what the user sees: the desktop or the shell
/// is in front, or no app window is open (not minimized) on the screen.
fn desktop_in_front(front: isize, windows: &[TrackedWindow], screen: Option<RECT>) -> bool {
    let class = class_of(front);
    if matches!(class.as_str(), "Progman" | "WorkerW") || front == 0 {
        return true;
    }
    let open = windows.iter().any(|window| {
        !window.minimized
            && screen.is_none_or(|screen| {
                let mut rect = RECT::default();
                // SAFETY: Reads the rectangle of a window into a local.
                unsafe { GetWindowRect(HWND(window.hwnd as *mut _), &mut rect) }.is_ok()
                    && rect.left < screen.right
                    && rect.right > screen.left
                    && rect.top < screen.bottom
                    && rect.bottom > screen.top
            })
    });
    if !open {
        return true;
    }
    // An app window open on the screen and something other than the
    // desktop in front: the user is working.
    false
}

/// `true` if the dock already lists the window `hwnd`.
fn is_tracked(hwnd: isize) -> bool {
    APP.with(|cell| {
        cell.try_borrow().is_ok_and(|app| {
            app.as_ref()
                .is_some_and(|app| app.windows.iter().any(|window| window.hwnd == hwnd))
        })
    })
}

/// Tick of the last keyboard or mouse input, to skip copying a window
/// nobody has touched.
fn last_input() -> u32 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: The structure has its size set and lives for the call.
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        info.dwTime
    } else {
        0
    }
}

fn is_animating() -> bool {
    APP.with_borrow(|app| app.as_ref().is_some_and(App::is_animating))
}

/// Main loop. Sleeps while idle (0% CPU) and advances one frame per display
/// refresh while an animation is running.
///
/// Outside animations, the thread uses EcoQoS because remaining work (window
/// tracking and recomposition) is not time-sensitive.
fn message_loop() {
    let mut msg = MSG::default();
    let mut was_animating = None;
    unsafe {
        loop {
            let animating = is_animating();
            if was_animating != Some(animating) {
                power::set_thread_efficiency(!animating);
                if was_animating == Some(true) {
                    with_app("recorte de memoria", |app| {
                        app.schedule_trim();
                        Ok(())
                    });
                }
                was_animating = Some(animating);
            }
            if animating {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    DispatchMessageW(&msg);
                }
                with_app_then("animación", App::tick);
                // Wait for the next refresh to pace animation without timers.
                // It returns at once with an error while there is no display.
                if DwmFlush().is_err() {
                    thread::sleep(std::time::Duration::from_millis(8));
                }
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    return;
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

/// The drawing devices. Right after sign-in, or while the display driver
/// starts, Windows may refuse them for a few seconds.
fn start_graphics() -> Result<Gfx> {
    const TRIES: u32 = 20;
    for _ in 1..TRIES {
        match Gfx::new() {
            Ok(gfx) => return Ok(gfx),
            Err(error) => eprintln!("docklume: graphics: {error:#}"),
        }
        thread::sleep(std::time::Duration::from_millis(250));
    }
    Gfx::new()
}

pub fn run() -> Result<()> {
    let gfx = start_graphics()?;
    // SAFETY: The thread is already a single-threaded COM apartment (see
    // `main`); OLE adds drag and drop on top of it and is released at the end.
    unsafe { OleInitialize(None)? };

    let dock_enabled = unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = own_class();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });

        let base = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let create = |extra: WINDOW_EX_STYLE| {
            CreateWindowExW(
                base | extra,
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
        };
        let visual = create(WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
        let input = create(WINDOW_EX_STYLE::default())?;

        // Without this, the system backdrop brush appears black. Windows 10
        // does not know the attribute; the dock then draws solid glass
        // (`system::transparency_enabled`), so the error is not fatal.
        let enable = BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            visual,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const enable).cast(),
            size_of::<BOOL>() as u32,
        );

        let target = gfx
            .compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(visual, true)?;

        docklume_config::migrate_legacy_folder();
        let config = load_config();
        strings::set_language(config.language);
        let roster = roster_from(&config);
        let auto_hide = config.auto_hide;
        let mut app = App {
            visual,
            input,
            gfx,
            target,
            appbar: if crate::preview_mode() || !config.dock_enabled {
                None
            } else {
                AppBar::register(visual, APPBAR_CALLBACK)
            },
            backbar: if crate::preview_mode() || crate::side_mode() {
                None
            } else {
                crate::backbar::BackBar::new()
            },
            taskbar_bar: if crate::preview_mode() || crate::side_mode() {
                None
            } else {
                crate::backbar::BackBar::new()
            },
            fullscreen: false,
            roster,
            tracker: WindowTracker::default(),
            windows: Vec::new(),
            last_rects: HashMap::new(),
            close_shots: Arc::new(Mutex::new(Vec::new())),
            shooting: Arc::new(AtomicBool::new(false)),
            shot_of: None,
            shot_timer: false,
            launches: Vec::new(),
            parked: None,
            entries: Vec::new(),
            icons: IconCache::default(),
            pin_watch: docklume_shell::pins::watch(visual.0 as isize, PINS_CHANGED),
            assets: HashMap::new(),
            assets_for: (0.0, false, 0),
            ink_light: false,
            remove_label: None,
            config,
            slide: Spring::at(if auto_hide { 1.0 } else { 0.0 }, SLIDE_OMEGA),
            press: None,
            drag: None,
            incoming: Vec::new(),
            pending_drop: None,
            bounces: HashMap::new(),
            minimized: Vec::new(),
            thumbnails: Thumbnails::new(visual),
            flights: Vec::new(),
            snapshots: Vec::new(),
            menubar: None,
            names: HashMap::new(),
            calmed: Vec::new(),
            started: false,
            stage: None,
            hovering: false,
            hovered: None,
            cursor: 0.0,
            amount: Spring::at(0.0, HOVER_OMEGA),
            last_frame: Instant::now(),
            born: Instant::now(),
            checks: 0,
            side_hidden: false,
            fade: Spring::at(1.0, FADE_OMEGA),
            tray: tray::State::default(),
            tray_label_off: None,
            preview_for: None,
            network_watch: None,
            audio_watch: None,
        };
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let _ = NOTE_OPEN.set(RegisterWindowMessageW(w!("Docklume.NotificationOpen")));
        let _ = ISLAND_SIZE.set(RegisterWindowMessageW(w!("Docklume.IslandSize")));
        let _ = ISLAND_OPTION.set(RegisterWindowMessageW(w!("Docklume.IslandOption")));
        let _ = CONFIG_CHANGED.set(RegisterWindowMessageW(
            docklume_shell::dock_link::CONFIG_CHANGED,
        ));
        MAIN_WINDOW.store(visual.0 as isize, Ordering::Relaxed);
        // The dock inherits the "ignore Ctrl+C" attribute from its parent
        // (some tools enable it), so clear it to ensure Ctrl+C is handled.
        let _ = SetConsoleCtrlHandler(None, false);
        let _ = SetConsoleCtrlHandler(Some(on_console_ctrl), true);

        // Apps uninstalled while Docklume was closed leave the dock (and the
        // side dock, which runs this same start-up).
        if app.prune_missing_pins() {
            save_settings(&app.roster, &app.config);
        }
        // Pins and unpins made on the Windows taskbar while Docklume was closed.
        if let Err(error) = app.sync_taskbar_pins() {
            eprintln!("docklume: apps fijadas de la barra de Windows: {error:#}");
        }
        app.configure_tray();
        app.sync()?;
        // `sync` recomposes only when the list changes; run it unconditionally at startup.
        if app.stage.is_none() {
            app.refresh()?;
        }
        // After the dock: creating the bar and reserving its strip take
        // 60-130 ms, which the dock no longer waits for.
        app.apply_menu_bar_setting();
        crate::side_dock::configure(&app.config);
        crate::taskbar_size::apply(app.config.windows_taskbar.height);
        // Otherwise the bar shows no app name until the user switches windows.
        if let Err(error) = app.update_menu_bar_app() {
            eprintln!("docklume: barra superior: {error:#}");
        }

        // The shell notifies this window when a window is created, closed,
        // activated, or requests attention.
        let _ = SHELL_HOOK.set(RegisterWindowMessageW(w!("SHELLHOOK")));
        RegisterShellHookWindow(input).ok()?;
        // Delivered through this thread's message loop; no code runs in other processes.
        let minimize_hook = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        MINIMIZE_HOOK.store(minimize_hook.0 as isize, Ordering::Relaxed);
        // Switching virtual desktops hides (cloaks) the windows of the one
        // left and shows those of the one entered, and no shell hook says so.
        let cloak_hook = SetWinEventHook(
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        CLOAK_HOOK.store(cloak_hook.0 as isize, Ordering::Relaxed);
        if crate::side_mode() {
            // Delivered only when the window in front changes; idle otherwise.
            let foreground_hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            FOREGROUND_HOOK.store(foreground_hook.0 as isize, Ordering::Relaxed);
        }
        let target: IDropTarget = DropTarget.into();
        RegisterDragDrop(input, &target)?;
        DROP_WINDOW.store(input.0 as isize, Ordering::Relaxed);

        app.recheck_shell();
        let dock_enabled = app.config.dock_enabled;
        APP.set(Some(app));
        dock_enabled
    };

    // Hiding the taskbar is a synchronous Explorer call that takes 50–500 ms
    // depending on load. Run it off the UI thread after the dock is visible.
    let visual_window = MAIN_WINDOW.load(Ordering::Relaxed);
    let taking_over = thread::spawn(move || {
        if !crate::preview_mode() {
            if dock_enabled {
                taskbar::take_over();
            } else {
                // Left over if the last run ended without giving it back.
                taskbar::give_back();
            }
        }
        // SAFETY: Only a message is sent; if the window no longer exists, the call has no effect.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(visual_window as *mut _)),
                TASKBAR_TAKEN,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });

    message_loop();
    // SAFETY: The drop target was registered on this window in this thread.
    unsafe {
        let _ = RevokeDragDrop(HWND(DROP_WINDOW.load(Ordering::Relaxed) as *mut _));
        for hook in [&MINIMIZE_HOOK, &CLOAK_HOOK, &FOREGROUND_HOOK] {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook.load(Ordering::Relaxed) as *mut _));
        }
    }
    APP.with_borrow_mut(|app| {
        if let Some(app) = app {
            app.unpark();
            app.restore_transitions();
        }
    });
    APP.set(None);
    // SAFETY: Balances `OleInitialize` above, on the same thread.
    unsafe { OleUninitialize() };
    // Wait for taskbar takeover to finish before restoring it.
    let _ = taking_over.join();
    Ok(())
}

#[cfg(test)]
mod reservation_tests {
    use super::reserved_strip;

    #[test]
    fn strip_should_end_at_the_dock_top_at_every_scale() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            for gap in [0.0_f32, 4.0, 8.0] {
                let px = |logical: f32| (logical * scale).round();
                let (height, edge_gap) = (px(64.0), px(gap));
                // The dock's top, measured from the screen's bottom edge.
                let dock_top = edge_gap + height;
                assert_eq!(reserved_strip(height, edge_gap, false) as f32, dock_top);
            }
        }
        assert_eq!(reserved_strip(80.0, 8.0, true), 0);
    }
}
