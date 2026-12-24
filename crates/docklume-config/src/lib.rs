//! Persistent Docklume configuration stored in `%APPDATA%\Docklume\config.json`.

use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 2: Windows' own pop-ups are hidden while the island shows notifications.
pub const CURRENT_VERSION: u32 = 2;

/// Error reading or saving the configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not access `{path}`")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("`{path}` is not a valid configuration")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not serialize configuration")]
    Serialize(#[from] serde_json::Error),
}

/// User settings. Missing fields use their default values, so adding fields
/// does not break existing configuration files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub position: DockPosition,
    pub appearance: Appearance,
    pub status_clipboard: bool,
    pub island_position: String,
    pub island_scale: u32,
    pub island_expand_hover: bool,
    /// The island leaves the screen when idle. Off: it stays. With the dock
    /// off it always stays.
    pub island_auto_hide: bool,
    pub status_battery: bool,
    pub status_volume: bool,
    pub status_media: bool,
    pub status_weather: bool,
    pub weather_latitude: Option<i32>,
    pub weather_longitude: Option<i32>,
    pub notifications: bool,
    pub notification_preview: bool,
    pub notification_seconds: u32,
    pub reduced_motion: bool,
    pub version: u32,
    pub pinned: Vec<String>,
    pub recent: Vec<String>,
    /// The apps pinned to the Windows taskbar when the dock last looked, to
    /// bring pins and unpins made there (even while Docklume was closed) to the
    /// dock. `None` until it first looks.
    pub taskbar_pins: Option<Vec<String>>,
    #[serde(alias = "auto_hide")]
    pub auto_hide: bool,
    /// Icon side at rest, in logical pixels.
    pub icon_size: u32,
    pub magnification: bool,
    /// Side of the icon under the cursor, in logical pixels.
    pub magnified_size: u32,
    /// Genie effect when minimizing. On by default; while enabled, the dock
    /// turns off the system's own window transitions (see plan, "Efecto genio").
    pub genie: bool,
    /// Minimized windows get a live thumbnail in the right section of the
    /// dock. Off by default: they go into their app's icon instead.
    pub show_minimized: bool,
    /// macOS-style bar across the top with the clock and status items.
    pub menu_bar: bool,
    /// Keep the menu bar off screen until the pointer touches the top edge.
    pub menu_bar_auto_hide: bool,
    /// Show supported AI providers' plan usage in the menu bar.
    pub ai_usage: bool,
    /// The dot under apps that have windows open.
    pub show_indicators: bool,
    /// The section of recently used apps that are not pinned.
    pub show_recents: bool,
    /// Icons bounce while the app they open is starting.
    pub bounce_on_open: bool,
    /// Settings checks the release feed for a newer version when it opens. The
    /// only network access in Docklume, so it can be turned off.
    pub check_updates: bool,
    pub language: Language,
    /// Look of the Settings window: "system" (follow Windows), "light" or "dark".
    pub settings_theme: String,
    /// Gap between the dock and the screen edge, in logical pixels. 0 puts
    /// the dock flush against the edge.
    pub edge_gap: u32,
    /// Space above and below the icons, in logical pixels: sets the dock's
    /// height (bar thickness) together with `icon_size`.
    pub dock_padding: u32,
    /// Clicks on the empty parts of the dock (padding and gaps between icons)
    /// go to the window underneath instead of the dock.
    pub click_through: bool,
    /// A bar of the dock's colour across the whole edge, as deep as the space
    /// the dock reserves, so the wallpaper does not show beside the dock.
    pub full_bar: bool,
    /// Theme picked in the Themes gallery; empty for none. Informational:
    /// the theme's values are written into `appearance` and `style`.
    pub theme: String,
    /// Advanced look: tint, border, indicator, spacing.
    pub style: DockStyle,
    /// Custom icons, keyed by the dock's app id (path, AUMID or shell
    /// parsing name). Values are image files (PNG or ICNS) inside
    /// [`icons_folder`].
    pub icon_overrides: BTreeMap<String, String>,
    /// The Dynamic Island renderer. Off, it is never started, whatever
    /// modules are on. On by default, as before this switch existed.
    pub island_enabled: bool,
    /// The main dock. Off, only the Dynamic Island shows and the Windows
    /// taskbar comes back; the island must then be on (see `sanitized`).
    /// On by default.
    pub dock_enabled: bool,
    /// The collapsed island shows the live Wi-Fi signal beside the clock.
    /// Off by default.
    pub island_wifi: bool,
    /// The collapsed island shows the live battery level beside the clock, on
    /// computers with a battery. Off by default.
    pub island_pill_battery: bool,
    /// The collapsed island shows the live download and upload speed, after
    /// the Wi-Fi signal. Off by default.
    pub island_net_speed: bool,
    /// Optional extra dock on the left or right edge, shown only while the
    /// desktop is in front.
    pub second_dock: SecondDock,
    /// The system tray section at the end of the main dock.
    pub system_tray: SystemTray,
    /// The Start button at the beginning of the main dock. On by default.
    pub show_start: bool,
    /// Live previews of an app's windows while the pointer rests on its icon.
    pub window_previews: bool,
    /// A click on an app with two or more windows shows their previews side
    /// by side to pick one (on by default), as on the Windows taskbar.
    pub click_shows_windows: bool,
    /// The collapsed island shows the weather next to the clock (when Weather
    /// is on). On by default, as before this switch existed.
    pub island_pill_weather: bool,
    /// The Hardware Monitor page of the expanded island. Off by default.
    pub island_hardware: bool,
    /// The wide Performance pill (FPS, CPU, RAM, GPU, disk) in place of the
    /// idle clock. Off by default.
    pub island_performance: bool,
    /// The FPS card of the Performance pill.
    pub island_performance_fps: bool,
    /// New notifications show on the Dynamic Island as a short banner, the
    /// same ones the tray's notification list keeps. On by default.
    pub island_notifications: bool,
    /// No notification banners while Focus or Do not disturb is on. On by
    /// default.
    pub notification_focus: bool,
    /// Island banners show the notification's text; off, only the app's
    /// name and "New notification". On by default.
    pub notification_contents: bool,
    /// Notification card style: "match" (the island's own look), "dark" or "light".
    #[serde(default = "default_notification_style")]
    pub notification_style: String,
    /// A slow, soft glow pulses around the Dynamic Island while a
    /// notification banner is up. On by default.
    pub island_notification_flash: bool,
    /// While Docklume shows notifications on the Dynamic Island, Windows' own
    /// pop-up banners are turned off per app (they still go to the
    /// notification center). On by default, so nothing shows twice; turning
    /// it off, quitting the dock or uninstalling puts every app's banner
    /// setting back.
    pub hide_windows_banners: bool,
    /// Speed of the dock's animations (magnification, hiding, the window
    /// genie), in percent: 100 is the macOS feel, 50 half as fast, 200
    /// twice as fast.
    pub animation_speed: u32,
    /// The dock icon of an app with unseen notifications (and the tray's
    /// bell) glows with a slow, soft pulse until they are seen. On by default.
    pub dock_notification_flash: bool,
    /// The clock widget on the desktop (above the wallpaper, below windows).
    pub desk_clock: DeskClock,
    /// Docklume features used with the Windows taskbar, while the dock is off.
    pub windows_taskbar: WindowsTaskbar,
    pub brightness_icon: BrightnessIcon,
}

/// The brightness icon in the Windows notification area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrightnessIcon {
    /// Shown on PCs without a battery, whose keyboards have no brightness keys.
    #[default]
    Auto,
    On,
    Off,
}

/// Extras for the Windows taskbar. They work only while the dock is off
/// (`dock_enabled == false`), and all are off by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowsTaskbar {
    /// The custom icons (`icon_overrides`) also replace the icons of apps
    /// pinned to the Windows taskbar.
    pub icons: bool,
    /// Icons under the pointer grow above the Windows taskbar, like the dock's.
    pub animation: bool,
    /// Size of the icon under the pointer, in percent of its size at rest.
    pub zoom: u32,
    /// The Windows taskbar was chosen with the island off. Keeps the dock off
    /// with no option on; settings open from the Start menu.
    pub enabled: bool,
    /// Height of the Windows 11 taskbar (Windows' own TaskbarSi).
    pub height: TaskbarHeight,
}

impl Default for WindowsTaskbar {
    fn default() -> Self {
        Self { icons: false, animation: false, zoom: 170, enabled: false, height: TaskbarHeight::Windows }
    }
}

impl WindowsTaskbar {
    #[must_use]
    pub fn any(&self) -> bool {
        self.enabled || self.icons || self.animation
    }
}

/// Height of the Windows 11 taskbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarHeight {
    /// As Windows has it; Docklume changes nothing.
    #[default]
    Windows,
    Small,
    Normal,
    Large,
}

impl TaskbarHeight {
    /// The TaskbarSi value, or `None` to leave Windows' own.
    #[must_use]
    pub fn si(self) -> Option<u32> {
        match self {
            Self::Windows => None,
            Self::Small => Some(0),
            Self::Normal => Some(1),
            Self::Large => Some(2),
        }
    }
}

/// Look of the desktop clock widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockStyle {
    /// Large digital time with the weekday, month and day above it.
    #[default]
    Digital,
    /// Hours, minutes and the date in separate rounded tiles.
    Tiles,
    /// A round watch face with hands.
    Analog,
    /// The time inside rings that fill with the hours, minutes and seconds.
    Rings,
}

/// The desktop clock widget. Off by default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeskClock {
    pub enabled: bool,
    pub style: ClockStyle,
    /// Size in percent of the default size (50 to 250).
    pub scale: u32,
    /// 24-hour time instead of 12-hour time with AM/PM.
    pub hour24: bool,
    /// Show seconds (second hand, seconds ring or seconds digits).
    pub seconds: bool,
    /// Light text for dark wallpapers (`true`) or dark text for light ones.
    pub light: bool,
    /// Accent colour (`#RRGGBB`) for the second hand, rings and tile marks.
    pub accent: String,
    /// Opacity of the whole widget in percent (20 to 100).
    pub opacity: u32,
    /// Locked widgets cannot be dragged and let clicks through.
    pub locked: bool,
    /// Top-left corner in screen pixels; `None` puts it at the top right of
    /// the primary screen.
    pub x: Option<i32>,
    pub y: Option<i32>,
}

impl Default for DeskClock {
    fn default() -> Self {
        Self {
            enabled: false,
            style: ClockStyle::Digital,
            scale: 100,
            hour24: false,
            seconds: false,
            light: true,
            accent: "#FF9F0A".into(),
            opacity: 100,
            locked: false,
            x: None,
            y: None,
        }
    }
}

/// The system tray section at the right (or bottom) end of the main dock,
/// after a divider: the notification area's hidden icons, the network and
/// the volume. Each item is switched on its own;
/// all are on by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SystemTray {
    /// The "^" button that opens the notification area's hidden icons.
    pub overflow: bool,
    /// The network status; a click opens the network panel.
    pub network: bool,
    /// The volume; a click opens the sound panel, scrolling changes it.
    pub volume: bool,
    /// The live battery level, on computers with a battery; a click opens
    /// Quick Settings.
    pub battery: bool,
    /// The Quick Settings button; a click opens the Quick Settings panel.
    pub quick_settings: bool,
    /// The notification bell next to the volume; a click opens the list of
    /// recent notifications. A dot on it marks notifications not seen yet.
    pub notifications: bool,
}

impl Default for SystemTray {
    fn default() -> Self {
        Self {
            overflow: true,
            network: true,
            volume: true,
            battery: true,
            quick_settings: true,
            notifications: true,
        }
    }
}

impl SystemTray {
    /// Whether the tray section (divider included) shows at all.
    #[must_use]
    pub fn any(&self) -> bool {
        self.overflow
            || self.network
            || self.volume
            || self.battery
            || self.quick_settings
            || self.notifications
    }
}

/// Edge of the optional side dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

/// The optional second dock. It has its own pinned apps and uses the main
/// dock's size, spacing and look, turned vertical. It never reserves screen
/// space: it overlays the desktop edge and hides while app windows are in use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SecondDock {
    pub enabled: bool,
    pub side: Side,
    /// App ids pinned to the side dock, in order. An app is pinned to one
    /// dock or the other, never both.
    pub pinned: Vec<String>,
    /// Looks like the main dock (on by default). Off, the side dock uses the
    /// look below: a theme from the gallery or its own custom style.
    pub follow_main: bool,
    /// The gallery theme last applied to the side dock; empty when custom.
    pub theme: String,
    pub appearance: Appearance,
    pub style: DockStyle,
    pub icon_size: u32,
    pub dock_padding: u32,
    /// Icon size, padding and spacing of its own while it follows the main
    /// dock's theme. Off, it uses the main dock's (as before 1.1.6).
    pub own_size: bool,
    /// Gap from the screen edge; `None` uses the main dock's.
    pub edge_gap: Option<u32>,
    /// Magnification of its own; `None` follows the main dock's.
    pub magnification: Option<bool>,
    pub magnified_size: Option<u32>,
    /// Slides away to its edge until the pointer reaches the edge.
    pub auto_hide: bool,
    /// Marks under open apps; `None` follows the main dock's.
    pub show_indicators: Option<bool>,
    /// Speed of its animations in percent; `None` follows the main dock's.
    pub animation_speed: Option<u32>,
    /// Icons bounce when their app opens; `None` follows the main dock's.
    pub bounce_on_open: Option<bool>,
}

impl Default for SecondDock {
    fn default() -> Self {
        Self {
            enabled: false,
            side: Side::default(),
            pinned: Vec::new(),
            follow_main: true,
            theme: String::new(),
            appearance: Appearance::default(),
            style: DockStyle::default(),
            icon_size: 48,
            dock_padding: 9,
            own_size: false,
            edge_gap: None,
            magnification: None,
            magnified_size: None,
            auto_hide: false,
            show_indicators: None,
            animation_speed: None,
            bounce_on_open: None,
        }
    }
}

impl SecondDock {
    /// The edge the side dock uses: the one chosen, or the opposite one when
    /// the main dock is on and already sits there. With the main dock off
    /// (the Windows taskbar in its place) every edge is free.
    #[must_use]
    pub fn edge(&self, main: DockPosition, main_on: bool) -> DockPosition {
        let wanted = match self.side {
            Side::Left => DockPosition::Left,
            Side::Right => DockPosition::Right,
            Side::Top => DockPosition::Top,
            Side::Bottom => DockPosition::Bottom,
        };
        if !main_on || wanted != main {
            return wanted;
        }
        match wanted {
            DockPosition::Left => DockPosition::Right,
            DockPosition::Right => DockPosition::Left,
            DockPosition::Top => DockPosition::Bottom,
            DockPosition::Bottom => DockPosition::Top,
        }
    }
}

/// Moves `id` from the main dock's pins to the side dock's (at the end).
pub fn move_to_side_dock(config: &mut Config, id: &str) {
    config.pinned.retain(|pin| pin != id);
    if !config.second_dock.pinned.iter().any(|pin| pin == id) {
        config.second_dock.pinned.push(id.to_owned());
    }
}

/// Moves `id` from the side dock's pins to the main dock's (at the end).
pub fn move_to_main_dock(config: &mut Config, id: &str) {
    config.second_dock.pinned.retain(|pin| pin != id);
    if !config.pinned.iter().any(|pin| pin == id) {
        config.pinned.push(id.to_owned());
    }
}

/// Border drawn around the dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BorderStyle {
    /// The soft light rim of the default glass look.
    #[default]
    Glass,
    /// A solid line in `border_color`.
    Solid,
    /// No border.
    None,
}

/// Mark under apps with open windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndicatorStyle {
    #[default]
    Dot,
    /// A short horizontal line.
    Bar,
    /// A wide line under the whole icon.
    Line,
}

/// Custom style values. Colors are `#RRGGBB` or `#RRGGBBAA`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DockStyle {
    /// Replaces the palette's background color when set.
    pub tint_color: Option<String>,
    /// Blur what is behind the dock. Off, a transparent dock shows the
    /// desktop through it unblurred.
    pub blur: bool,
    pub border: BorderStyle,
    pub border_color: String,
    /// Border thickness in logical pixels.
    pub border_width: u32,
    /// The soft highlight across the top half of the dock.
    pub sheen: bool,
    pub indicator: IndicatorStyle,
    /// Replaces the theme's indicator color when set.
    pub indicator_color: Option<String>,
    /// Opacity of the open-app indicator, in percent (10–100). The colour
    /// itself stays a single solid tone.
    pub indicator_opacity: u32,
    /// Space between icons, in logical pixels.
    pub icon_gap: u32,
}

impl Default for DockStyle {
    fn default() -> Self {
        Self {
            tint_color: None,
            blur: true,
            border: BorderStyle::Glass,
            border_color: "#FFFFFF40".into(),
            border_width: 1,
            sheen: true,
            indicator: IndicatorStyle::Dot,
            indicator_color: None,
            indicator_opacity: 100,
            icon_gap: 12,
        }
    }
}

pub const EDGE_GAP_RANGE: (u32, u32) = (0, 48);
pub const DOCK_PADDING_RANGE: (u32, u32) = (2, 32);
pub const ICON_GAP_RANGE: (u32, u32) = (0, 32);
pub const BORDER_WIDTH_RANGE: (u32, u32) = (1, 4);
pub const INDICATOR_OPACITY_RANGE: (u32, u32) = (10, 100);

/// Parses `#RRGGBB` or `#RRGGBBAA` into `(r, g, b, a)`.
#[must_use]
pub fn parse_color(text: &str) -> Option<(u8, u8, u8, u8)> {
    let hex = text.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some((byte(0)?, byte(2)?, byte(4)?, alpha))
}

impl DockStyle {
    fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        self.tint_color = self.tint_color.filter(|c| parse_color(c).is_some());
        self.indicator_color = self.indicator_color.filter(|c| parse_color(c).is_some());
        if parse_color(&self.border_color).is_none() {
            self.border_color = defaults.border_color;
        }
        self.border_width = self
            .border_width
            .clamp(BORDER_WIDTH_RANGE.0, BORDER_WIDTH_RANGE.1);
        self.icon_gap = self.icon_gap.clamp(ICON_GAP_RANGE.0, ICON_GAP_RANGE.1);
        self.indicator_opacity = self
            .indicator_opacity
            .clamp(INDICATOR_OPACITY_RANGE.0, INDICATOR_OPACITY_RANGE.1);
        self
    }
}

/// Folder holding the custom icons picked in Settings.
#[must_use]
pub fn icons_folder() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default())
        .join("Docklume")
        .join("icons")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the Windows display language.
    #[default]
    Auto,
    Es,
    En,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockPosition {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}
impl DockPosition {
    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// Maps a bottom-oriented logical dock into the selected edge, keeping icons upright.
    pub fn point(self, x: f32, y: f32, h: f32) -> (f32, f32) {
        match self {
            Self::Bottom => (x, y),
            Self::Top => (x, h - y),
            Self::Left => (h - y, x),
            Self::Right => (y, x),
        }
    }
    pub fn inverse(self, x: f32, y: f32, h: f32) -> (f32, f32) {
        match self {
            Self::Bottom => (x, y),
            Self::Top => (x, h - y),
            Self::Left => (y, h - x),
            Self::Right => (y, x),
        }
    }
    pub fn rect(self, x: f32, y: f32, w: f32, h: f32, depth: f32) -> (f32, f32, f32, f32) {
        let a = self.point(x, y, depth);
        let b = self.point(x + w, y + h, depth);
        (
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs(),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    #[default]
    System,
    Light,
    Dark,
    Midnight,
    Obsidian,
    Graphite,
    Slate,
    Nord,
    Evergreen,
    Espresso,
    Plum,
    Porcelain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    pub palette: Palette,
    pub transparency: bool,
    pub opacity: u32,
    pub roundness: u32,
    pub shadow: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            palette: Palette::System,
            transparency: true,
            opacity: 32,
            roundness: 36,
            shadow: true,
        }
    }
}
// Palette backgrounds ported from Dynamic Island for Windows 1.4.0,
// Copyright (c) 2026 devcode90, MIT; see third-party/windhawk-mods.
impl Palette {
    pub fn background(self) -> Option<(u8,u8,u8)> {
        match self {
            Self::Obsidian=>Some((8,8,10)), Self::Graphite=>Some((28,28,30)),
            Self::Slate=>Some((17,23,33)), Self::Nord=>Some((46,52,64)),
            Self::Evergreen=>Some((12,21,18)), Self::Espresso=>Some((26,21,18)),
            Self::Plum=>Some((22,17,28)), Self::Porcelain=>Some((245,246,248)), _=>None,
        }
    }
}
pub const ICON_SIZE_RANGE: (u32, u32) = (24, 128);
pub const MAX_MAGNIFIED_SIZE: u32 = 160;

impl Config {
    /// Brings settings saved by an older version up to date, once.
    fn migrated(mut self) -> Self {
        if self.version < 2 {
            // Off was only the old default: each notification showed twice.
            self.hide_windows_banners = true;
        }
        self
    }

    /// Brings out-of-range values (a hand-edited file) back into range.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        // Whatever is kept from here on was chosen with this version's defaults.
        self.version = CURRENT_VERSION;
        self.appearance.opacity = self.appearance.opacity.clamp(0, 100);
        self.appearance.roundness = self.appearance.roundness.clamp(0, 50);
        self.weather_latitude = self
            .weather_latitude
            .filter(|v| (-90000..=90000).contains(v));
        self.weather_longitude = self
            .weather_longitude
            .filter(|v| (-180000..=180000).contains(v));
        self.island_scale=self.island_scale.clamp(70,160);
        // Something must stay on screen: with both off, the dock comes back.
        if !self.dock_enabled
            && !self.island_enabled
            && !self.windows_taskbar.any()
            && !self.desk_clock.enabled
        {
            self.dock_enabled = true;
        }
        if !["top-center","top-left","top-right","bottom-center","bottom-left","bottom-right"].contains(&self.island_position.as_str()) {self.island_position="top-center".into();}
        self.language = Language::En;
        if !["system", "light", "dark"].contains(&self.settings_theme.as_str()) {
            self.settings_theme = "system".into();
        }
        self.menu_bar = false;
        self.ai_usage = false;
        self.check_updates = false;
        self.notification_seconds = self.notification_seconds.clamp(3, 15);
        self.animation_speed = self.animation_speed.clamp(50, 200);
        self.windows_taskbar.zoom = self.windows_taskbar.zoom.clamp(105, 220);
        self.desk_clock.scale = self.desk_clock.scale.clamp(50, 250);
        self.desk_clock.opacity = self.desk_clock.opacity.clamp(20, 100);
        if parse_color(&self.desk_clock.accent).is_none() {
            self.desk_clock.accent = DeskClock::default().accent;
        }
        self.icon_size = self.icon_size.clamp(ICON_SIZE_RANGE.0, ICON_SIZE_RANGE.1);
        self.magnified_size = self
            .magnified_size
            .clamp(self.icon_size, MAX_MAGNIFIED_SIZE);
        self.edge_gap = self.edge_gap.clamp(EDGE_GAP_RANGE.0, EDGE_GAP_RANGE.1);
        self.dock_padding = self
            .dock_padding
            .clamp(DOCK_PADDING_RANGE.0, DOCK_PADDING_RANGE.1);
        self.style = self.style.sanitized();
        self.icon_overrides
            .retain(|id, file| !id.is_empty() && !file.is_empty());
        // Side pins: no empties, no duplicates, none also on the main dock.
        let mut seen = std::collections::BTreeSet::new();
        let main = &self.pinned;
        self.second_dock
            .pinned
            .retain(|id| !id.is_empty() && !main.contains(id) && seen.insert(id.clone()));
        let side = &mut self.second_dock;
        side.appearance.opacity = side.appearance.opacity.clamp(0, 100);
        side.appearance.roundness = side.appearance.roundness.clamp(0, 50);
        side.icon_size = side.icon_size.clamp(ICON_SIZE_RANGE.0, ICON_SIZE_RANGE.1);
        side.dock_padding = side.dock_padding.clamp(DOCK_PADDING_RANGE.0, DOCK_PADDING_RANGE.1);
        side.edge_gap = side.edge_gap.map(|gap| gap.clamp(EDGE_GAP_RANGE.0, EDGE_GAP_RANGE.1));
        side.animation_speed = side.animation_speed.map(|speed| speed.clamp(50, 200));
        let floor = if side.follow_main && !side.own_size { self.icon_size } else { side.icon_size };
        side.magnified_size = side.magnified_size.map(|size| size.clamp(floor, MAX_MAGNIFIED_SIZE.max(floor)));
        side.style = std::mem::take(&mut side.style).sanitized();
        self
    }

    /// Scale of the icon under the cursor (1.0 = no magnification).
    #[must_use]
    pub fn max_scale(&self) -> f32 {
        if self.magnification && !self.reduced_motion {
            self.magnified_size as f32 / self.icon_size as f32
        } else {
            1.0
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            position: DockPosition::Bottom,
            appearance: Appearance::default(),
            status_clipboard:false,
            island_position:"top-center".into(),
            island_scale:100,
            island_expand_hover:true,
            island_auto_hide:false,
            status_battery: false,
            status_volume: false,
            status_media: false,
            status_weather: false,
            weather_latitude: None,
            weather_longitude: None,
            notifications: false,
            notification_preview: false,
            notification_seconds: 5,
            reduced_motion: false,
            version: CURRENT_VERSION,
            pinned: Vec::new(),
            recent: Vec::new(),
            taskbar_pins: None,
            auto_hide: false,
            icon_size: 48,
            magnification: true,
            magnified_size: 77,
            genie: true,
            show_minimized: false,
            menu_bar: false,
            menu_bar_auto_hide: false,
            ai_usage: false,
            show_indicators: true,
            show_recents: true,
            bounce_on_open: true,
            check_updates: false,
            language: Language::En,
            settings_theme: "system".into(),
            edge_gap: 0,
            dock_padding: 9,
            click_through: false,
            full_bar: true,
            theme: String::new(),
            style: DockStyle::default(),
            icon_overrides: BTreeMap::new(),
            island_enabled: true,
            dock_enabled: true,
            island_wifi: false,
            island_pill_battery: false,
            island_net_speed: false,
            second_dock: SecondDock::default(),
            system_tray: SystemTray::default(),
            show_start: true,
            window_previews: true,
            click_shows_windows: true,
            island_pill_weather: true,
            island_hardware: false,
            island_performance: false,
            island_performance_fps: true,
            island_notifications: true,
            notification_focus: true,
            notification_contents: true,
            notification_style: default_notification_style(),
            island_notification_flash: true,
            hide_windows_banners: true,
            animation_speed: 100,
            dock_notification_flash: true,
            desk_clock: DeskClock::default(),
            windows_taskbar: WindowsTaskbar::default(),
            brightness_icon: BrightnessIcon::default(),
        }
    }
}

/// Moves the settings folder from before the app was renamed to Docklume.
pub fn migrate_legacy_folder() {}

#[must_use]
pub fn default_path() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default())
        .join("Docklume")
        .join("config.json")
}

/// Repeats a file operation that fails because another program (an antivirus,
/// a backup, the other Docklume process) has the file open for a moment.
pub fn retry_busy<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
    const BUSY: [i32; 3] = [5, 32, 33];
    const TRIES: u32 = 10;
    for _ in 1..TRIES {
        match action() {
            Err(error) if error.raw_os_error().is_some_and(|code| BUSY.contains(&code)) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            result => return result,
        }
    }
    action()
}

/// Reads the configuration. Returns `Ok(None)` if the file does not exist yet.
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError> {
    let text = match retry_busy(|| fs::read_to_string(path)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    serde_json::from_str(&text)
        .map(|config: Config| Some(config.migrated().sanitized()))
        .map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })
}

/// Saves the configuration atomically by writing a temporary file and renaming
/// it, so an interrupted write cannot leave a truncated file.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let io_error = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(io_error)?;
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temporary = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let text = serde_json::to_string_pretty(config)?;
    let result = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        // On the disk before it replaces the old file: a power cut in between
        // would otherwise leave an empty one.
        file.sync_all()?;
        drop(file);
        retry_busy(|| fs::rename(&temporary, path))
    })()
    .map_err(io_error);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Serializes read/modify/write across the dock and settings processes.
pub fn update(path: &Path, change: impl FnOnce(Config) -> Config) -> Result<Config, ConfigError> {
    let io_error = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_error)?;
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(io_error)?;
    lock.lock().map_err(io_error)?;
    let result = (|| {
        let config = change(load(path)?.unwrap_or_default()).sanitized();
        save(path, &config)?;
        Ok(config)
    })();
    // Closing the file releases the OS lock, including on an error or panic.
    drop(lock);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_busy_for_a_moment_is_tried_again() {
        let mut tries = 0;
        let result = retry_busy(|| {
            tries += 1;
            if tries < 3 { Err(io::Error::from_raw_os_error(32)) } else { Ok(tries) }
        });
        assert_eq!(result.ok(), Some(3));
        // A missing file is an answer, not a busy one.
        let mut tries = 0;
        let missing: io::Result<()> = retry_busy(|| {
            tries += 1;
            Err(io::Error::from_raw_os_error(2))
        });
        assert!(missing.is_err());
        assert_eq!(tries, 1);
    }

    #[test]
    fn appearance_and_location_are_sanitized() {
        let config = Config {
            appearance: Appearance {
                opacity: 900,
                roundness: 99,
                ..Appearance::default()
            },
            weather_latitude: Some(90001),
            weather_longitude: Some(-180001),
            ..Config::default()
        }
        .sanitized();
        assert_eq!(config.appearance.opacity, 100);
        assert_eq!(config.appearance.roundness, 50);
        assert_eq!(config.weather_latitude, None);
        assert_eq!(config.weather_longitude, None);
        let valid = Config {
            weather_latitude: Some(0),
            weather_longitude: Some(180000),
            ..Config::default()
        }
        .sanitized();
        assert_eq!(valid.weather_latitude, Some(0));
        assert_eq!(valid.weather_longitude, Some(180000));
    }
    #[test]
    fn optional_panel_is_off_for_existing_configs() {
        let config: Config = serde_json::from_str(r#"{"iconSize":64}"#).unwrap();
        assert!(
            !config.status_battery
                && !config.status_volume
                && !config.status_media
                && !config.status_weather
        );
        assert_eq!(config.appearance, Appearance::default());
        assert_eq!(config.weather_latitude, None);
    }
    fn scratch(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("docklume-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder.join("config.json")
    }

    #[test]
    fn load_should_return_none_when_file_is_missing() {
        assert_eq!(load(&scratch("missing")).ok(), Some(None));
    }

    #[test]
    fn save_then_load_should_round_trip() {
        let path = scratch("round-trip");
        let config = Config {
            pinned: vec!["explorer".into()],
            ..Config::default()
        };
        save(&path, &config).ok();
        assert_eq!(load(&path).ok(), Some(Some(config)));
    }

    #[test]
    fn load_should_fill_missing_fields_with_defaults() {
        let path = scratch("partial");
        save(&path, &Config::default()).ok();
        fs::write(&path, "{}").ok();
        assert_eq!(load(&path).ok(), Some(Some(Config::default())));
    }

    #[test]
    fn load_should_give_older_files_the_new_behavior_defaults() {
        let path = scratch("before-behavior");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"version":1,"iconSize":56}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(config.icon_size, 56);
        assert!(config.show_indicators && config.show_recents && config.bounce_on_open);
        assert!(!config.check_updates);
        assert!(!config.ai_usage);
        assert!(!config.show_minimized);
    }

    #[test]
    fn load_should_read_show_minimized() {
        let path = scratch("show-minimized");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"showMinimized":true}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(config.show_minimized);
    }

    #[test]
    fn load_should_read_turned_off_update_checks() {
        let path = scratch("no-update-checks");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"checkUpdates":false}"#).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(!config.check_updates);
    }

    #[test]
    fn load_should_read_the_behavior_settings() {
        let path = scratch("behavior");
        save(&path, &Config::default()).ok();
        fs::write(
            &path,
            r#"{"activeAppClick":"nothing","showRecents":false,"bounceOnOpen":false}"#,
        )
        .ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(!config.show_recents && !config.bounce_on_open);
    }

    #[test]
    fn load_should_fail_on_invalid_json() {
        let path = scratch("invalid");
        save(&path, &Config::default()).ok();
        fs::write(&path, "esto no es json").ok();
        assert!(matches!(load(&path), Err(ConfigError::Parse { .. })));
    }

    #[test]
    fn sanitized_should_clamp_icon_size() {
        let config = Config {
            icon_size: 500,
            ..Config::default()
        };
        assert_eq!(config.sanitized().icon_size, ICON_SIZE_RANGE.1);
    }

    #[test]
    fn sanitized_should_never_magnify_below_the_icon_size() {
        let config = Config {
            icon_size: 80,
            magnified_size: 40,
            ..Config::default()
        };
        assert_eq!(config.sanitized().magnified_size, 80);
    }

    #[test]
    fn max_scale_should_be_one_when_magnification_is_off() {
        let config = Config {
            magnification: false,
            ..Config::default()
        };
        assert_eq!(config.max_scale(), 1.0);
    }

    #[test]
    fn genie_should_be_on_by_default() {
        assert!(Config::default().genie);
    }

    #[test]
    fn load_should_give_0_2_2_files_the_new_defaults() {
        let path = scratch("from-0-2-2");
        save(&path, &Config::default()).ok();
        fs::write(
            &path,
            r#"{"version":1,"position":"bottom","iconSize":56,"magnifiedSize":90,
                "appearance":{"palette":"obsidian","transparency":false,"opacity":100,"roundness":50,"shadow":true},
                "pinned":["a"],"recent":[],"autoHide":false}"#,
        )
        .ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert_eq!(config.icon_size, 56);
        assert_eq!(config.appearance.palette, Palette::Obsidian);
        assert_eq!(config.edge_gap, 0);
        assert_eq!(config.dock_padding, 9);
        assert!(!config.click_through);
        assert_eq!(config.theme, "");
        assert_eq!(config.style, DockStyle::default());
        assert!(config.icon_overrides.is_empty());
        assert!(config.island_enabled);
        assert_eq!(config.second_dock, SecondDock::default());
        assert!(!config.second_dock.enabled);
    }

    #[test]
    fn new_switches_keep_an_older_config_as_it_was() {
        // A 0.2.3 config: everything it had stays, the new switches get their
        // defaults, and the Start button keeps showing.
        let old: Config = serde_json::from_str(
            r#"{"iconSize":56,"pinned":["a"],"iconOverrides":{"a":"a.png"},"systemTray":{"volume":false}}"#,
        )
        .unwrap_or_default();
        assert_eq!(old.icon_size, 56);
        assert_eq!(old.pinned, ["a"]);
        assert_eq!(old.icon_overrides.get("a").map(String::as_str), Some("a.png"));
        assert!(!old.system_tray.volume && old.system_tray.quick_settings);
        assert!(old.show_start && old.window_previews && old.island_pill_weather);
        assert!(old.click_shows_windows && old.second_dock.follow_main);
        assert!(old.system_tray.notifications && old.island_notifications && old.notification_focus);
        assert!(old.island_notification_flash && old.dock_notification_flash);
        assert!(!old.island_hardware && !old.island_performance);
        let hidden: Config = serde_json::from_str(r#"{"showStart":false}"#).unwrap_or_default();
        assert!(!hidden.show_start);
    }

    #[test]
    fn system_tray_should_default_on_and_switch_each_item() {
        let config = Config::default();
        assert_eq!(config.system_tray, SystemTray::default());
        assert!(config.system_tray.any());
        assert!(config.system_tray.overflow);
        assert!(config.system_tray.network && config.system_tray.volume);
        // A config written before the tray existed gets all of it.
        let old: Config = serde_json::from_str(r#"{"iconSize":48}"#).unwrap_or_default();
        assert_eq!(old.system_tray, SystemTray::default());
        // One item off leaves the others on.
        let some: Config =
            serde_json::from_str(r#"{"systemTray":{"volume":false}}"#).unwrap_or_default();
        assert!(!some.system_tray.volume && some.system_tray.network);
        assert!(some.system_tray.any());
        let none: Config = serde_json::from_str(
            r#"{"systemTray":{"overflow":false,"network":false,"volume":false,"battery":false,"quickSettings":false,"notifications":false}}"#,
        )
        .unwrap_or_default();
        assert!(!none.system_tray.any());
    }

    #[test]
    fn island_switch_should_round_trip_and_default_on() {
        let off: Config = serde_json::from_str(r#"{"islandEnabled":false}"#).unwrap_or_default();
        assert!(!off.island_enabled);
        let old: Config = serde_json::from_str(r#"{"iconSize":48}"#).unwrap_or_default();
        assert!(old.island_enabled);
    }

    #[test]
    fn dock_switch_should_default_on_and_keep_something_on_screen() {
        let old: Config = serde_json::from_str(r#"{"iconSize":48}"#).unwrap_or_default();
        assert!(old.dock_enabled && !old.island_wifi && !old.island_pill_battery);
        assert!(!old.island_net_speed);
        assert!(old.system_tray.battery);
        let island_only: Config =
            serde_json::from_str(r#"{"dockEnabled":false}"#).unwrap_or_default();
        let island_only = island_only.sanitized();
        assert!(!island_only.dock_enabled && island_only.island_enabled);
        let nothing: Config =
            serde_json::from_str(r#"{"dockEnabled":false,"islandEnabled":false}"#)
                .unwrap_or_default();
        let nothing = nothing.sanitized();
        assert!(nothing.dock_enabled && !nothing.island_enabled);
    }

    #[test]
    fn an_old_config_with_retired_options_should_still_load() {
        let old: Config = serde_json::from_str(r#"{"statusClock":false,"islandNetSpeed":true}"#).unwrap_or_default();
        assert!(old.island_net_speed && old.sanitized().island_enabled);
    }

    #[test]
    fn side_dock_follows_the_main_dock_unless_told_otherwise() {
        let old: Config = serde_json::from_str(
            r#"{"secondDock":{"enabled":true,"side":"right","pinned":["a"]}}"#,
        )
        .unwrap_or_default();
        assert!(old.second_dock.follow_main);
        assert_eq!(old.second_dock.pinned, vec!["a".to_string()]);
        let custom: Config = serde_json::from_str(
            r##"{"secondDock":{"enabled":true,"followMain":false,"iconSize":40,"style":{"tintColor":"#223344"},"appearance":{"opacity":70,"roundness":20}}}"##,
        )
        .unwrap_or_default();
        let side = custom.sanitized().second_dock;
        assert!(!side.follow_main);
        assert_eq!(side.icon_size, 40);
        assert_eq!(side.style.tint_color.as_deref(), Some("#223344"));
        assert_eq!(side.appearance.opacity, 70);
    }

    #[test]
    fn second_dock_should_parse_and_pick_a_free_edge() {
        let config: Config = serde_json::from_str(
            r#"{"secondDock":{"enabled":true,"side":"right","pinned":["a","b"]}}"#,
        )
        .unwrap_or_default();
        assert!(config.second_dock.enabled);
        assert_eq!(config.second_dock.side, Side::Right);
        assert_eq!(config.second_dock.edge(DockPosition::Bottom, true), DockPosition::Right);
        assert_eq!(config.second_dock.edge(DockPosition::Right, true), DockPosition::Left);
        let left = SecondDock { side: Side::Left, ..SecondDock::default() };
        assert_eq!(left.edge(DockPosition::Top, true), DockPosition::Left);
        assert_eq!(left.edge(DockPosition::Left, true), DockPosition::Right);
    }

    #[test]
    fn moving_apps_should_keep_each_pin_on_one_dock() {
        let mut config = Config {
            pinned: vec!["a".into(), "b".into()],
            ..Config::default()
        };
        move_to_side_dock(&mut config, "a");
        move_to_side_dock(&mut config, "a");
        assert_eq!(config.pinned, ["b"]);
        assert_eq!(config.second_dock.pinned, ["a"]);
        move_to_main_dock(&mut config, "a");
        assert_eq!(config.pinned, ["b", "a"]);
        assert!(config.second_dock.pinned.is_empty());
    }

    #[test]
    fn sanitized_should_drop_side_pins_that_are_also_main_pins() {
        let config = Config {
            pinned: vec!["a".into()],
            second_dock: SecondDock {
                pinned: vec!["a".into(), "b".into(), "b".into(), String::new()],
                ..SecondDock::default()
            },
            ..Config::default()
        }
        .sanitized();
        assert_eq!(config.second_dock.pinned, ["b"]);
    }

    #[test]
    fn side_dock_new_options_should_default_to_following_the_main_dock() {
        let old: Config = serde_json::from_str(r#"{"secondDock":{"enabled":true,"side":"left"}}"#).unwrap_or_default();
        let side = old.second_dock;
        assert!(!side.own_size && !side.auto_hide);
        assert_eq!((side.edge_gap, side.magnification, side.magnified_size), (None, None, None));
        assert_eq!((side.show_indicators, side.animation_speed, side.bounce_on_open), (None, None, None));
    }

    #[test]
    fn side_dock_should_take_top_and_bottom_and_avoid_the_main_dock() {
        let config: Config = serde_json::from_str(r#"{"secondDock":{"enabled":true,"side":"bottom"}}"#).unwrap_or_default();
        assert_eq!(config.second_dock.side, Side::Bottom);
        // Main dock off (Windows taskbar): the chosen edge is free.
        assert_eq!(config.second_dock.edge(DockPosition::Bottom, false), DockPosition::Bottom);
        // Main dock on the same edge: the opposite one.
        assert_eq!(config.second_dock.edge(DockPosition::Bottom, true), DockPosition::Top);
        let top = SecondDock { side: Side::Top, ..SecondDock::default() };
        assert_eq!(top.edge(DockPosition::Top, true), DockPosition::Bottom);
        assert_eq!(top.edge(DockPosition::Bottom, true), DockPosition::Top);
    }

    #[test]
    fn side_dock_options_should_be_kept_in_range() {
        let config: Config = serde_json::from_str(
            r#"{"iconSize":48,"secondDock":{"followMain":false,"iconSize":60,"edgeGap":90,"animationSpeed":10,"magnifiedSize":30}}"#,
        )
        .unwrap_or_default();
        let side = config.sanitized().second_dock;
        assert_eq!(side.edge_gap, Some(EDGE_GAP_RANGE.1));
        assert_eq!(side.animation_speed, Some(50));
        assert_eq!(side.magnified_size, Some(60));
    }

    #[test]
    fn taskbar_height_should_default_and_reject_unknown_values() {
        assert_eq!(Config::default().windows_taskbar.height, TaskbarHeight::Windows);
        let old: Config = serde_json::from_str(r#"{"windowsTaskbar":{"icons":true}}"#).unwrap_or_default();
        assert_eq!(old.windows_taskbar.height, TaskbarHeight::Windows);
        let large: Config = serde_json::from_str(r#"{"windowsTaskbar":{"height":"large"}}"#).unwrap_or_default();
        assert_eq!(large.windows_taskbar.height.si(), Some(2));
        let bad: Config = serde_json::from_str(r#"{"windowsTaskbar":{"height":"huge"}}"#).unwrap_or_default();
        assert_eq!(bad.windows_taskbar.height, TaskbarHeight::Windows);
    }

    #[test]
    fn new_fields_should_round_trip() {
        let path = scratch("new-fields");
        let mut config = Config {
            edge_gap: 6,
            dock_padding: 14,
            click_through: true,
            theme: "aero-glass".into(),
            style: DockStyle {
                tint_color: Some("#112233".into()),
                blur: false,
                border: BorderStyle::Solid,
                border_color: "#FFFFFF80".into(),
                border_width: 2,
                sheen: false,
                indicator: IndicatorStyle::Line,
                indicator_color: Some("#33AAFFCC".into()),
                indicator_opacity: 60,
                icon_gap: 6,
            },
            ..Config::default()
        };
        config
            .icon_overrides
            .insert(r"C:\app.exe".into(), r"C:\icons\a.png".into());
        save(&path, &config).ok();
        assert_eq!(load(&path).ok(), Some(Some(config)));
    }

    #[test]
    fn sanitized_should_clamp_and_validate_the_new_fields() {
        let mut config = Config {
            edge_gap: 500,
            dock_padding: 0,
            style: DockStyle {
                tint_color: Some("red".into()),
                border_color: "#12".into(),
                border_width: 40,
                indicator_color: Some("#GGGGGG".into()),
                icon_gap: 99,
                ..DockStyle::default()
            },
            ..Config::default()
        };
        config.icon_overrides.insert(String::new(), "x".into());
        let config = config.sanitized();
        assert_eq!(config.edge_gap, EDGE_GAP_RANGE.1);
        assert_eq!(config.dock_padding, DOCK_PADDING_RANGE.0);
        assert_eq!(config.style.tint_color, None);
        assert_eq!(config.style.indicator_color, None);
        assert_eq!(config.style.border_color, DockStyle::default().border_color);
        assert_eq!(config.style.border_width, BORDER_WIDTH_RANGE.1);
        assert_eq!(config.style.icon_gap, ICON_GAP_RANGE.1);
        assert!(config.icon_overrides.is_empty());
    }

    #[test]
    fn parse_color_should_read_rgb_and_rgba() {
        assert_eq!(parse_color("#102030"), Some((16, 32, 48, 255)));
        assert_eq!(parse_color("#10203040"), Some((16, 32, 48, 64)));
        assert_eq!(parse_color("102030"), None);
        assert_eq!(parse_color("#1020"), None);
        assert_eq!(parse_color("#éé2030"), None);
    }

    #[test]
    fn windows_pop_ups_are_hidden_once_and_a_later_choice_is_kept() {
        assert!(Config::default().hide_windows_banners);
        let path = scratch("hide-pop-ups");
        // Before version 2 the switch was off for everyone who never saw it.
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"version":1,"hideWindowsBanners":false}"#).ok();
        let mut config = load(&path).ok().flatten().unwrap_or_default();
        assert!(config.hide_windows_banners);
        assert_eq!(config.version, CURRENT_VERSION);
        // Turned off after that, it stays off.
        config.hide_windows_banners = false;
        save(&path, &config).ok();
        let config = load(&path).ok().flatten().unwrap_or_default();
        assert!(!config.hide_windows_banners);
    }

    #[test]
    fn load_should_read_files_written_before_camel_case_keys() {
        let path = scratch("legacy-keys");
        save(&path, &Config::default()).ok();
        fs::write(&path, r#"{"version":1,"pinned":["a"],"auto_hide":true}"#).ok();
        let loaded = load(&path).ok().flatten();
        assert_eq!(loaded.map(|config| config.auto_hide), Some(true));
    }
}

fn default_notification_style() -> String {
    "match".to_owned()
}

#[cfg(test)]
mod notification_style_tests {
    use super::*;

    #[test]
    fn notification_style_defaults_to_match_and_round_trips() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(config.notification_style, "match");
        let config: Config = serde_json::from_str(r#"{"notificationStyle":"light"}"#).unwrap();
        assert_eq!(config.notification_style, "light");
        let text = serde_json::to_string(&config).unwrap();
        assert!(text.contains(r#""notificationStyle":"light""#));
    }
}
