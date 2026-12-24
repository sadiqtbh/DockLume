//! The network, sound, notifications and Quick Settings panels of the tray, drawn by the
//! dock itself: frosted glass, rounded corners, a soft shadow, pill switches,
//! tiles, rounded sliders, and a short scale and fade from the icon that
//! opened them.
//!
//! A panel is one layered window of this thread, drawn with Direct2D into a
//! memory bitmap. Nothing exists, runs or listens until a tray click opens a
//! panel; when it closes, the timer and the keyboard and mouse hooks go.
//! Anything that can block (Wi-Fi scans, radios, device changes) runs on a
//! short-lived worker thread that posts the result back.

use std::{
    ffi::c_void,
    ptr,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use std::cell::RefCell;

use docklume_shell::{audio, launcher, status};

use crate::bt;
use windows::{
    Devices::Radios::RadioKind,
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                D2D1_BITMAP_PROPERTIES, ID2D1Bitmap,
                D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FEATURE_LEVEL_DEFAULT,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
                D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
                ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT,
                DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                DWRITE_WORD_WRAPPING_WRAP,
                IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
            },
            Dwm::{DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
                CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn, DIB_RGB_COLORS, DeleteDC,
                DeleteObject, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
                MonitorFromPoint, ReleaseDC, SelectObject,
            },
        },
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{
                ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DefWindowProcW, HHOOK, HTCLIENT, HWND_TOPMOST,
                IDC_ARROW, KBDLLHOOKSTRUCT, KillTimer, LoadCursorW, MSLLHOOKSTRUCT, PostMessageW,
                RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer,
                SetWindowPos, SetWindowsHookExW, ShowWindow, ULW_ALPHA, UnhookWindowsHookEx,
                UpdateLayeredWindow, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST,
                WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{BOOL, PCWSTR, w},
};
use windows_numerics::{Matrix3x2, Vector2};

use crate::{
    net::{self, Radios, WifiNet},
    notecenter, quick, strings,
    trayart::{self, Art},
};

/* ------------------------------------------------------------------ model */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Network,
    Sound,
    Quick,
    Notifications,
    /// The Bluetooth panel: the radio and the paired devices, each with
    /// Connect / Disconnect where Windows allows it.
    Bluetooth,
}

/// The sliders a panel can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slide {
    Volume,
    Brightness,
}

/// The tiles of the Quick Settings panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    /// No Wi-Fi adapter: the wired connection, which opens the network panel.
    Wired,
    Bluetooth,
    Airplane,
    Focus,
    Night,
    Saver,
}

/// A tile's picture: one of Docklume's drawings or an icon-font glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Icon {
    Art(Art),
    Glyph(&'static str),
}

/// Where a panel opens from: the middle of the icon's edge that faces the
/// screen's centre, and the side of the icon the panel goes on.
pub use launcher::FlyoutSide as Side;

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Wifi,
    Bluetooth,
    Airplane,
    Connect(usize),
    Settings(&'static str),
    Slider(Slide),
    Device(usize),
    /// A tile's icon: switches it.
    Tile(Tile),
    /// A tile's label: its details (the network list, a settings page).
    Detail(Tile),
    /// A notification: opens its app. Its corner button dismisses it.
    Note(u32),
    Dismiss(u32),
    ClearAll,
    /// Connects or disconnects the Bluetooth device at this index.
    BtDevice(usize),
}

#[derive(Clone, Debug)]
enum What {
    Title(&'static str),
    Section(&'static str),
    Switch {
        glyph: &'static str,
        label: &'static str,
        sub: String,
        on: bool,
    },
    Net(WifiNet),
    Info(&'static str, String),
    Device { name: String, current: bool },
    Link(&'static str),
    Sep,
    Note(String),
    Slide(Slide),
    Tile {
        icon: Icon,
        label: &'static str,
        sub: String,
        /// `None` for tiles that only open a settings page.
        on: Option<bool>,
    },
    /// A small text button at the right of the title ("Clear all").
    TitleButton(&'static str),
    /// The app a group of notifications comes from.
    NoteApp {
        app: String,
        icon: Option<std::sync::Arc<notecenter::Icon>>,
    },
    /// One notification card; `lines` is how many lines its text takes.
    NoteCard {
        title: String,
        body: String,
        time: String,
        lines: u8,
    },
    /// Wrapped text over several lines.
    Para(String),
    /// A paired Bluetooth device: its state and, when the panel can change
    /// it, a Connect / Disconnect button.
    BtDevice {
        name: String,
        connected: bool,
        can_switch: bool,
        busy: bool,
        low_energy: bool,
    },
}

#[derive(Clone, Debug)]
struct Item {
    y: f32,
    h: f32,
    /// Left and right edge in dips; full-width rows use the padding.
    x0: f32,
    x1: f32,
    act: Option<Act>,
    what: What,
}

#[derive(Clone, Default)]
struct Data {
    net_loaded: bool,
    wifi: Option<Vec<WifiNet>>,
    radios: Radios,
    ethernet: bool,
    snd_loaded: bool,
    outputs: Vec<audio::Output>,
    volume: f32,
    muted: bool,
    quick_loaded: bool,
    brightness: Option<f32>,
    focus: Option<bool>,
    night: Option<bool>,
    battery: Option<quick::Battery>,
    bt_loaded: bool,
    bt_devices: Vec<bt::BtDevice>,
    /// The device a Connect / Disconnect is on its way for.
    bt_busy: Option<u64>,
}

static DATA: Mutex<Data> = Mutex::new(Data {
    net_loaded: false,
    wifi: None,
    radios: Radios {
        wifi: None,
        bluetooth: None,
        airplane: false,
    },
    ethernet: false,
    snd_loaded: false,
    outputs: Vec::new(),
    volume: 0.0,
    muted: false,
    quick_loaded: false,
    brightness: None,
    focus: None,
    night: None,
    battery: None,
    bt_loaded: false,
    bt_devices: Vec::new(),
    bt_busy: None,
});

fn data() -> Data {
    DATA.lock().map(|data| data.clone()).unwrap_or_default()
}

fn with_data(change: impl FnOnce(&mut Data)) {
    if let Ok(mut data) = DATA.lock() {
        change(&mut data);
    }
}

fn t(en: &'static str, es: &'static str) -> &'static str {
    if strings::spanish() { es } else { en }
}

/* ----------------------------------------------------------------- layout */

/// Sizes in device-independent pixels.
const WIDTH: f32 = 304.0;
/// The notification list is wider, to read the messages.
const NOTE_WIDTH: f32 = 360.0;
/// The tallest the notification list gets before it scrolls.
const NOTE_MAX_HEIGHT: f32 = 620.0;
/// Where the scrolling part of the notification list starts.
const NOTE_TOP: f32 = PAD + ROW_TITLE;
const ROW_NOTE_APP: f32 = 30.0;
const NOTE_GAP: f32 = 6.0;
const NOTE_LINE: f32 = 16.0;
/// Characters of body text that fit on one line of a card, about.
const NOTE_LINE_CHARS: usize = 50;
const SCROLL_STEP: f32 = 56.0;

fn width(kind: Kind) -> f32 {
    if kind == Kind::Notifications { NOTE_WIDTH } else { WIDTH }
}
const PAD: f32 = 12.0;
/// Room around the panel for its shadow.
const MARGIN: f32 = 28.0;
const RADIUS: f32 = 14.0;
const GAP: f32 = 10.0;
const ROW_SWITCH: f32 = 46.0;
const ROW_NET: f32 = 34.0;
const ROW_DEVICE: f32 = 34.0;
const ROW_LINK: f32 = 34.0;
const ROW_SLIDER: f32 = 54.0;
const ROW_TITLE: f32 = 32.0;
const ROW_SECTION: f32 = 26.0;
const ROW_SEP: f32 = 11.0;
const ROW_NOTE: f32 = 30.0;
const ROW_TILE: f32 = 58.0;
const TILE_GAP: f32 = 8.0;
/// The share of a tile, from its left edge, that switches it; the rest opens
/// its details.
const TILE_ICON_ZONE: f32 = 46.0;
const NETWORKS_SHOWN: usize = 8;
const OPEN_MS: u64 = 180;
const CLOSE_MS: u64 = 140;
const FRAME_MS: u32 = 15;
const SCALE_FROM: f32 = 0.94;

const GLYPH_WIFI: &str = "\u{E701}";
const GLYPH_BLUETOOTH: &str = "\u{E702}";
const GLYPH_AIRPLANE: &str = "\u{E709}";
const GLYPH_VOLUME: &str = "\u{E767}";
const GLYPH_MUTE: &str = "\u{E74F}";
const GLYPH_CHECK: &str = "\u{E73E}";
const GLYPH_LOCK: &str = "\u{E72E}";
const GLYPH_ETHERNET: &str = "\u{E701}";
const GLYPH_BRIGHTNESS: &str = "\u{E706}";
const GLYPH_FOCUS: &str = "\u{E708}";
const GLYPH_NIGHT: &str = "\u{F08C}";
const GLYPH_SAVER: &str = "\u{EBA6}";
const GLYPH_BATTERY: &str = "\u{E83F}";
const GLYPH_CHARGING: &str = "\u{EA93}";

fn layout(kind: Kind, data: &Data) -> (Vec<Item>, f32) {
    let mut items: Vec<Item> = Vec::new();
    let mut y = PAD;
    let panel_width = width(kind);
    macro_rules! push {
        ($h:expr, $act:expr, $what:expr $(,)?) => {{
            let h: f32 = $h;
            items.push(Item {
                y,
                h,
                x0: PAD,
                x1: panel_width - PAD,
                act: $act,
                what: $what,
            });
            y += h;
        }};
    }
    match kind {
        Kind::Network => {
            push!(ROW_TITLE, None, What::Title(t("Network", "Red")));
            if !data.net_loaded {
                push!(ROW_NOTE, None, What::Note(t("Loading…", "Cargando…").into()));
            } else {
                let connected = data
                    .wifi
                    .as_ref()
                    .and_then(|nets| nets.iter().find(|net| net.connected))
                    .map(|net| net.ssid.clone());
                match (data.radios.wifi, &data.wifi) {
                    (Some(on), _) => {
                        let sub = if !on {
                            t("Off", "Desactivado").into()
                        } else {
                            connected
                                .clone()
                                .unwrap_or_else(|| t("Not connected", "Sin conexión").into())
                        };
                        push!(
                            ROW_SWITCH,
                            Some(Act::Wifi),
                            What::Switch {
                                glyph: GLYPH_WIFI,
                                label: "Wi-Fi",
                                sub,
                                on,
                            },
                        );
                        if on {
                            push!(ROW_SECTION, None, What::Section(t("Networks", "Redes")));
                            match &data.wifi {
                                Some(nets) if !nets.is_empty() => {
                                    for (index, net) in nets.iter().take(NETWORKS_SHOWN).enumerate() {
                                        push!(ROW_NET, Some(Act::Connect(index)), What::Net(net.clone()));
                                    }
                                }
                                _ => push!(
                                    ROW_NOTE,
                                    None,
                                    What::Note(t("Looking for networks…", "Buscando redes…").into()),
                                ),
                            }
                        }
                    }
                    (None, Some(_)) => {}
                    (None, None) => {}
                }
                if data.ethernet {
                    push!(ROW_SEP, None, What::Sep);
                    push!(
                        ROW_NET,
                        None,
                        What::Info(GLYPH_ETHERNET, t("Ethernet · Connected", "Ethernet · Conectado").into()),
                    );
                } else if data.radios.wifi.is_none() && data.wifi.is_none() {
                    push!(
                        ROW_NET,
                        None,
                        What::Info(GLYPH_ETHERNET, t("No connection", "Sin conexión").into()),
                    );
                }
                push!(ROW_SEP, None, What::Sep);
                if let Some(on) = data.radios.bluetooth {
                    push!(
                        ROW_SWITCH,
                        Some(Act::Bluetooth),
                        What::Switch {
                            glyph: GLYPH_BLUETOOTH,
                            label: "Bluetooth",
                            sub: if on { t("On", "Activado").into() } else { t("Off", "Desactivado").into() },
                            on,
                        },
                    );
                }
                let airplane = data.radios.airplane;
                push!(
                    ROW_SWITCH,
                    Some(Act::Airplane),
                    What::Switch {
                        glyph: GLYPH_AIRPLANE,
                        label: t("Airplane Mode", "Modo avión"),
                        sub: if airplane { t("On", "Activado").into() } else { t("Off", "Desactivado").into() },
                        on: airplane,
                    },
                );
            }
            push!(ROW_SEP, None, What::Sep);
            push!(
                ROW_LINK,
                Some(Act::Settings("ms-settings:network")),
                What::Link(t("Network Settings…", "Ajustes de red…")),
            );
        }
        Kind::Sound => {
            push!(ROW_TITLE, None, What::Title(t("Sound", "Sonido")));
            push!(ROW_SLIDER, Some(Act::Slider(Slide::Volume)), What::Slide(Slide::Volume));
            push!(ROW_SEP, None, What::Sep);
            push!(ROW_SECTION, None, What::Section(t("Output", "Salida")));
            if !data.snd_loaded {
                push!(ROW_NOTE, None, What::Note(t("Loading…", "Cargando…").into()));
            } else if data.outputs.is_empty() {
                push!(ROW_NOTE, None, What::Note(t("No audio output", "Sin salida de audio").into()));
            } else {
                for (index, output) in data.outputs.iter().enumerate() {
                    push!(
                        ROW_DEVICE,
                        Some(Act::Device(index)),
                        What::Device {
                            name: output.name.clone(),
                            current: output.current,
                        },
                    );
                }
            }
            push!(ROW_SEP, None, What::Sep);
            push!(
                ROW_LINK,
                Some(Act::Settings("ms-settings:sound")),
                What::Link(t("Sound Settings…", "Ajustes de sonido…")),
            );
        }
        Kind::Notifications => {
            push!(ROW_TITLE, None, What::Title(t("Notifications", "Notificaciones")));
            let notes = notecenter::notes();
            if !notes.is_empty() {
                // "Clear all" sits left of the close dot, in the title row.
                items.push(Item {
                    y: PAD,
                    h: ROW_TITLE,
                    x0: panel_width - PAD - 30.0 - 74.0,
                    x1: panel_width - PAD - 30.0,
                    act: Some(Act::ClearAll),
                    what: What::TitleButton(t("Clear all", "Borrar todo")),
                });
            }
            match notecenter::access() {
                notecenter::Access::Denied | notecenter::Access::Unavailable if notes.is_empty() => {
                    push!(
                        66.0,
                        None,
                        What::Para(
                            t(
                                "Docklume needs notification access to show your recent notifications here and on the Dynamic Island. Turn on “Notification access” for apps in Windows Settings.",
                                "Docklume necesita acceso a las notificaciones para mostrarlas aquí y en la Dynamic Island. Activa el acceso a notificaciones en Configuración de Windows.",
                            )
                            .into(),
                        ),
                    );
                    push!(
                        ROW_LINK,
                        Some(Act::Settings("ms-settings:privacy-notifications")),
                        What::Link(t("Open notification access settings…", "Abrir el acceso a notificaciones…")),
                    );
                }
                notecenter::Access::Unknown if notes.is_empty() => {
                    push!(ROW_NOTE, None, What::Note(t("Loading…", "Cargando…").into()));
                }
                _ if notes.is_empty() => {
                    push!(52.0, None, What::Note(t("No new notifications", "No hay notificaciones nuevas").into()));
                }
                _ => {
                    // Grouped by app, the app with the newest notification first.
                    let mut order: Vec<String> = Vec::new();
                    for note in &notes {
                        if !order.contains(&note.app) {
                            order.push(note.app.clone());
                        }
                    }
                    for app in order {
                        let group: Vec<&notecenter::Note> = notes.iter().filter(|note| note.app == app).collect();
                        push!(
                            ROW_NOTE_APP,
                            None,
                            What::NoteApp {
                                app: app.clone(),
                                icon: group.iter().find_map(|note| note.icon.clone()),
                            },
                        );
                        for note in group {
                            let chars = note.body.chars().count();
                            let lines: u8 = match chars {
                                0 => 0,
                                c if c <= NOTE_LINE_CHARS => 1,
                                _ => 2,
                            };
                            let h = 40.0 + f32::from(lines) * NOTE_LINE;
                            push!(
                                h + NOTE_GAP,
                                Some(Act::Note(note.id)),
                                What::NoteCard {
                                    title: note.title.clone(),
                                    body: note.body.clone(),
                                    time: notecenter::ago(note.time),
                                    lines,
                                },
                            );
                        }
                    }
                }
            }
            push!(ROW_SEP, None, What::Sep);
            push!(
                ROW_LINK,
                Some(Act::Settings("ms-settings:notifications")),
                What::Link(t("Notification Settings…", "Configuración de notificaciones…")),
            );
        }
        Kind::Bluetooth => {
            push!(ROW_TITLE, None, What::Title("Bluetooth"));
            match data.radios.bluetooth {
                None if data.net_loaded => {
                    push!(ROW_NOTE, None, What::Note(t("No Bluetooth on this PC", "Este PC no tiene Bluetooth").into()));
                }
                None => push!(ROW_NOTE, None, What::Note(t("Loading…", "Cargando…").into())),
                Some(on) => {
                    push!(
                        ROW_SWITCH,
                        Some(Act::Bluetooth),
                        What::Switch {
                            glyph: GLYPH_BLUETOOTH,
                            label: "Bluetooth",
                            sub: if on {
                                let connected = data.bt_devices.iter().filter(|device| device.connected).count();
                                match connected {
                                    0 => t("On", "Activado").into(),
                                    1 => t("1 device connected", "1 dispositivo conectado").into(),
                                    n => format!("{n} {}", t("devices connected", "dispositivos conectados")),
                                }
                            } else {
                                t("Off", "Desactivado").into()
                            },
                            on,
                        },
                    );
                    if on {
                        push!(ROW_SECTION, None, What::Section(t("Paired devices", "Dispositivos vinculados")));
                        if !data.bt_loaded {
                            push!(ROW_NOTE, None, What::Note(t("Looking for devices…", "Buscando dispositivos…").into()));
                        } else if data.bt_devices.is_empty() {
                            push!(ROW_NOTE, None, What::Note(t("No paired devices", "No hay dispositivos vinculados").into()));
                        } else {
                            for (index, device) in data.bt_devices.iter().take(NETWORKS_SHOWN).enumerate() {
                                push!(
                                    ROW_NET + 6.0,
                                    device.can_switch().then_some(Act::BtDevice(index)),
                                    What::BtDevice {
                                        name: device.name.clone(),
                                        connected: device.connected,
                                        can_switch: device.can_switch(),
                                        busy: data.bt_busy == Some(device.address),
                                        low_energy: device.low_energy,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            push!(ROW_SEP, None, What::Sep);
            push!(
                ROW_LINK,
                Some(Act::Settings("ms-settings:bluetooth")),
                What::Link(t("Add a device / Bluetooth Settings…", "Agregar dispositivo / Ajustes de Bluetooth…")),
            );
        }
        Kind::Quick => {
            push!(ROW_TITLE, None, What::Title(t("Quick Settings", "Configuración rápida")));
            if !data.quick_loaded {
                push!(ROW_NOTE, None, What::Note(t("Loading…", "Cargando…").into()));
            } else {
                let tiles = quick_tiles(data);
                let half = (panel_width - 2.0 * PAD - TILE_GAP) / 2.0;
                for pair in tiles.chunks(2) {
                    for (column, (tile, what)) in pair.iter().enumerate() {
                        let x0 = PAD + column as f32 * (half + TILE_GAP);
                        items.push(Item {
                            y,
                            h: ROW_TILE - TILE_GAP,
                            x0,
                            x1: x0 + half,
                            act: Some(Act::Tile(*tile)),
                            what: what.clone(),
                        });
                    }
                    y += ROW_TILE;
                }
                if data.brightness.is_some() {
                    push!(ROW_SLIDER, Some(Act::Slider(Slide::Brightness)), What::Slide(Slide::Brightness));
                }
                if data.snd_loaded && !data.outputs.is_empty() {
                    push!(ROW_SLIDER, Some(Act::Slider(Slide::Volume)), What::Slide(Slide::Volume));
                }
                if let Some(battery) = data.battery {
                    let state = if battery.charging {
                        t("Charging", "Cargando")
                    } else {
                        t("On battery", "Con batería")
                    };
                    push!(
                        ROW_NET,
                        Some(Act::Settings("ms-settings:batterysaver")),
                        What::Info(
                            if battery.charging { GLYPH_CHARGING } else { GLYPH_BATTERY },
                            format!("{} {}% · {state}", t("Battery", "Batería"), battery.percent),
                        ),
                    );
                }
            }
            push!(ROW_SEP, None, What::Sep);
            push!(
                ROW_LINK,
                Some(Act::Settings("ms-settings:")),
                What::Link(t("All Settings…", "Toda la configuración…")),
            );
        }
    }
    (items, y + PAD - 2.0)
}

fn on_off(on: bool) -> String {
    if on { t("On", "Activado") } else { t("Off", "Desactivado") }.into()
}

/// The tiles of the Quick Settings panel for what this PC has.
fn quick_tiles(data: &Data) -> Vec<(Tile, What)> {
    let mut tiles = Vec::new();
    let connected = data
        .wifi
        .as_ref()
        .and_then(|nets| nets.iter().find(|net| net.connected))
        .map(|net| net.ssid.clone());
    // Signal of the network in use, in the tray's 1 to 4 bars.
    let bars = data
        .wifi
        .as_ref()
        .and_then(|nets| nets.iter().find(|net| net.connected))
        .map_or(4, |net| match net.quality {
            0..=25 => 1,
            26..=50 => 2,
            51..=75 => 3,
            _ => 4,
        });
    // The Wi-Fi tile is always there; without an adapter it says so and
    // opens the network panel.
    tiles.push((
        Tile::Wifi,
        What::Tile {
            icon: Icon::Art(if data.radios.wifi == Some(true) { Art::Wifi { bars } } else { Art::Offline }),
            label: "Wi-Fi",
            sub: match data.radios.wifi {
                Some(true) => connected.unwrap_or_else(|| t("Not connected", "Sin conexión").into()),
                Some(false) => on_off(false),
                None => t("No adapter", "Sin adaptador").into(),
            },
            on: Some(data.radios.wifi == Some(true)),
        },
    ));
    match data.radios.wifi {
        Some(_) => {}
        None => tiles.push((
            Tile::Wired,
            What::Tile {
                icon: Icon::Art(if data.ethernet { Art::Ethernet } else { Art::Offline }),
                label: t("Network", "Red"),
                sub: if data.ethernet {
                    t("Ethernet · Connected", "Ethernet · Conectado").into()
                } else {
                    t("No connection", "Sin conexión").into()
                },
                on: Some(data.ethernet),
            },
        )),
    }
    if let Some(on) = data.radios.bluetooth {
        tiles.push((
            Tile::Bluetooth,
            What::Tile {
                icon: Icon::Glyph(GLYPH_BLUETOOTH),
                label: "Bluetooth",
                sub: on_off(on),
                on: Some(on),
            },
        ));
    }
    tiles.push((
        Tile::Airplane,
        What::Tile {
            icon: Icon::Glyph(GLYPH_AIRPLANE),
            label: t("Airplane", "Avión"),
            sub: on_off(data.radios.airplane),
            on: Some(data.radios.airplane),
        },
    ));
    tiles.push((
        Tile::Focus,
        What::Tile {
            icon: Icon::Glyph(GLYPH_FOCUS),
            label: t("Focus", "Concentración"),
            sub: data.focus.map_or_else(|| t("Do not disturb", "No molestar").into(), on_off),
            on: data.focus,
        },
    ));
    tiles.push((
        Tile::Night,
        What::Tile {
            icon: Icon::Glyph(GLYPH_NIGHT),
            label: t("Night Light", "Luz nocturna"),
            sub: data.night.map_or_else(|| t("Settings", "Configuración").into(), on_off),
            on: data.night,
        },
    ));
    if let Some(battery) = data.battery {
        tiles.push((
            Tile::Saver,
            What::Tile {
                icon: Icon::Glyph(GLYPH_SAVER),
                label: t("Battery Saver", "Ahorro de batería"),
                sub: on_off(battery.saver),
                on: Some(battery.saver),
            },
        ));
    }
    tiles
}

/// The slider's track: left and right end, and the middle line, in dips.
fn slider_track(item: &Item) -> (f32, f32, f32) {
    (PAD + 46.0, WIDTH - PAD - 42.0, item.y + item.h / 2.0 + 6.0)
}

/* ------------------------------------------------------------------ state */

struct Open {
    kind: Kind,
    light: bool,
    anchor: (i32, i32),
    side: Side,
    items: Vec<Item>,
    /// The height on screen; `full` is all of it, taller when it scrolls.
    height: f32,
    full: f32,
    /// How far the notification list is scrolled, in dips.
    scroll: f32,
    started: Instant,
    /// When closing: when it began, and how visible it was.
    closing: Option<(Instant, f32)>,
    hover: Option<Hit>,
    dragging: Option<Slide>,
    tracking: bool,
    scale: f32,
    /// Where the panel is on screen (without the shadow margin), in pixels.
    panel: RECT,
    /// The icon that opened it, so a click there is left to the dock.
    icon_zone: RECT,
    shown: bool,
    blur: Option<RECT>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Item(usize),
}

struct Draw {
    #[allow(dead_code)]
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    text_font: PCWSTR,
    icon_font: PCWSTR,
}

#[derive(Default)]
struct State {
    window: Option<HWND>,
    draw: Option<Draw>,
    open: Option<Open>,
    hooks: Option<(HHOOK, HHOOK)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

const DATA_READY: u32 = WM_APP + 31;
const DISMISS: u32 = WM_APP + 32;
/// The wheel turned over the panel (`wParam` = the signed delta).
const SCROLL: u32 = WM_APP + 33;
const MOUSE_LEAVE: u32 = 0x02A3;
const TIMER: usize = 7;

fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}

/* ---------------------------------------------------------------- public */

/// Whether a panel of ours is on screen (or fading out).
#[must_use]
pub fn is_open() -> bool {
    STATE.with(|state| state.try_borrow().is_ok_and(|state| state.open.is_some()))
}

/// The kind of panel that is open and not closing.
#[must_use]
pub fn open_kind() -> Option<Kind> {
    STATE.with(|state| {
        let state = state.try_borrow().ok()?;
        state
            .open
            .as_ref()
            .filter(|open| open.closing.is_none())
            .map(|open| open.kind)
    })
}

/// Opens the panel of `kind` above the icon at `anchor`, or closes it if it
/// is open. Returns `false` when it could not be drawn, so the caller can
/// fall back to the Windows panel.
pub fn toggle(kind: Kind, anchor: (i32, i32), side: Side, light: bool) -> bool {
    if open_kind() == Some(kind) {
        close();
        return true;
    }
    open(kind, anchor, side, light)
}

/// Closes the panel with a short fade.
pub fn close() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let window = state.window;
        if let Some(open) = state.open.as_mut()
            && open.closing.is_none()
        {
            let value = value_of(open);
            open.closing = Some((Instant::now(), value));
            open.dragging = None;
        } else {
            return None;
        }
        window
    });
    if let Some(window) = window {
        // SAFETY: The window belongs to this thread.
        unsafe {
            let _ = ReleaseCapture();
            SetTimer(Some(window), TIMER, FRAME_MS, None);
        }
    }
}

/// The default output's volume or mute changed.
pub fn audio_changed() {
    if open_kind() == Some(Kind::Sound) {
        refresh_sound();
    }
}

/// The network or the volume changed: the Quick Settings panel shows both.
pub fn quick_changed() {
    if open_kind() == Some(Kind::Quick) {
        refresh_sound();
        refresh_quick();
    }
}

/// The network changed.
pub fn network_changed() {
    if open_kind() == Some(Kind::Network) {
        refresh_network(false);
    }
}

/* ------------------------------------------------------------------ open */

fn dpi_factor() -> f32 {
    // SAFETY: No arguments.
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

fn monitor_rect(point: (i32, i32)) -> RECT {
    // SAFETY: Read-only queries with a correctly sized structure.
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: point.0,
                y: point.1,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        }
    }
}

/// Where the panel goes next to the icon, kept inside the monitor.
fn place(open: &mut Open) {
    let f = open.scale;
    let (w, h) = ((width(open.kind) * f).round() as i32, (open.height * f).round() as i32);
    let gap = (GAP * f).round() as i32;
    let edge = (8.0 * f).round() as i32;
    let screen = monitor_rect(open.anchor);
    let (x, y) = open.anchor;
    let clamp = |value: i32, low: i32, high: i32| value.clamp(low, high.max(low));
    let (left, top) = match open.side {
        Side::Above => (x - w / 2, y - gap - h),
        Side::Below => (x - w / 2, y + gap),
        Side::RightOf => (x + gap, y - h / 2),
        Side::LeftOf => (x - gap - w, y - h / 2),
    };
    let left = clamp(left, screen.left + edge, screen.right - edge - w);
    let top = clamp(top, screen.top + edge, screen.bottom - edge - h);
    open.panel = RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    };
    let zone = (36.0 * f).round() as i32;
    open.icon_zone = RECT {
        left: x - zone,
        top: y - zone,
        right: x + zone,
        bottom: y + zone,
    };
}

fn open(kind: Kind, anchor: (i32, i32), side: Side, light: bool) -> bool {
    // A panel that is still fading out gives way at once.
    hide_now();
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
        return false;
    }
    let scale = dpi_factor();
    let (items, full) = layout(kind, &data());
    let height = visible_height(kind, full);
    let mut panel = Open {
        kind,
        light,
        anchor,
        side,
        items,
        height,
        full,
        scroll: 0.0,
        started: Instant::now(),
        closing: None,
        hover: None,
        dragging: None,
        tracking: false,
        scale,
        panel: RECT::default(),
        icon_zone: RECT::default(),
        shown: false,
        blur: None,
    };
    place(&mut panel);
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.open = Some(panel);
        state.window
    });
    if let Some(window) = window {
        set_hooks(true);
        // SAFETY: The window belongs to this thread.
        unsafe { SetTimer(Some(window), TIMER, FRAME_MS, None) };
        render(window);
    }
    match kind {
        Kind::Network => refresh_network(true),
        Kind::Sound => refresh_sound(),
        Kind::Quick => {
            refresh_sound();
            refresh_quick();
        }
        Kind::Notifications => notecenter::mark_read(),
        Kind::Bluetooth => {
            refresh_network(false);
            refresh_bluetooth();
        }
    }
    true
}

fn visible_height(kind: Kind, full: f32) -> f32 {
    if kind == Kind::Notifications { full.min(NOTE_MAX_HEIGHT) } else { full }
}

/// The notification list changed.
pub fn notes_changed() {
    if open_kind() == Some(Kind::Notifications) {
        notecenter::mark_read();
        let window = STATE.with(|state| state.try_borrow().ok().and_then(|state| state.window));
        if let Some(window) = window {
            relayout(window);
        }
    }
}

/// Hides the window and forgets the panel without animation.
fn hide_now() {
    let window = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.open = None;
        state.window
    });
    set_hooks(false);
    if let Some(window) = window {
        // SAFETY: The window belongs to this thread.
        unsafe {
            let _ = KillTimer(Some(window), TIMER);
            let _ = ReleaseCapture();
            let _ = ShowWindow(window, SW_HIDE);
        }
    }
}

fn create_window() -> Option<HWND> {
    // SAFETY: Registers a class and creates a window for this thread, which
    // runs the dock's message loop.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = w!("DocklumeMacPanel");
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

fn font_exists(dwrite: &IDWriteFactory, name: PCWSTR) -> bool {
    // SAFETY: Read-only font collection queries.
    unsafe {
        let mut collection: Option<IDWriteFontCollection> = None;
        if dwrite.GetSystemFontCollection(&mut collection, false).is_err() {
            return false;
        }
        let Some(collection) = collection else {
            return false;
        };
        let (mut index, mut exists) = (0u32, BOOL(0));
        collection.FindFamilyName(name, &mut index, &mut exists).is_ok() && exists.as_bool()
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
        let text_font = if font_exists(&dwrite, w!("Segoe UI Variable Text")) {
            w!("Segoe UI Variable Text")
        } else {
            w!("Segoe UI")
        };
        let icon_font = if font_exists(&dwrite, w!("Segoe Fluent Icons")) {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe MDL2 Assets")
        };
        Some(Draw {
            factory,
            dwrite,
            target,
            brush,
            text_font,
            icon_font,
        })
    }
}

/* ------------------------------------------------------------- workers */

fn post_ready() {
    let window = STATE.with(|state| state.try_borrow().ok().and_then(|state| state.window));
    if let Some(window) = window {
        let raw = window.0 as isize;
        // SAFETY: Only posts a message; a window that is gone ignores it.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), DATA_READY, WPARAM(0), LPARAM(0));
        }
    }
}

fn window_raw() -> Option<isize> {
    STATE.with(|state| state.try_borrow().ok().and_then(|state| state.window.map(|w| w.0 as isize)))
}

fn post_to(raw: isize) {
    // SAFETY: Only posts a message; a window that is gone ignores it.
    unsafe {
        let _ = PostMessageW(Some(HWND(raw as *mut _)), DATA_READY, WPARAM(0), LPARAM(0));
    }
}

/// Runs `work` on a worker thread with COM ready, then tells the panel.
fn worker(work: impl FnOnce() + Send + 'static) {
    let Some(raw) = window_raw() else {
        return;
    };
    thread::spawn(move || {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        work();
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
        post_to(raw);
    });
}

fn read_network(scan: bool) {
    with_data(|data| {
        data.radios = net::radios();
        data.ethernet = matches!(status::network(), status::Network::Ethernet);
        data.wifi = net::wifi_list();
        data.net_loaded = true;
        if scan {
            net::wifi_scan();
        }
    });
}

fn refresh_network(scan: bool) {
    let Some(raw) = window_raw() else {
        return;
    };
    thread::spawn(move || {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        // Windows keeps a list from its last scan: show it at once, then
        // look again.
        let radios = net::radios();
        let wifi = net::wifi_list();
        with_data(|data| {
            data.radios = radios;
            data.ethernet = matches!(status::network(), status::Network::Ethernet);
            data.wifi = wifi;
            data.net_loaded = true;
        });
        post_to(raw);
        if scan {
            net::wifi_scan();
            thread::sleep(Duration::from_millis(2500));
            with_data(|data| data.wifi = net::wifi_list());
            post_to(raw);
        }
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    });
}

fn read_bluetooth() {
    let devices = bt::devices();
    with_data(|data| {
        data.bt_devices = devices;
        data.bt_loaded = true;
    });
}

fn refresh_bluetooth() {
    let Some(raw) = window_raw() else {
        return;
    };
    thread::spawn(move || {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        read_bluetooth();
        post_to(raw);
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    });
}

fn refresh_quick() {
    let Some(raw) = window_raw() else {
        return;
    };
    thread::spawn(move || {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let radios = net::radios();
        let wifi = net::wifi_list();
        let ethernet = matches!(status::network(), status::Network::Ethernet);
        let focus = quick::focus();
        let night = quick::night_light();
        let battery = quick::battery();
        with_data(|data| {
            data.radios = radios;
            data.wifi = wifi;
            data.ethernet = ethernet;
            data.focus = focus;
            data.night = night;
            data.battery = battery;
            data.quick_loaded = true;
        });
        post_to(raw);
        // DDC/CI answers slowly: show the tiles first, then the slider.
        let brightness = quick::brightness();
        with_data(|data| data.brightness = brightness);
        post_to(raw);
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    });
}

/// The latest brightness asked for while a change is on its way, so a drag
/// sends only the newest value to a slow monitor.
static BRIGHTNESS_PENDING: Mutex<Option<f32>> = Mutex::new(None);
static BRIGHTNESS_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn send_brightness(value: f32) {
    if let Ok(mut pending) = BRIGHTNESS_PENDING.lock() {
        *pending = Some(value);
    }
    if BRIGHTNESS_BUSY.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    thread::spawn(|| {
        // SAFETY: COM for this short-lived thread only.
        let initialised = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        loop {
            let next = BRIGHTNESS_PENDING.lock().ok().and_then(|mut pending| pending.take());
            match next {
                Some(value) => {
                    quick::set_brightness(value);
                }
                None => {
                    BRIGHTNESS_BUSY.store(false, std::sync::atomic::Ordering::Release);
                    // A value that came in after the check above.
                    let late = BRIGHTNESS_PENDING.lock().ok().is_some_and(|pending| pending.is_some());
                    if late && !BRIGHTNESS_BUSY.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        continue;
                    }
                    break;
                }
            }
        }
        if initialised {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    });
}

fn refresh_sound() {
    // The UI thread can read both quickly, so the slider never lags.
    let outputs = audio::outputs();
    let (volume, muted) = audio::volume().unwrap_or((0.0, false));
    with_data(|data| {
        data.outputs = outputs;
        data.volume = volume;
        data.muted = muted;
        data.snd_loaded = true;
    });
    post_ready();
}

fn act(window: HWND, action: Act) {
    match action {
        Act::Wifi => {
            let on = !data().radios.wifi.unwrap_or(false);
            with_data(|data| data.radios.wifi = Some(on));
            relayout(window);
            worker(move || {
                net::set_radios(Some(RadioKind::WiFi), on);
                thread::sleep(Duration::from_millis(600));
                read_network(on);
            });
        }
        Act::Bluetooth => {
            let on = !data().radios.bluetooth.unwrap_or(false);
            with_data(|data| data.radios.bluetooth = Some(on));
            relayout(window);
            worker(move || {
                net::set_radios(Some(RadioKind::Bluetooth), on);
                thread::sleep(Duration::from_millis(500));
                read_network(false);
                if on {
                    thread::sleep(Duration::from_millis(1500));
                }
                read_bluetooth();
            });
        }
        Act::Airplane => {
            // Airplane mode: every radio off; turning it off turns them on.
            let on = data().radios.airplane;
            net::set_airplane_flag(!on);
            with_data(|data| {
                data.radios.airplane = !on;
                if data.radios.wifi.is_some() {
                    data.radios.wifi = Some(on);
                }
                if data.radios.bluetooth.is_some() {
                    data.radios.bluetooth = Some(on);
                }
            });
            relayout(window);
            worker(move || {
                net::set_radios(None, on);
                thread::sleep(Duration::from_millis(800));
                read_network(on);
            });
        }
        Act::Connect(index) => {
            let net = data().wifi.and_then(|nets| nets.get(index).cloned());
            let Some(net) = net else {
                return;
            };
            if net.connected {
                return;
            }
            if let Some(profile) = net.profile {
                worker(move || {
                    net::wifi_connect(&profile);
                    thread::sleep(Duration::from_millis(2500));
                    read_network(false);
                });
            } else {
                // A network Windows knows nothing about needs its password:
                // Windows' own connect window asks for it.
                close();
                launcher::open_network(true);
            }
        }
        Act::Settings(page) => {
            close();
            let _ = launcher::open(page);
        }
        Act::Slider(_) => {}
        Act::Note(id) => {
            // An app that cannot be opened leaves the list as it is.
            if notecenter::open(id) {
                close();
            }
        }
        Act::Dismiss(id) => notecenter::dismiss(id),
        Act::BtDevice(index) => {
            let device = data().bt_devices.get(index).cloned();
            let Some(device) = device else {
                return;
            };
            if !device.can_switch() || data().bt_busy.is_some() {
                return;
            }
            with_data(|data| data.bt_busy = Some(device.address));
            relayout(window);
            worker(move || {
                let connect = !device.connected;
                if !bt::set_connected(device.address, &device.name, connect) {
                    eprintln!("docklume: the Bluetooth device did not answer");
                }
                // Audio devices take a few seconds to (dis)connect.
                for _ in 0..8 {
                    thread::sleep(Duration::from_millis(750));
                    let now = bt::devices();
                    let done = now
                        .iter()
                        .find(|other| other.address == device.address)
                        .is_none_or(|other| other.connected == connect);
                    with_data(|data| data.bt_devices = now);
                    if done {
                        break;
                    }
                }
                with_data(|data| data.bt_busy = None);
            });
        }
        Act::ClearAll => notecenter::clear_all(),
        Act::Tile(tile) => tile_switch(window, tile),
        Act::Detail(tile) => tile_detail(window, tile),
        Act::Device(index) => {
            let id = data().outputs.get(index).map(|output| output.id.clone());
            if let Some(id) = id {
                with_data(|data| {
                    for (position, output) in data.outputs.iter_mut().enumerate() {
                        output.current = position == index;
                    }
                });
                relayout(window);
                worker(move || {
                    let _ = audio::set_default_output(&id);
                    thread::sleep(Duration::from_millis(250));
                    let outputs = audio::outputs();
                    let (volume, muted) = audio::volume().unwrap_or((0.0, false));
                    with_data(|data| {
                        data.outputs = outputs;
                        data.volume = volume;
                        data.muted = muted;
                    });
                });
            }
        }
    }
}

/// A click on a tile's icon.
fn tile_switch(window: HWND, tile: Tile) {
    match tile {
        Tile::Wifi if data().radios.wifi.is_some() => act(window, Act::Wifi),
        Tile::Wifi => tile_detail(window, tile),
        Tile::Bluetooth => act(window, Act::Bluetooth),
        Tile::Airplane => act(window, Act::Airplane),
        Tile::Focus => match data().focus {
            Some(on) => {
                with_data(|data| data.focus = Some(!on));
                relayout(window);
                worker(move || {
                    if !quick::set_focus(!on) {
                        eprintln!("docklume: Focus could not be changed");
                    }
                    thread::sleep(Duration::from_millis(400));
                    let focus = quick::focus();
                    with_data(|data| data.focus = focus);
                });
            }
            None => act(window, Act::Settings("ms-settings:notifications")),
        },
        Tile::Wired | Tile::Night | Tile::Saver => tile_detail(window, tile),
    }
}

/// A click on a tile's label.
fn tile_detail(window: HWND, tile: Tile) {
    match tile {
        Tile::Wifi | Tile::Wired => {
            // The network panel opens in place of this one, from the same icon.
            let at = STATE.with(|state| {
                state
                    .try_borrow()
                    .ok()
                    .and_then(|state| state.open.as_ref().map(|open| (open.anchor, open.side, open.light)))
            });
            if let Some((anchor, side, light)) = at {
                open(Kind::Network, anchor, side, light);
            }
        }
        Tile::Bluetooth => {
            // The Bluetooth panel opens in place of this one.
            let at = STATE.with(|state| {
                state
                    .try_borrow()
                    .ok()
                    .and_then(|state| state.open.as_ref().map(|open| (open.anchor, open.side, open.light)))
            });
            if let Some((anchor, side, light)) = at {
                open(Kind::Bluetooth, anchor, side, light);
            }
        }
        Tile::Airplane => act(window, Act::Settings("ms-settings:network-airplanemode")),
        Tile::Focus => act(window, Act::Settings("ms-settings:notifications")),
        Tile::Night => act(window, Act::Settings("ms-settings:nightlight")),
        Tile::Saver => act(window, Act::Settings("ms-settings:batterysaver")),
    }
}

/// Lays the open panel out again with the latest data and draws it.
fn relayout(window: HWND) {
    let fresh = data();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(open) = state.open.as_mut() {
            let (items, full) = layout(open.kind, &fresh);
            open.items = items;
            open.full = full;
            open.height = visible_height(open.kind, full);
            open.scroll = open.scroll.clamp(0.0, (open.full - open.height).max(0.0));
            place(open);
        }
    });
    render(window);
}

/* -------------------------------------------------------------- hit test */

fn hit_test(open: &Open, x: f32, y: f32) -> Option<Hit> {
    let (cx, cy) = (width(open.kind) - PAD - 9.0, PAD + ROW_TITLE / 2.0);
    if (x - cx).powi(2) + (y - cy).powi(2) <= 12.0 * 12.0 {
        return Some(Hit::Close);
    }
    let scrolls = open.kind == Kind::Notifications;
    if scrolls && (y < 0.0 || y > open.height) {
        return None;
    }
    open.items
        .iter()
        .position(|item| {
            let shift = if scrolls && item.y >= NOTE_TOP { open.scroll } else { 0.0 };
            let top = item.y - shift;
            // Scrolled under the title, a row cannot be clicked.
            let hidden = shift > 0.0 && y < NOTE_TOP;
            !hidden && item.act.is_some() && y >= top && y < top + item.h && x >= item.x0 - 4.0 && x <= item.x1 + 4.0
        })
        .map(Hit::Item)
}

/// Where the dismiss button of a notification card is, in the card.
fn on_dismiss(open: &Open, item: &Item, x: f32, y: f32) -> bool {
    let top = item.y - if item.y >= NOTE_TOP { open.scroll } else { 0.0 };
    x > item.x1 - 30.0 && y < top + 26.0
}

/// Scrolls the notification list by `notches` of the wheel.
fn scroll_by(window: HWND, notches: f32) {
    let changed = STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return false;
        };
        let Some(open) = state.open.as_mut().filter(|open| open.kind == Kind::Notifications) else {
            return false;
        };
        let before = open.scroll;
        open.scroll = (open.scroll - notches * SCROLL_STEP).clamp(0.0, (open.full - open.height).max(0.0));
        open.hover = None;
        open.scroll != before
    });
    if changed {
        render(window);
    }
}

/// Window pixels to the panel's dips (valid once it has settled).
fn to_dips(open: &Open, x: i32, y: i32) -> (f32, f32) {
    (
        x as f32 / open.scale - MARGIN,
        y as f32 / open.scale - MARGIN,
    )
}

fn set_slider(open: &Open, slide: Slide, x: f32) {
    let Some(item) = open.items.iter().find(|item| item.act == Some(Act::Slider(slide))) else {
        return;
    };
    let (left, right, _) = slider_track(item);
    let value = ((x - left) / (right - left)).clamp(0.0, 1.0);
    match slide {
        Slide::Volume => {
            with_data(|data| {
                data.volume = value;
                data.muted = false;
            });
            let _ = audio::set_volume(value);
        }
        Slide::Brightness => {
            with_data(|data| data.brightness = Some(value));
            send_brightness(value);
        }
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
                if open.closing.is_some() {
                    return;
                }
                let (dx, dy) = to_dips(open, x, y);
                if let Some(slide) = open.dragging {
                    set_slider(open, slide, dx);
                    redraw = true;
                    return;
                }
                let hit = hit_test(open, dx, dy);
                if hit != open.hover {
                    open.hover = hit;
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
                let Ok(mut state) = state.try_borrow_mut() else {
                    return false;
                };
                state.open.as_mut().is_some_and(|open| {
                    open.tracking = false;
                    open.hover.take().is_some()
                })
            });
            if redraw {
                render(window);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let mut start_drag = false;
            let mut mute = false;
            STATE.with(|state| {
                let Ok(mut state) = state.try_borrow_mut() else {
                    return;
                };
                let Some(open) = state.open.as_mut() else {
                    return;
                };
                if open.closing.is_some() {
                    return;
                }
                let (dx, dy) = to_dips(open, x, y);
                if let Some(Hit::Item(index)) = hit_test(open, dx, dy)
                    && let Some(Act::Slider(slide)) = open.items[index].act
                {
                    let (left, _, _) = slider_track(&open.items[index]);
                    if dx < left - 8.0 {
                        mute = slide == Slide::Volume;
                    } else {
                        open.dragging = Some(slide);
                        set_slider(open, slide, dx);
                        start_drag = true;
                    }
                }
            });
            if mute {
                let muted = !data().muted;
                with_data(|data| data.muted = muted);
                let _ = audio::set_muted(muted);
                render(window);
            }
            if start_drag {
                // SAFETY: The window belongs to this thread.
                unsafe { SetCapture(window) };
                render(window);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let mut command: Option<Result<Act, ()>> = None;
            STATE.with(|state| {
                let Ok(mut state) = state.try_borrow_mut() else {
                    return;
                };
                let Some(open) = state.open.as_mut() else {
                    return;
                };
                if open.dragging.is_some() {
                    open.dragging = None;
                    // SAFETY: Releases this thread's own capture.
                    let _ = unsafe { ReleaseCapture() };
                    return;
                }
                if open.closing.is_some() {
                    return;
                }
                let (dx, dy) = to_dips(open, x, y);
                match hit_test(open, dx, dy) {
                    Some(Hit::Close) => command = Some(Err(())),
                    Some(Hit::Item(index)) => {
                        let item = &open.items[index];
                        command = match item.act.clone() {
                            Some(Act::Slider(_)) | None => None,
                            // The icon switches a tile; the rest of it opens
                            // the details.
                            Some(Act::Tile(tile)) if dx > item.x0 + TILE_ICON_ZONE => {
                                Some(Ok(Act::Detail(tile)))
                            }
                            Some(Act::Note(id)) if on_dismiss(open, item, dx, dy) => Some(Ok(Act::Dismiss(id))),
                            Some(action) => Some(Ok(action)),
                        };
                    }
                    None => {}
                }
            });
            match command {
                Some(Err(())) => close(),
                Some(Ok(action)) => act(window, action),
                None => {}
            }
            LRESULT(0)
        }
        DATA_READY => {
            if is_open() {
                relayout(window);
            }
            LRESULT(0)
        }
        SCROLL => {
            scroll_by(window, w.0 as i32 as f32 / 120.0);
            LRESULT(0)
        }
        DISMISS => {
            // A dismissal meant for the panel that a click has just replaced
            // arrives late: leave the new one alone.
            let fresh = STATE.with(|state| {
                state.try_borrow().is_ok_and(|state| {
                    state
                        .open
                        .as_ref()
                        .is_some_and(|open| open.started.elapsed() < Duration::from_millis(300))
                })
            });
            if !fresh {
                close();
            }
            LRESULT(0)
        }
        WM_TIMER if w.0 == TIMER => {
            tick(window);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/* ------------------------------------------------------------ animation */

/// How visible the panel is now, `0` to `1`.
fn value_of(open: &Open) -> f32 {
    match open.closing {
        Some((since, from)) => {
            let progress = since.elapsed().as_secs_f32() / (CLOSE_MS as f32 / 1000.0);
            from * (1.0 - ease_out(progress))
        }
        None => ease_out(open.started.elapsed().as_secs_f32() / (OPEN_MS as f32 / 1000.0)),
    }
}

fn tick(window: HWND) {
    enum Step {
        Draw,
        Settled,
        Gone,
    }
    let step = STATE.with(|state| {
        let Ok(state) = state.try_borrow() else {
            return Step::Draw;
        };
        let Some(open) = state.open.as_ref() else {
            return Step::Gone;
        };
        match open.closing {
            Some((since, _)) if since.elapsed() >= Duration::from_millis(CLOSE_MS) => Step::Gone,
            Some(_) => Step::Draw,
            None if open.started.elapsed() >= Duration::from_millis(OPEN_MS) => Step::Settled,
            None => Step::Draw,
        }
    });
    match step {
        Step::Draw => render(window),
        Step::Settled => {
            render(window);
            // SAFETY: The window belongs to this thread.
            unsafe {
                let _ = KillTimer(Some(window), TIMER);
            }
        }
        Step::Gone => hide_now(),
    }
}

/* ---------------------------------------------------------------- hooks */

fn set_hooks(on: bool) {
    let installed = STATE.with(|state| state.borrow().hooks.is_some());
    if on == installed {
        return;
    }
    if on {
        // SAFETY: The hooks only post a message to the panel's own window and
        // always pass the event on; they are removed when the panel closes.
        let hooks = unsafe {
            let instance: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
            (
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), instance, 0),
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), instance, 0),
            )
        };
        if let (Ok(key), Ok(mouse)) = hooks {
            STATE.with(|state| state.borrow_mut().hooks = Some((key, mouse)));
        }
    } else if let Some((key, mouse)) = STATE.with(|state| state.borrow_mut().hooks.take()) {
        // SAFETY: Both hooks were installed by this thread.
        unsafe {
            let _ = UnhookWindowsHookEx(key);
            let _ = UnhookWindowsHookEx(mouse);
        }
    }
}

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
        if key.vkCode == u32::from(VK_ESCAPE.0) && open_kind().is_some() {
            post_dismiss();
        }
    }
    // SAFETY: Passes the event on, untouched.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_MOUSEWHEEL {
        // SAFETY: For this message `l` points to an `MSLLHOOKSTRUCT`.
        let event = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        let target = STATE.with(|state| {
            let state = state.try_borrow().ok()?;
            let open = state.open.as_ref()?;
            let inside = (open.panel.left..open.panel.right).contains(&event.pt.x)
                && (open.panel.top..open.panel.bottom).contains(&event.pt.y);
            (inside && open.kind == Kind::Notifications && open.full > open.height).then_some(state.window?)
        });
        if let Some(window) = target {
            let delta = i32::from((event.mouseData >> 16) as u16 as i16);
            // SAFETY: A message to a window of this thread.
            unsafe {
                let _ = PostMessageW(Some(window), SCROLL, WPARAM(delta as isize as usize), LPARAM(0));
            }
        }
    }
    if code >= 0 && matches!(w.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
        // SAFETY: For these messages `l` points to an `MSLLHOOKSTRUCT`.
        let point = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) }.pt;
        let outside = STATE.with(|state| {
            let Ok(state) = state.try_borrow() else {
                return false;
            };
            let Some(open) = state.open.as_ref() else {
                return false;
            };
            let inside = |rect: &RECT| {
                (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
            };
            open.closing.is_none() && !inside(&open.panel) && !inside(&open.icon_zone)
        });
        if outside {
            post_dismiss();
        }
    }
    // SAFETY: Passes the event on, untouched.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/* -------------------------------------------------------------- drawing */

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

struct Palette {
    glass: D2D1_COLOR_F,
    rim: D2D1_COLOR_F,
    edge: D2D1_COLOR_F,
    ink: D2D1_COLOR_F,
    soft: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    off: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    /// The background of a Quick Settings tile.
    tile: D2D1_COLOR_F,
    shadow: f32,
}

fn palette(light: bool, glass_alpha: f32) -> Palette {
    if light {
        Palette {
            glass: color(0.965, 0.965, 0.975, glass_alpha),
            rim: color(1.0, 1.0, 1.0, 0.55),
            edge: color(0.0, 0.0, 0.0, 0.12),
            ink: color(0.0, 0.0, 0.0, 0.88),
            soft: color(0.0, 0.0, 0.0, 0.52),
            hover: color(0.0, 0.0, 0.0, 0.065),
            line: color(0.0, 0.0, 0.0, 0.10),
            off: color(0.0, 0.0, 0.0, 0.17),
            accent: color(0.04, 0.52, 1.0, 1.0),
            tile: color(0.0, 0.0, 0.0, 0.05),
            shadow: 0.05,
        }
    } else {
        Palette {
            glass: color(0.13, 0.13, 0.15, glass_alpha),
            rim: color(1.0, 1.0, 1.0, 0.14),
            edge: color(0.0, 0.0, 0.0, 0.5),
            ink: color(1.0, 1.0, 1.0, 0.94),
            soft: color(1.0, 1.0, 1.0, 0.56),
            hover: color(1.0, 1.0, 1.0, 0.10),
            line: color(1.0, 1.0, 1.0, 0.13),
            off: color(1.0, 1.0, 1.0, 0.26),
            accent: color(0.04, 0.52, 1.0, 1.0),
            tile: color(1.0, 1.0, 1.0, 0.075),
            shadow: 0.09,
        }
    }
}

struct Pen<'a> {
    draw: &'a Draw,
}

impl Pen<'_> {
    fn target(&self) -> &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget {
        &self.draw.target
    }

    fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
        D2D_RECT_F {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    fn fill_round(&self, rect: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.draw.brush,
            );
        }
    }

    fn stroke_round(&self, rect: D2D_RECT_F, radius: f32, width: f32, c: D2D1_COLOR_F) {
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.draw.brush,
                width,
                None,
            );
        }
    }

    fn circle(&self, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) {
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: x, Y: y },
                    radiusX: r,
                    radiusY: r,
                },
                &self.draw.brush,
            );
        }
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, c: D2D1_COLOR_F) {
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.DrawLine(
                Vector2 { X: a.0, Y: a.1 },
                Vector2 { X: b.0, Y: b.1 },
                &self.draw.brush,
                width,
                None,
            );
        }
    }

    fn format(
        &self,
        icons: bool,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: DWRITE_TEXT_ALIGNMENT,
    ) -> Option<IDWriteTextFormat> {
        // SAFETY: Plain DirectWrite calls.
        unsafe {
            let format = self
                .draw
                .dwrite
                .CreateTextFormat(
                    if icons { self.draw.icon_font } else { self.draw.text_font },
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )
                .ok()?;
            let _ = format.SetTextAlignment(align);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            Some(format)
        }
    }

    fn text(
        &self,
        text: &str,
        rect: D2D_RECT_F,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: DWRITE_TEXT_ALIGNMENT,
        c: D2D1_COLOR_F,
    ) {
        let Some(format) = self.format(false, size, weight, align) else {
            return;
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.DrawText(
                &utf16,
                &format,
                &rect,
                &self.draw.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Text wrapped over as many lines as `rect` holds, the last one ending
    /// in "…" when it does not fit.
    fn text_wrap(&self, text: &str, rect: D2D_RECT_F, size: f32, weight: DWRITE_FONT_WEIGHT, c: D2D1_COLOR_F) {
        let Some(format) = self.format(false, size, weight, DWRITE_TEXT_ALIGNMENT_LEADING) else {
            return;
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: Plain DirectWrite calls, and drawing between BeginDraw and
        // EndDraw on this thread.
        unsafe {
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let sign = self.draw.dwrite.CreateEllipsisTrimmingSign(&format).ok();
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = format.SetTrimming(&trimming, sign.as_ref());
            let Ok(layout) = self.draw.dwrite.CreateTextLayout(&utf16, &format, rect.right - rect.left, rect.bottom - rect.top) else {
                return;
            };
            self.draw.brush.SetColor(&c);
            self.draw.target.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.draw.target.DrawTextLayout(
                Vector2 { X: rect.left, Y: rect.top },
                &layout,
                &self.draw.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            self.draw.target.PopAxisAlignedClip();
        }
    }

    fn glyph(&self, glyph: &str, cx: f32, cy: f32, size: f32, c: D2D1_COLOR_F) {
        let Some(format) = self.format(true, size, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER) else {
            return;
        };
        let utf16: Vec<u16> = glyph.encode_utf16().collect();
        let half = size * 1.2;
        // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
        unsafe {
            self.draw.brush.SetColor(&c);
            self.draw.target.DrawText(
                &utf16,
                &format,
                &Self::rect(cx - half, cy - half, cx + half, cy + half),
                &self.draw.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

thread_local! {
    /// App icons turned into bitmaps of the panel's target, kept with the
    /// pixels they came from.
    static BITMAPS: RefCell<Vec<(std::sync::Arc<notecenter::Icon>, ID2D1Bitmap)>> = const { RefCell::new(Vec::new()) };
}

/// Draws an app's icon into `rect`. Returns `false` when it could not.
fn paint_icon(draw: &Draw, icon: &std::sync::Arc<notecenter::Icon>, rect: D2D_RECT_F) -> bool {
    let bitmap = BITMAPS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, bitmap)) = cache.iter().find(|(known, _)| std::sync::Arc::ptr_eq(known, icon)) {
            return Some(bitmap.clone());
        }
        // SAFETY: The pixels outlive the call, which copies them.
        let bitmap = unsafe {
            draw.target.CreateBitmap(
                D2D_SIZE_U {
                    width: icon.width,
                    height: icon.height,
                },
                Some(icon.pixels.as_ptr().cast()),
                icon.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )
        }
        .ok()?;
        if cache.len() >= 48 {
            cache.remove(0);
        }
        cache.push((icon.clone(), bitmap.clone()));
        Some(bitmap)
    });
    let Some(bitmap) = bitmap else {
        return false;
    };
    // SAFETY: Drawing between BeginDraw and EndDraw on this thread.
    unsafe {
        draw.target.DrawBitmap(&bitmap, Some(&rect), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }
    true
}

fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(limit.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

fn bars(pen: &Pen<'_>, x: f32, cy: f32, quality: u32, p: &Palette) {
    let level = match quality {
        0 => 0,
        1..=25 => 1,
        26..=50 => 2,
        51..=75 => 3,
        _ => 4,
    };
    for index in 0..4u32 {
        let height = 4.0 + 3.0 * index as f32;
        let left = x + index as f32 * 4.5;
        let lit = index < level;
        pen.fill_round(
            Pen::rect(left, cy + 7.0 - height, left + 3.0, cy + 7.0),
            1.2,
            if lit { p.ink } else { color(p.soft.r, p.soft.g, p.soft.b, 0.28) },
        );
    }
}

fn switch(pen: &Pen<'_>, right: f32, cy: f32, on: bool, p: &Palette) {
    let (w, h) = (40.0, 24.0);
    let left = right - w;
    pen.fill_round(Pen::rect(left, cy - h / 2.0, right, cy + h / 2.0), h / 2.0, if on { p.accent } else { p.off });
    let knob = if on { right - h / 2.0 } else { left + h / 2.0 };
    pen.circle(knob, cy + 0.8, 10.0, color(0.0, 0.0, 0.0, 0.16));
    pen.circle(knob, cy, 10.0, color(1.0, 1.0, 1.0, 1.0));
}

fn paint(draw: &Draw, open: &Open, data: &Data, glass_alpha: f32) {
    let p = palette(open.light, glass_alpha);
    let pen = Pen { draw };
    let (w, h) = (width(open.kind), open.height);
    let panel = Pen::rect(MARGIN, MARGIN, MARGIN + w, MARGIN + h);
    // Soft shadow: faint rings growing away from the panel.
    for k in 1..=14 {
        let grow = k as f32 * 1.6;
        let alpha = p.shadow * (1.0 - k as f32 / 15.0).powi(2);
        pen.stroke_round(
            Pen::rect(panel.left - grow, panel.top - grow + 3.0, panel.right + grow, panel.bottom + grow + 3.0),
            RADIUS + grow,
            1.7,
            color(0.0, 0.0, 0.0, alpha),
        );
    }
    pen.fill_round(panel, RADIUS, p.glass);
    pen.stroke_round(
        Pen::rect(panel.left + 0.5, panel.top + 0.5, panel.right - 0.5, panel.bottom - 0.5),
        RADIUS - 0.5,
        1.0,
        p.rim,
    );
    pen.stroke_round(
        Pen::rect(panel.left - 0.5, panel.top - 0.5, panel.right + 0.5, panel.bottom + 0.5),
        RADIUS + 0.5,
        1.0,
        p.edge,
    );
    let x0 = MARGIN + PAD;
    let x1 = MARGIN + w - PAD;
    let scrolls = open.kind == Kind::Notifications;
    let mut clipped = false;
    for (index, item) in open.items.iter().enumerate() {
        let shift = if scrolls && item.y >= NOTE_TOP { open.scroll } else { 0.0 };
        if scrolls && item.y >= NOTE_TOP && !clipped {
            // The list scrolls under the title, inside the panel.
            // SAFETY: Drawing between BeginDraw and EndDraw; popped below.
            unsafe {
                draw.target.PushAxisAlignedClip(
                    &Pen::rect(panel.left, MARGIN + NOTE_TOP, panel.right, panel.bottom - 1.0),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            clipped = true;
        }
        let top = MARGIN + item.y - shift;
        if shift > 0.0 && (top + item.h < MARGIN + NOTE_TOP || top > panel.bottom) {
            continue;
        }
        let mid = top + item.h / 2.0;
        let hovered = open.hover == Some(Hit::Item(index))
            && !matches!(item.act, Some(Act::Slider(_)))
            && !matches!(item.what, What::Tile { .. } | What::NoteCard { .. } | What::TitleButton(_));
        if hovered {
            pen.fill_round(Pen::rect(x0 - 4.0, top + 1.0, x1 + 4.0, top + item.h - 1.0), 8.0, p.hover);
        }
        match &item.what {
            What::Title(title) => {
                pen.text(title, Pen::rect(x0, top, x1 - 28.0, top + item.h), 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
            }
            What::Section(label) => {
                pen.text(label, Pen::rect(x0, top + 2.0, x1, top + item.h), 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
            }
            What::Switch { glyph, label, sub, on } => {
                pen.circle(x0 + 16.0, mid, 16.0, if *on { p.accent } else { p.off });
                pen.glyph(glyph, x0 + 16.0, mid, 14.0, if *on { color(1.0, 1.0, 1.0, 1.0) } else { p.ink });
                pen.text(label, Pen::rect(x0 + 40.0, mid - 16.0, x1 - 52.0, mid + 1.0), 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
                pen.text(&shorten(sub, 30), Pen::rect(x0 + 40.0, mid - 1.0, x1 - 52.0, mid + 15.0), 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
                switch(&pen, x1, mid, *on, &p);
            }
            What::Net(net) => {
                if net.connected {
                    pen.glyph(GLYPH_CHECK, x0 + 9.0, mid, 11.0, p.accent);
                }
                pen.text(&shorten(&net.ssid, 26), Pen::rect(x0 + 24.0, top, x1 - 52.0, top + item.h), 13.0, if net.connected { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
                bars(&pen, x1 - 17.0, mid - 3.0, net.quality, &p);
                if net.secure {
                    pen.glyph(GLYPH_LOCK, x1 - 29.0, mid, 11.0, p.soft);
                }
            }
            What::Info(glyph, text) => {
                pen.glyph(glyph, x0 + 10.0, mid, 13.0, p.ink);
                pen.text(text, Pen::rect(x0 + 24.0, top, x1, top + item.h), 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
            }
            What::Slide(slide) => {
                let (left, right, line) = slider_track(item);
                let (title, muted, value, glyph): (&str, bool, f32, &str) = match slide {
                    Slide::Volume => {
                        let muted = data.muted;
                        let value = if muted { 0.0 } else { data.volume.clamp(0.0, 1.0) };
                        let glyph = if muted || value <= 0.0 { GLYPH_MUTE } else { GLYPH_VOLUME };
                        (t("Output volume", "Volumen de salida"), muted, value, glyph)
                    }
                    Slide::Brightness => (
                        t("Display brightness", "Brillo de la pantalla"),
                        false,
                        data.brightness.unwrap_or(0.0).clamp(0.0, 1.0),
                        GLYPH_BRIGHTNESS,
                    ),
                };
                pen.text(title, Pen::rect(x0, top + 2.0, x1, top + 20.0), 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
                pen.circle(x0 + 14.0, MARGIN + line, 14.0, if muted { p.off } else { p.accent });
                let icon_ink = if muted { p.ink } else { color(1.0, 1.0, 1.0, 1.0) };
                if *slide == Slide::Volume {
                    let level = if muted || value <= 0.0 { 0 } else { crate::tray::volume_level((value * 100.0).round() as u32) as u8 };
                    trayart::paint(pen.target(), Art::Speaker { level, muted: muted || value <= 0.0 }, x0 + 6.0, MARGIN + line - 8.0, 16.0, icon_ink);
                } else {
                    pen.glyph(glyph, x0 + 14.0, MARGIN + line, 13.0, icon_ink);
                }
                let (l, r) = (MARGIN + left, MARGIN + right);
                let cy = MARGIN + line;
                pen.fill_round(Pen::rect(l, cy - 3.5, r, cy + 3.5), 3.5, p.off);
                let knob = l + (r - l) * value;
                if value > 0.0 {
                    pen.fill_round(Pen::rect(l, cy - 3.5, knob.max(l + 7.0), cy + 3.5), 3.5, p.accent);
                }
                pen.circle(knob, cy + 0.8, 9.5, color(0.0, 0.0, 0.0, 0.18));
                pen.circle(knob, cy, 9.5, color(1.0, 1.0, 1.0, 1.0));
                pen.text(&format!("{}%", (value * 100.0).round() as u32), Pen::rect(r + 12.0, cy - 10.0, x1 + 4.0, cy + 10.0), 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, p.soft);
            }
            What::Tile { icon, label, sub, on } => {
                let (l, r) = (MARGIN + item.x0, MARGIN + item.x1);
                let (b, tile_hover) = (top + item.h, open.hover == Some(Hit::Item(index)));
                let lit = on.unwrap_or(false);
                pen.fill_round(Pen::rect(l, top, r, b), 12.0, p.tile);
                if tile_hover {
                    pen.fill_round(Pen::rect(l, top, r, b), 12.0, p.hover);
                }
                let (cx, cy) = (l + 10.0 + 15.0, (top + b) / 2.0);
                pen.circle(cx, cy, 15.0, if lit { p.accent } else { p.off });
                let ink = if lit { color(1.0, 1.0, 1.0, 1.0) } else { p.ink };
                match icon {
                    Icon::Art(art) => trayart::paint(pen.target(), *art, cx - 9.0, cy - 9.0, 18.0, ink),
                    Icon::Glyph(glyph) => pen.glyph(glyph, cx, cy, 14.0, ink),
                }
                pen.text(label, Pen::rect(l + 48.0, cy - 16.0, r - 6.0, cy + 1.0), 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
                pen.text(&shorten(sub, 14), Pen::rect(l + 48.0, cy - 1.0, r - 6.0, cy + 15.0), 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
            }
            What::Device { name, current } => {
                if *current {
                    pen.glyph(GLYPH_CHECK, x0 + 9.0, mid, 11.0, p.accent);
                }
                pen.text(&shorten(name, 34), Pen::rect(x0 + 24.0, top, x1, top + item.h), 13.0, if *current { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
            }
            What::Link(label) => {
                pen.text(label, Pen::rect(x0 + 4.0, top, x1, top + item.h), 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
            }
            What::BtDevice { name, connected, can_switch, busy, low_energy } => {
                pen.circle(x0 + 14.0, mid, 13.0, if *connected { p.accent } else { p.off });
                pen.glyph(GLYPH_BLUETOOTH, x0 + 14.0, mid, 12.0, if *connected { color(1.0, 1.0, 1.0, 1.0) } else { p.ink });
                let button_w = 82.0;
                let text_right = if *can_switch { x1 - button_w - 6.0 } else { x1 };
                pen.text(&shorten(name, 24), Pen::rect(x0 + 34.0, mid - 16.0, text_right, mid + 1.0), 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
                let state = match (*connected, *low_energy) {
                    (true, _) => t("Connected", "Conectado"),
                    (false, true) => t("Paired · connects when used", "Vinculado · se conecta al usarlo"),
                    (false, false) => t("Not connected", "Sin conexión"),
                };
                pen.text(state, Pen::rect(x0 + 34.0, mid - 1.0, text_right, mid + 15.0), 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
                if *can_switch {
                    let pill = Pen::rect(x1 - button_w, mid - 12.0, x1, mid + 12.0);
                    let label = if *busy {
                        t("Working…", "Un momento…")
                    } else if *connected {
                        t("Disconnect", "Desconectar")
                    } else {
                        t("Connect", "Conectar")
                    };
                    let primary = !*connected && !*busy;
                    pen.fill_round(pill, 12.0, if primary { p.accent } else { p.tile });
                    pen.text(label, pill, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, if primary { color(1.0, 1.0, 1.0, 1.0) } else { p.ink });
                }
            }
            What::Sep => {
                pen.line((x0, mid), (x1, mid), 1.0, p.line);
            }
            What::Note(text) => {
                pen.text(text, Pen::rect(x0 + 4.0, top, x1, top + item.h), 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
            }
            What::Para(text) => {
                pen.text_wrap(text, Pen::rect(x0 + 4.0, top + 4.0, x1 - 4.0, top + item.h - 2.0), 12.5, DWRITE_FONT_WEIGHT_NORMAL, p.soft);
            }
            What::TitleButton(label) => {
                let hot = open.hover == Some(Hit::Item(index));
                let (l, r) = (MARGIN + item.x0, MARGIN + item.x1);
                let pill = Pen::rect(l, mid - 11.0, r, mid + 11.0);
                pen.fill_round(pill, 11.0, if hot { p.hover } else { p.tile });
                pen.text(label, pill, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, if hot { p.ink } else { p.soft });
            }
            What::NoteApp { app, icon } => {
                let side = 18.0;
                let (ix, iy) = (x0 + 2.0, mid - side / 2.0 + 2.0);
                match icon {
                    Some(icon) if paint_icon(draw, icon, Pen::rect(ix, iy, ix + side, iy + side)) => {}
                    _ => {
                        pen.fill_round(Pen::rect(ix, iy, ix + side, iy + side), 5.0, p.accent);
                        let initial: String = app.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        pen.text(&initial, Pen::rect(ix, iy, ix + side, iy + side), 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, color(1.0, 1.0, 1.0, 1.0));
                    }
                }
                pen.text(&shorten(app, 40), Pen::rect(x0 + 28.0, iy - 2.0, x1, iy + side + 2.0), 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.soft);
            }
            What::NoteCard { title, body, time, lines } => {
                let hot = open.hover == Some(Hit::Item(index));
                let card = Pen::rect(x0 - 2.0, top, x1 + 2.0, top + item.h - NOTE_GAP);
                pen.fill_round(card, 12.0, p.tile);
                if hot {
                    pen.fill_round(card, 12.0, p.hover);
                }
                let (tl, tr) = (card.left + 12.0, card.right - 12.0);
                pen.text(&shorten(title, 44), Pen::rect(tl, top + 10.0, tr - 40.0, top + 28.0), 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, p.ink);
                if hot {
                    // The dismiss button takes the time's place.
                    let (cx, cy) = (card.right - 15.0, top + 15.0);
                    pen.circle(cx, cy, 8.5, p.off);
                    pen.line((cx - 3.0, cy - 3.0), (cx + 3.0, cy + 3.0), 1.5, p.ink);
                    pen.line((cx - 3.0, cy + 3.0), (cx + 3.0, cy - 3.0), 1.5, p.ink);
                } else {
                    pen.text(time, Pen::rect(tr - 48.0, top + 10.0, tr, top + 28.0), 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, p.soft);
                }
                if *lines > 0 {
                    let bottom = top + 29.0 + f32::from(*lines) * NOTE_LINE;
                    pen.text_wrap(&shorten(body, 160), Pen::rect(tl, top + 28.0, tr, bottom), 12.0, DWRITE_FONT_WEIGHT_NORMAL, p.soft);
                }
            }
        }
    }
    if clipped {
        // SAFETY: Pops the clip pushed above.
        unsafe { draw.target.PopAxisAlignedClip() };
    }
    if scrolls && open.full > open.height + 0.5 {
        // A thin scroll bar along the list's right edge.
        let track = (MARGIN + NOTE_TOP + 4.0, panel.bottom - 8.0);
        let span = track.1 - track.0;
        let thumb = (span * open.height / open.full).max(24.0);
        let range = (open.full - open.height).max(1.0);
        let at = track.0 + (span - thumb) * (open.scroll / range);
        pen.fill_round(Pen::rect(panel.right - 6.0, at, panel.right - 3.0, at + thumb), 1.5, p.off);
    }
    // The close dot, at the top right.
    let (cx, cy) = (MARGIN + w - PAD - 9.0, MARGIN + PAD + ROW_TITLE / 2.0);
    let hot = open.hover == Some(Hit::Close);
    pen.circle(cx, cy, 9.0, if hot { color(1.0, 0.37, 0.34, 1.0) } else { p.off });
    let ink = if hot { color(1.0, 1.0, 1.0, 1.0) } else { p.soft };
    pen.line((cx - 3.2, cy - 3.2), (cx + 3.2, cy + 3.2), 1.6, ink);
    pen.line((cx - 3.2, cy + 3.2), (cx + 3.2, cy - 3.2), 1.6, ink);
}

/// Draws the open panel at its current animation value onto the window.
fn render(window: HWND) {
    let fresh = data();
    let glass = if docklume_shell::system::transparency_enabled() { 0.9 } else { 0.97 };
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
        // Scale and fade from the icon's edge.
        let s = SCALE_FROM + (1.0 - SCALE_FROM) * value;
        let ox = (open.anchor.0 - (open.panel.left - margin)) as f32;
        let oy = (open.anchor.1 - (open.panel.top - margin)) as f32;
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
                let area = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                };
                if draw.target.BindDC(memory, &area).is_ok() {
                    draw.target.BeginDraw();
                    draw.target.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
                    draw.target.SetTransform(&Matrix3x2 {
                        M11: f * s,
                        M12: 0.0,
                        M21: 0.0,
                        M22: f * s,
                        M31: ox * (1.0 - s),
                        M32: oy * (1.0 - s),
                    });
                    paint(draw, open, &fresh, glass);
                    let _ = draw.target.EndDraw(None, None);
                }
                // Frosted glass behind the panel, following the animation.
                let blur = RECT {
                    left: (ox + (margin as f32 - ox) * s).round() as i32,
                    top: (oy + (margin as f32 - oy) * s).round() as i32,
                    right: (ox + (margin as f32 + (open.panel.right - open.panel.left) as f32 - ox) * s).round() as i32,
                    bottom: (oy + (margin as f32 + (open.panel.bottom - open.panel.top) as f32 - oy) * s).round() as i32,
                };
                let at = POINT {
                    x: open.panel.left - margin,
                    y: open.panel.top - margin,
                };
                if !open.shown {
                    let _ = SetWindowPos(window, Some(HWND_TOPMOST), at.x, at.y, width, height, SWP_SHOWWINDOW | SWP_NOACTIVATE);
                    open.shown = true;
                } else {
                    let _ = SetWindowPos(window, Some(HWND_TOPMOST), at.x, at.y, width, height, SWP_NOACTIVATE);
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
                if open.blur != Some(blur) && glass < 0.9 {
                    open.blur = Some(blur);
                    let radius = (RADIUS * f * s * 2.0).round() as i32;
                    let region = CreateRoundRectRgn(blur.left, blur.top, blur.right + 1, blur.bottom + 1, radius, radius);
                    let _ = DwmEnableBlurBehindWindow(
                        window,
                        &DWM_BLURBEHIND {
                            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                            fEnable: BOOL(1),
                            hRgnBlur: region,
                            fTransitionOnMaximized: BOOL(0),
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
    });
}
